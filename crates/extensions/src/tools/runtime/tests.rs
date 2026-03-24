use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{expand_home_path, resolve_workdir, ExecRequest, ExecRuntime};

#[cfg(unix)]
#[test]
fn exec_returns_completed_output_when_command_finishes_within_yield() {
    let runtime = test_runtime();

    let response = runtime
        .execute(ExecRequest {
            command: String::from("printf exec-ok"),
            workdir: None,
            env: Default::default(),
            yield_ms: Some(500),
            background: Some(false),
            timeout: Some(5),
            pty: Some(false),
            elevated: None,
            host: None,
            security: None,
            ask: None,
            node: None,
        })
        .unwrap();

    let payload = serde_json::to_value(response).unwrap();
    assert_eq!(payload["status"], "completed");
    assert_eq!(payload["aggregated"], "exec-ok");
}

#[cfg(unix)]
#[test]
fn background_session_can_be_polled_and_logged() {
    let runtime = test_runtime();

    let response = runtime
        .execute(ExecRequest {
            command: String::from("sleep 0.2; printf done"),
            workdir: None,
            env: Default::default(),
            yield_ms: Some(10),
            background: Some(false),
            timeout: Some(5),
            pty: Some(false),
            elevated: None,
            host: None,
            security: None,
            ask: None,
            node: None,
        })
        .unwrap();
    let running = serde_json::to_value(response).unwrap();
    let session_id = running["sessionId"].as_str().unwrap().to_string();

    thread::sleep(Duration::from_millis(350));

    let polled = runtime.poll_session(&session_id).unwrap();
    let polled = serde_json::to_value(polled).unwrap();
    assert_eq!(polled["status"], "completed");
    assert_eq!(polled["stdout"], "done");

    let logged = runtime.session_log(&session_id, 0, 100).unwrap();
    let logged = serde_json::to_value(logged).unwrap();
    assert_eq!(logged["log"], "done");
}

#[cfg(unix)]
#[test]
fn process_write_and_submit_complete_interactive_command() {
    let runtime = test_runtime();

    let response = runtime
        .execute(ExecRequest {
            command: String::from("read line; printf \"reply:%s\" \"$line\""),
            workdir: None,
            env: Default::default(),
            yield_ms: Some(0),
            background: Some(true),
            timeout: Some(5),
            pty: Some(false),
            elevated: None,
            host: None,
            security: None,
            ask: None,
            node: None,
        })
        .unwrap();
    let running = serde_json::to_value(response).unwrap();
    let session_id = running["sessionId"].as_str().unwrap().to_string();

    runtime.write_session(&session_id, "hello", false).unwrap();
    runtime.submit_session(&session_id).unwrap();
    thread::sleep(Duration::from_millis(200));

    let polled = runtime.poll_session(&session_id).unwrap();
    let polled = serde_json::to_value(polled).unwrap();
    assert_eq!(polled["status"], "completed");
    assert_eq!(polled["stdout"], "reply:hello");
}

#[cfg(unix)]
#[test]
fn kill_marks_session_failed() {
    let runtime = test_runtime();

    let response = runtime
        .execute(ExecRequest {
            command: String::from("sleep 5"),
            workdir: None,
            env: Default::default(),
            yield_ms: Some(0),
            background: Some(true),
            timeout: Some(10),
            pty: Some(false),
            elevated: None,
            host: None,
            security: None,
            ask: None,
            node: None,
        })
        .unwrap();
    let running = serde_json::to_value(response).unwrap();
    let session_id = running["sessionId"].as_str().unwrap().to_string();

    runtime.kill_session(&session_id).unwrap();
    thread::sleep(Duration::from_millis(200));

    let polled = runtime.poll_session(&session_id).unwrap();
    let polled = serde_json::to_value(polled).unwrap();
    assert_eq!(polled["status"], "failed");
}

#[cfg(unix)]
#[test]
fn clear_finished_removes_completed_sessions() {
    let runtime = test_runtime();

    let response = runtime
        .execute(ExecRequest {
            command: String::from("printf done"),
            workdir: None,
            env: Default::default(),
            yield_ms: Some(0),
            background: Some(true),
            timeout: Some(5),
            pty: Some(false),
            elevated: None,
            host: None,
            security: None,
            ask: None,
            node: None,
        })
        .unwrap();
    let running = serde_json::to_value(response).unwrap();
    let session_id = running["sessionId"].as_str().unwrap().to_string();

    thread::sleep(Duration::from_millis(200));
    runtime.poll_session(&session_id).unwrap();
    let cleared = runtime.clear_finished();
    let cleared = serde_json::to_value(cleared).unwrap();
    assert!(cleared["removedSessionIds"]
        .as_array()
        .unwrap()
        .iter()
        .any(|value| value.as_str() == Some(&session_id)));
}

#[test]
fn resolve_workdir_expands_home_prefix() {
    let Some(home) = expand_home_path("~") else {
        return;
    };

    let resolved = resolve_workdir(&std::env::temp_dir(), Some("~/")).unwrap();
    assert_eq!(resolved, home);
}

fn test_runtime() -> ExecRuntime {
    let root = temp_workspace("runtime");
    ExecRuntime::with_limits(&root, 32 * 1024, 4096, Duration::from_secs(30)).unwrap()
}

fn temp_workspace(label: &str) -> PathBuf {
    let suffix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("opencompany-tools-{label}-{suffix}"));
    fs::create_dir_all(&root).unwrap();
    root
}
