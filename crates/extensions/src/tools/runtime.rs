use std::collections::BTreeMap;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use provider::ToolError;
use serde::{Deserialize, Serialize};

const DEFAULT_YIELD_MS: u64 = 1_000;
const DEFAULT_TIMEOUT_SECS: u64 = 60;
const DEFAULT_OUTPUT_LIMIT: usize = 64 * 1024;
const DEFAULT_TAIL_LIMIT: usize = 8 * 1024;
const DEFAULT_SESSION_TTL_SECS: u64 = 30 * 60;
const DEFAULT_SWEEP_INTERVAL_SECS: u64 = 30;
const MONITOR_POLL_INTERVAL_MS: u64 = 50;
const READ_CHUNK_SIZE: usize = 4096;

#[derive(Debug, Clone)]
pub struct ExecRuntime {
    inner: Arc<RuntimeInner>,
}

#[derive(Debug)]
struct RuntimeInner {
    default_workdir: PathBuf,
    output_limit: usize,
    tail_limit: usize,
    session_ttl: Duration,
    sessions: Mutex<BTreeMap<String, Arc<ProcessSession>>>,
    next_id: AtomicU64,
}

impl ExecRuntime {
    pub fn new(default_workdir: impl Into<PathBuf>) -> Result<Self, ToolError> {
        Self::with_limits(
            default_workdir,
            DEFAULT_OUTPUT_LIMIT,
            DEFAULT_TAIL_LIMIT,
            Duration::from_secs(DEFAULT_SESSION_TTL_SECS),
        )
    }

    pub fn with_limits(
        default_workdir: impl Into<PathBuf>,
        output_limit: usize,
        tail_limit: usize,
        session_ttl: Duration,
    ) -> Result<Self, ToolError> {
        let default_workdir = default_workdir.into();
        if !default_workdir.exists() {
            return Err(ToolError::new(format!(
                "default exec workdir does not exist: {}",
                default_workdir.display()
            )));
        }

        let runtime = Self {
            inner: Arc::new(RuntimeInner {
                default_workdir,
                output_limit: output_limit.max(1024),
                tail_limit: tail_limit.max(512),
                session_ttl: session_ttl.max(Duration::from_secs(1)),
                sessions: Mutex::new(BTreeMap::new()),
                next_id: AtomicU64::new(1),
            }),
        };
        runtime.spawn_sweeper();
        Ok(runtime)
    }

    pub fn execute(&self, request: ExecRequest) -> Result<ExecResponse, ToolError> {
        if request.command.trim().is_empty() {
            return Err(ToolError::new("exec command must not be empty"));
        }

        let plan = self.resolve_plan(request)?;
        let session = self.spawn_session(&plan)?;

        if plan.background || plan.yield_ms == 0 {
            session.mark_backgrounded();
            return Ok(session.running_response(self.inner.tail_limit));
        }

        match session.wait_for_completion(Duration::from_millis(plan.yield_ms))? {
            WaitOutcome::Completed(response) => {
                self.remove_if_foreground(&session);
                Ok(response)
            }
            WaitOutcome::TimedOut => {
                session.mark_backgrounded();
                Ok(session.running_response(self.inner.tail_limit))
            }
        }
    }

    pub fn list_sessions(&self) -> Vec<ProcessSessionView> {
        self.sweep_expired();
        let mut sessions = self
            .inner
            .sessions
            .lock()
            .expect("process session map poisoned")
            .values()
            .map(|session| session.view(self.inner.tail_limit))
            .collect::<Vec<_>>();
        sessions.sort_by(|left, right| {
            right
                .started_at
                .cmp(&left.started_at)
                .then_with(|| left.session_id.cmp(&right.session_id))
        });
        sessions
    }

    pub fn poll_session(&self, session_id: &str) -> Result<ProcessPollResponse, ToolError> {
        self.sweep_expired();
        self.get_session(session_id)?.poll(self.inner.tail_limit)
    }

    pub fn session_log(
        &self,
        session_id: &str,
        offset: usize,
        limit: usize,
    ) -> Result<ProcessLogResponse, ToolError> {
        self.sweep_expired();
        self.get_session(session_id)?.log(offset, limit.max(1))
    }

    pub fn write_session(
        &self,
        session_id: &str,
        data: &str,
        eof: bool,
    ) -> Result<ProcessMutationResponse, ToolError> {
        self.sweep_expired();
        let session = self.get_session(session_id)?;
        session.write(data, eof)?;
        Ok(session.mutation_response(self.inner.tail_limit))
    }

    pub fn submit_session(&self, session_id: &str) -> Result<ProcessMutationResponse, ToolError> {
        self.write_session(session_id, "\n", false)
    }

    pub fn paste_session(
        &self,
        session_id: &str,
        text: &str,
        bracketed: bool,
    ) -> Result<ProcessMutationResponse, ToolError> {
        let payload = if bracketed {
            format!("\u{1b}[200~{text}\u{1b}[201~")
        } else {
            text.to_string()
        };
        self.write_session(session_id, &payload, false)
    }

    pub fn send_keys(
        &self,
        session_id: &str,
        keys: &[String],
    ) -> Result<ProcessMutationResponse, ToolError> {
        let mut encoded = String::new();
        for key in keys {
            encoded.push_str(&encode_key(key)?);
        }
        self.write_session(session_id, &encoded, false)
    }

    pub fn kill_session(&self, session_id: &str) -> Result<ProcessMutationResponse, ToolError> {
        self.sweep_expired();
        let session = self.get_session(session_id)?;
        session.kill("killed by process tool")?;
        Ok(session.mutation_response(self.inner.tail_limit))
    }

    pub fn remove_session(&self, session_id: &str) -> Result<RemoveSessionResponse, ToolError> {
        self.sweep_expired();
        let session = self.get_session(session_id)?;
        let killed = session.kill("removed by process tool")?;
        self.inner
            .sessions
            .lock()
            .expect("process session map poisoned")
            .remove(session_id);
        Ok(RemoveSessionResponse {
            session_id: session_id.to_string(),
            removed: true,
            killed,
        })
    }

    pub fn clear_finished(&self) -> ClearSessionsResponse {
        self.sweep_expired();
        let finished_ids = self
            .inner
            .sessions
            .lock()
            .expect("process session map poisoned")
            .iter()
            .filter_map(|(session_id, session)| {
                session.is_finished().then(|| session_id.to_string())
            })
            .collect::<Vec<_>>();

        let mut sessions = self
            .inner
            .sessions
            .lock()
            .expect("process session map poisoned");
        for session_id in &finished_ids {
            sessions.remove(session_id);
        }

        ClearSessionsResponse {
            removed_session_ids: finished_ids,
        }
    }

    fn resolve_plan(&self, request: ExecRequest) -> Result<ResolvedExecPlan, ToolError> {
        let workdir = resolve_workdir(&self.inner.default_workdir, request.workdir.as_deref())?;
        Ok(ResolvedExecPlan {
            command: request.command,
            cwd_abs: workdir.clone(),
            cwd_display: workdir.display().to_string(),
            env: request.env,
            yield_ms: if request.background.unwrap_or(false) {
                0
            } else {
                request.yield_ms.unwrap_or(DEFAULT_YIELD_MS)
            },
            background: request.background.unwrap_or(false),
            timeout: Duration::from_secs(request.timeout.unwrap_or(DEFAULT_TIMEOUT_SECS).max(1)),
            requested_pty: request.pty.unwrap_or(false),
        })
    }

    fn spawn_session(&self, plan: &ResolvedExecPlan) -> Result<Arc<ProcessSession>, ToolError> {
        let session_id = format!(
            "exec-session-{}",
            self.inner.next_id.fetch_add(1, Ordering::SeqCst)
        );
        let mut command = shell_command(&plan.command);
        command
            .current_dir(&plan.cwd_abs)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        for (key, value) in &plan.env {
            command.env(key, value);
        }

        let mut child = command.spawn().map_err(|error| {
            ToolError::new(format!(
                "failed to execute command in {}: {error}",
                plan.cwd_display
            ))
        })?;

        let pid = child.id();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let session = Arc::new(ProcessSession::new(
            session_id.clone(),
            plan.command.clone(),
            plan.cwd_display.clone(),
            pid,
            plan.requested_pty,
            stdin,
            child,
            self.inner.output_limit,
        ));

        self.inner
            .sessions
            .lock()
            .expect("process session map poisoned")
            .insert(session_id, session.clone());

        if let Some(stdout) = stdout {
            spawn_reader(session.clone(), OutputStream::Stdout, stdout);
        }
        if let Some(stderr) = stderr {
            spawn_reader(session.clone(), OutputStream::Stderr, stderr);
        }
        spawn_monitor(session.clone(), plan.timeout);

        Ok(session)
    }

    fn get_session(&self, session_id: &str) -> Result<Arc<ProcessSession>, ToolError> {
        self.inner
            .sessions
            .lock()
            .expect("process session map poisoned")
            .get(session_id)
            .cloned()
            .ok_or_else(|| ToolError::new(format!("process session not found: {session_id}")))
    }

    fn remove_if_foreground(&self, session: &Arc<ProcessSession>) {
        if !session.is_backgrounded() {
            self.inner
                .sessions
                .lock()
                .expect("process session map poisoned")
                .remove(session.id());
        }
    }

    fn spawn_sweeper(&self) {
        let weak = Arc::downgrade(&self.inner);
        thread::Builder::new()
            .name(String::from("exec-session-sweeper"))
            .spawn(move || sweep_loop(weak))
            .expect("failed to spawn exec session sweeper");
    }

    fn sweep_expired(&self) {
        sweep_inner(&self.inner);
    }
}

#[derive(Debug, Deserialize)]
pub struct ExecRequest {
    pub command: String,
    pub workdir: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(rename = "yieldMs")]
    pub yield_ms: Option<u64>,
    pub background: Option<bool>,
    pub timeout: Option<u64>,
    pub pty: Option<bool>,
    pub elevated: Option<bool>,
    pub host: Option<String>,
    pub security: Option<String>,
    pub ask: Option<String>,
    pub node: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum ExecResponse {
    Running {
        #[serde(rename = "sessionId")]
        session_id: String,
        pid: Option<u32>,
        #[serde(rename = "startedAt")]
        started_at: u64,
        cwd: String,
        tail: String,
        pty: bool,
    },
    Completed {
        #[serde(rename = "sessionId")]
        session_id: Option<String>,
        #[serde(rename = "exitCode")]
        exit_code: Option<i32>,
        #[serde(rename = "durationMs")]
        duration_ms: u128,
        aggregated: String,
        cwd: String,
        pty: bool,
    },
    Failed {
        #[serde(rename = "sessionId")]
        session_id: Option<String>,
        #[serde(rename = "exitCode")]
        exit_code: Option<i32>,
        #[serde(rename = "durationMs")]
        duration_ms: u128,
        aggregated: String,
        cwd: String,
        pty: bool,
        reason: Option<String>,
    },
    ApprovalPending {
        #[serde(rename = "approvalId")]
        approval_id: String,
        #[serde(rename = "approvalSlug")]
        approval_slug: String,
        #[serde(rename = "expiresAtMs")]
        expires_at_ms: u64,
        host: String,
        command: String,
        cwd: Option<String>,
        #[serde(rename = "nodeId")]
        node_id: Option<String>,
    },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum ProcessRequest {
    List,
    Poll {
        #[serde(rename = "sessionId")]
        session_id: String,
    },
    Log {
        #[serde(rename = "sessionId")]
        session_id: String,
        offset: Option<usize>,
        limit: Option<usize>,
    },
    Write {
        #[serde(rename = "sessionId")]
        session_id: String,
        data: String,
        eof: Option<bool>,
    },
    SendKeys {
        #[serde(rename = "sessionId")]
        session_id: String,
        keys: Vec<String>,
    },
    Submit {
        #[serde(rename = "sessionId")]
        session_id: String,
    },
    Paste {
        #[serde(rename = "sessionId")]
        session_id: String,
        text: String,
        bracketed: Option<bool>,
    },
    Kill {
        #[serde(rename = "sessionId")]
        session_id: String,
    },
    Clear,
    Remove {
        #[serde(rename = "sessionId")]
        session_id: String,
    },
}

#[derive(Debug, Serialize)]
pub struct ProcessListResponse {
    pub sessions: Vec<ProcessSessionView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProcessSessionView {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub command: String,
    pub cwd: String,
    pub status: ProcessSessionStatus,
    pub pid: Option<u32>,
    #[serde(rename = "startedAt")]
    pub started_at: u64,
    #[serde(rename = "finishedAt")]
    pub finished_at: Option<u64>,
    #[serde(rename = "durationMs")]
    pub duration_ms: u128,
    #[serde(rename = "exitCode")]
    pub exit_code: Option<i32>,
    pub tail: String,
    pub truncated: bool,
    pub pty: bool,
}

#[derive(Debug, Serialize)]
pub struct ProcessPollResponse {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub status: ProcessSessionStatus,
    pub stdout: String,
    pub stderr: String,
    pub tail: String,
    pub truncated: bool,
    pub pid: Option<u32>,
    #[serde(rename = "startedAt")]
    pub started_at: u64,
    #[serde(rename = "finishedAt")]
    pub finished_at: Option<u64>,
    #[serde(rename = "durationMs")]
    pub duration_ms: u128,
    #[serde(rename = "exitCode")]
    pub exit_code: Option<i32>,
}

#[derive(Debug, Serialize)]
pub struct ProcessLogResponse {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub status: ProcessSessionStatus,
    pub offset: usize,
    pub limit: usize,
    #[serde(rename = "nextOffset")]
    pub next_offset: usize,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
    pub log: String,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct ProcessMutationResponse {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub status: ProcessSessionStatus,
    pub pid: Option<u32>,
    #[serde(rename = "startedAt")]
    pub started_at: u64,
    #[serde(rename = "finishedAt")]
    pub finished_at: Option<u64>,
    #[serde(rename = "durationMs")]
    pub duration_ms: u128,
    #[serde(rename = "exitCode")]
    pub exit_code: Option<i32>,
    pub tail: String,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct ClearSessionsResponse {
    #[serde(rename = "removedSessionIds")]
    pub removed_session_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct RemoveSessionResponse {
    #[serde(rename = "sessionId")]
    pub session_id: String,
    pub removed: bool,
    pub killed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessSessionStatus {
    Running,
    Completed,
    Failed,
}

impl ProcessSessionStatus {
    fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::Failed)
    }
}

#[derive(Debug)]
struct ResolvedExecPlan {
    command: String,
    cwd_abs: PathBuf,
    cwd_display: String,
    env: BTreeMap<String, String>,
    yield_ms: u64,
    background: bool,
    timeout: Duration,
    requested_pty: bool,
}

#[derive(Debug)]
struct ProcessSession {
    id: String,
    command: String,
    cwd: String,
    started_at: u64,
    started_instant: Instant,
    requested_pty: bool,
    output_limit: usize,
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    state: Mutex<ProcessSessionState>,
    condvar: Condvar,
}

#[derive(Debug)]
struct ProcessSessionState {
    status: ProcessSessionStatus,
    pid: Option<u32>,
    exit_code: Option<i32>,
    finished_at: Option<u64>,
    aggregated: String,
    pending_stdout: String,
    pending_stderr: String,
    truncated: bool,
    backgrounded: bool,
    failure_reason: Option<String>,
}

impl ProcessSession {
    fn new(
        id: String,
        command: String,
        cwd: String,
        pid: u32,
        requested_pty: bool,
        stdin: Option<ChildStdin>,
        child: Child,
        output_limit: usize,
    ) -> Self {
        Self {
            id,
            command,
            cwd,
            started_at: unix_millis_now(),
            started_instant: Instant::now(),
            requested_pty,
            output_limit,
            child: Mutex::new(Some(child)),
            stdin: Mutex::new(stdin),
            state: Mutex::new(ProcessSessionState {
                status: ProcessSessionStatus::Running,
                pid: Some(pid),
                exit_code: None,
                finished_at: None,
                aggregated: String::new(),
                pending_stdout: String::new(),
                pending_stderr: String::new(),
                truncated: false,
                backgrounded: false,
                failure_reason: None,
            }),
            condvar: Condvar::new(),
        }
    }

    fn id(&self) -> &str {
        &self.id
    }

    fn mark_backgrounded(&self) {
        let mut state = self.state.lock().expect("process session state poisoned");
        state.backgrounded = true;
    }

    fn is_backgrounded(&self) -> bool {
        self.state
            .lock()
            .expect("process session state poisoned")
            .backgrounded
    }

    fn is_finished(&self) -> bool {
        self.state
            .lock()
            .expect("process session state poisoned")
            .status
            .is_finished()
    }

    fn running_response(&self, tail_limit: usize) -> ExecResponse {
        let state = self.state.lock().expect("process session state poisoned");
        ExecResponse::Running {
            session_id: self.id.clone(),
            pid: state.pid,
            started_at: self.started_at,
            cwd: self.cwd.clone(),
            tail: tail_chars(&state.aggregated, tail_limit),
            pty: self.requested_pty,
        }
    }

    fn wait_for_completion(&self, timeout: Duration) -> Result<WaitOutcome, ToolError> {
        let deadline = Instant::now() + timeout;
        let mut state = self.state.lock().expect("process session state poisoned");
        loop {
            if state.status.is_finished() {
                return Ok(WaitOutcome::Completed(
                    self.exec_response_from_state(&state, false),
                ));
            }

            let now = Instant::now();
            if now >= deadline {
                return Ok(WaitOutcome::TimedOut);
            }

            let wait_for = deadline.saturating_duration_since(now);
            let (next_state, _) = self
                .condvar
                .wait_timeout(state, wait_for)
                .expect("process session wait poisoned");
            state = next_state;
        }
    }

    fn append_output(&self, stream: OutputStream, chunk: &str) {
        let mut state = self.state.lock().expect("process session state poisoned");
        match stream {
            OutputStream::Stdout => {
                push_capped(&mut state.pending_stdout, chunk, self.output_limit);
            }
            OutputStream::Stderr => {
                push_capped(&mut state.pending_stderr, chunk, self.output_limit);
            }
        };
        if push_capped(&mut state.aggregated, chunk, self.output_limit) {
            state.truncated = true;
        }
    }

    fn finish_with_status(
        &self,
        status: ProcessSessionStatus,
        exit_code: Option<i32>,
        reason: Option<String>,
    ) {
        let mut state = self.state.lock().expect("process session state poisoned");
        state.status = status;
        state.exit_code = exit_code;
        state.finished_at = Some(unix_millis_now());
        if reason.is_some() {
            state.failure_reason = reason;
        }
        drop(state);

        self.stdin
            .lock()
            .expect("process session stdin poisoned")
            .take();
        self.condvar.notify_all();
    }

    fn finish_from_exit(&self, exit_status: ExitStatus) {
        if exit_status.success() {
            self.finish_with_status(ProcessSessionStatus::Completed, exit_status.code(), None);
            return;
        }

        let reason = self
            .state
            .lock()
            .expect("process session state poisoned")
            .failure_reason
            .clone()
            .or_else(|| {
                if cfg!(unix) {
                    Some(String::from("command exited unsuccessfully"))
                } else {
                    Some(String::from("command failed"))
                }
            });
        self.finish_with_status(ProcessSessionStatus::Failed, exit_status.code(), reason);
    }

    fn finish_spawn_error(&self, message: String) {
        self.finish_with_status(ProcessSessionStatus::Failed, None, Some(message));
    }

    fn poll(&self, tail_limit: usize) -> Result<ProcessPollResponse, ToolError> {
        let mut state = self.state.lock().expect("process session state poisoned");
        let stdout = std::mem::take(&mut state.pending_stdout);
        let stderr = std::mem::take(&mut state.pending_stderr);
        Ok(ProcessPollResponse {
            session_id: self.id.clone(),
            status: state.status,
            stdout,
            stderr,
            tail: tail_chars(&state.aggregated, tail_limit),
            truncated: state.truncated,
            pid: state.pid,
            started_at: self.started_at,
            finished_at: state.finished_at,
            duration_ms: self.duration_ms(&state),
            exit_code: state.exit_code,
        })
    }

    fn log(&self, offset: usize, limit: usize) -> Result<ProcessLogResponse, ToolError> {
        let state = self.state.lock().expect("process session state poisoned");
        let total_len = state.aggregated.chars().count();
        let log = slice_chars(&state.aggregated, offset, limit);
        let next_offset = offset.saturating_add(log.chars().count());
        Ok(ProcessLogResponse {
            session_id: self.id.clone(),
            status: state.status,
            offset,
            limit,
            next_offset,
            has_more: next_offset < total_len,
            log,
            truncated: state.truncated,
        })
    }

    fn write(&self, data: &str, eof: bool) -> Result<(), ToolError> {
        if self.is_finished() {
            return Err(ToolError::new(format!(
                "process session already finished: {}",
                self.id
            )));
        }

        let mut stdin_guard = self.stdin.lock().expect("process session stdin poisoned");
        let Some(stdin) = stdin_guard.as_mut() else {
            return Err(ToolError::new(format!(
                "process session does not accept stdin: {}",
                self.id
            )));
        };

        stdin
            .write_all(data.as_bytes())
            .map_err(|error| ToolError::new(format!("failed to write stdin: {error}")))?;
        stdin
            .flush()
            .map_err(|error| ToolError::new(format!("failed to flush stdin: {error}")))?;

        if eof {
            stdin_guard.take();
        }

        Ok(())
    }

    fn kill(&self, reason: &str) -> Result<bool, ToolError> {
        let mut state = self.state.lock().expect("process session state poisoned");
        if state.status.is_finished() {
            return Ok(false);
        }
        state.failure_reason = Some(reason.to_string());
        drop(state);

        self.stdin
            .lock()
            .expect("process session stdin poisoned")
            .take();
        let mut child_guard = self.child.lock().expect("process session child poisoned");
        if let Some(child) = child_guard.as_mut() {
            child
                .kill()
                .map_err(|error| ToolError::new(format!("failed to kill process: {error}")))?;
            return Ok(true);
        }

        Ok(false)
    }

    fn view(&self, tail_limit: usize) -> ProcessSessionView {
        let state = self.state.lock().expect("process session state poisoned");
        ProcessSessionView {
            session_id: self.id.clone(),
            command: self.command.clone(),
            cwd: self.cwd.clone(),
            status: state.status,
            pid: state.pid,
            started_at: self.started_at,
            finished_at: state.finished_at,
            duration_ms: self.duration_ms(&state),
            exit_code: state.exit_code,
            tail: tail_chars(&state.aggregated, tail_limit),
            truncated: state.truncated,
            pty: self.requested_pty,
        }
    }

    fn mutation_response(&self, tail_limit: usize) -> ProcessMutationResponse {
        let state = self.state.lock().expect("process session state poisoned");
        ProcessMutationResponse {
            session_id: self.id.clone(),
            status: state.status,
            pid: state.pid,
            started_at: self.started_at,
            finished_at: state.finished_at,
            duration_ms: self.duration_ms(&state),
            exit_code: state.exit_code,
            tail: tail_chars(&state.aggregated, tail_limit),
            truncated: state.truncated,
        }
    }

    fn exec_response_from_state(
        &self,
        state: &ProcessSessionState,
        include_session_id: bool,
    ) -> ExecResponse {
        let session_id = include_session_id.then(|| self.id.clone());
        match state.status {
            ProcessSessionStatus::Completed => ExecResponse::Completed {
                session_id,
                exit_code: state.exit_code,
                duration_ms: self.duration_ms(state),
                aggregated: state.aggregated.clone(),
                cwd: self.cwd.clone(),
                pty: self.requested_pty,
            },
            ProcessSessionStatus::Failed => ExecResponse::Failed {
                session_id,
                exit_code: state.exit_code,
                duration_ms: self.duration_ms(state),
                aggregated: state.aggregated.clone(),
                cwd: self.cwd.clone(),
                pty: self.requested_pty,
                reason: state.failure_reason.clone(),
            },
            ProcessSessionStatus::Running => ExecResponse::Running {
                session_id: self.id.clone(),
                pid: state.pid,
                started_at: self.started_at,
                cwd: self.cwd.clone(),
                tail: state.aggregated.clone(),
                pty: self.requested_pty,
            },
        }
    }

    fn duration_ms(&self, state: &ProcessSessionState) -> u128 {
        match state.finished_at {
            Some(finished_at) => finished_at.saturating_sub(self.started_at) as u128,
            None => self.started_instant.elapsed().as_millis(),
        }
    }
}

enum WaitOutcome {
    Completed(ExecResponse),
    TimedOut,
}

#[derive(Clone, Copy)]
enum OutputStream {
    Stdout,
    Stderr,
}

fn spawn_reader<T>(session: Arc<ProcessSession>, stream: OutputStream, reader: T)
where
    T: Read + Send + 'static,
{
    thread::Builder::new()
        .name(format!(
            "exec-session-{}-{}",
            session.id(),
            match stream {
                OutputStream::Stdout => "stdout",
                OutputStream::Stderr => "stderr",
            }
        ))
        .spawn(move || {
            let mut reader = BufReader::new(reader);
            let mut buffer = [0_u8; READ_CHUNK_SIZE];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read_bytes) => {
                        let chunk = String::from_utf8_lossy(&buffer[..read_bytes]).into_owned();
                        session.append_output(stream, &chunk);
                    }
                    Err(error) => {
                        session.append_output(
                            OutputStream::Stderr,
                            &format!("\n[reader error: {error}]"),
                        );
                        break;
                    }
                }
            }
        })
        .expect("failed to spawn exec session reader");
}

fn spawn_monitor(session: Arc<ProcessSession>, timeout: Duration) {
    thread::Builder::new()
        .name(format!("exec-session-{}-monitor", session.id()))
        .spawn(move || {
            let deadline = Instant::now() + timeout;
            loop {
                if Instant::now() >= deadline {
                    if let Ok(true) = session.kill(&format!(
                        "Command timed out after {} seconds",
                        timeout.as_secs()
                    )) {
                        thread::sleep(Duration::from_millis(MONITOR_POLL_INTERVAL_MS));
                        continue;
                    }
                    break;
                }

                let exit_status = {
                    let mut child_guard = session
                        .child
                        .lock()
                        .expect("process session child poisoned");
                    match child_guard.as_mut() {
                        Some(child) => match child.try_wait() {
                            Ok(status) => status,
                            Err(error) => {
                                drop(child_guard);
                                session.finish_spawn_error(format!(
                                    "failed to wait on child: {error}"
                                ));
                                break;
                            }
                        },
                        None => break,
                    }
                };

                if let Some(exit_status) = exit_status {
                    session.finish_from_exit(exit_status);
                    break;
                }

                thread::sleep(Duration::from_millis(MONITOR_POLL_INTERVAL_MS));
            }
        })
        .expect("failed to spawn exec session monitor");
}

fn sweep_loop(weak: Weak<RuntimeInner>) {
    while let Some(inner) = weak.upgrade() {
        sweep_inner(&inner);
        thread::sleep(Duration::from_secs(DEFAULT_SWEEP_INTERVAL_SECS));
    }
}

fn sweep_inner(inner: &Arc<RuntimeInner>) {
    let now = unix_millis_now();
    let ttl_millis = inner.session_ttl.as_millis() as u64;
    let expired = inner
        .sessions
        .lock()
        .expect("process session map poisoned")
        .iter()
        .filter_map(|(session_id, session)| {
            let state = session
                .state
                .lock()
                .expect("process session state poisoned");
            match (state.status.is_finished(), state.finished_at) {
                (true, Some(finished_at)) if now.saturating_sub(finished_at) >= ttl_millis => {
                    Some(session_id.to_string())
                }
                _ => None,
            }
        })
        .collect::<Vec<_>>();

    let mut sessions = inner.sessions.lock().expect("process session map poisoned");
    for session_id in expired {
        sessions.remove(&session_id);
    }
}

fn resolve_workdir(default_workdir: &Path, requested: Option<&str>) -> Result<PathBuf, ToolError> {
    let resolved = match requested {
        Some(value) if !value.trim().is_empty() => {
            let requested = expand_home_path(value).unwrap_or_else(|| PathBuf::from(value));
            if requested.is_absolute() {
                requested
            } else {
                default_workdir.join(requested)
            }
        }
        _ => default_workdir.to_path_buf(),
    };

    if !resolved.exists() {
        return Err(ToolError::new(format!(
            "exec workdir does not exist: {}",
            resolved.display()
        )));
    }

    if !resolved.is_dir() {
        return Err(ToolError::new(format!(
            "exec workdir is not a directory: {}",
            resolved.display()
        )));
    }

    Ok(resolved)
}

fn expand_home_path(value: &str) -> Option<PathBuf> {
    let home = host_home_dir()?;
    let trimmed = value.trim();
    if trimmed == "~" {
        return Some(home);
    }

    if let Some(suffix) = trimmed.strip_prefix("~/") {
        return Some(home.join(suffix));
    }

    if let Some(suffix) = trimmed.strip_prefix("~\\") {
        return Some(home.join(suffix));
    }

    None
}

fn host_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .or_else(|| {
                let drive = std::env::var_os("HOMEDRIVE")?;
                let path = std::env::var_os("HOMEPATH")?;
                Some(PathBuf::from(drive).join(path))
            })
    }

    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn shell_command(command: &str) -> Command {
    #[cfg(windows)]
    {
        let mut shell = Command::new("cmd");
        shell.arg("/C").arg(command);
        shell
    }

    #[cfg(not(windows))]
    {
        let mut shell = Command::new("sh");
        shell.arg("-lc").arg(command);
        shell
    }
}

fn push_capped(buffer: &mut String, chunk: &str, limit: usize) -> bool {
    buffer.push_str(chunk);
    let count = buffer.chars().count();
    if count <= limit {
        return false;
    }

    let keep = buffer
        .chars()
        .skip(count.saturating_sub(limit))
        .collect::<String>();
    *buffer = keep;
    true
}

fn tail_chars(value: &str, limit: usize) -> String {
    let count = value.chars().count();
    if count <= limit {
        return value.to_string();
    }

    value
        .chars()
        .skip(count.saturating_sub(limit))
        .collect::<String>()
}

fn slice_chars(value: &str, offset: usize, limit: usize) -> String {
    value.chars().skip(offset).take(limit).collect()
}

fn encode_key(key: &str) -> Result<String, ToolError> {
    match key.to_ascii_lowercase().as_str() {
        "enter" | "return" => Ok(String::from("\n")),
        "tab" => Ok(String::from("\t")),
        "backspace" => Ok(String::from("\u{8}")),
        "escape" | "esc" => Ok(String::from("\u{1b}")),
        "ctrl-c" => Ok(String::from("\u{3}")),
        "ctrl-d" => Ok(String::from("\u{4}")),
        "ctrl-z" => Ok(String::from("\u{1a}")),
        value if value.len() == 1 => Ok(value.to_string()),
        _ => Err(ToolError::new(format!("unsupported key sequence: {key}"))),
    }
}

fn unix_millis_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests;
