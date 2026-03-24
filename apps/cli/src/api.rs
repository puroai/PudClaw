use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::error::Error;
use std::fmt::{Display, Formatter};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use chrono::Utc;
use futures::executor::block_on;
use langfuse_sdk::{LangfuseAgentExporter, LangfuseClient, LangfuseConfig};
use opencompany_core::{
    compose_system_prompt, configured_skills_prompt,
    load_provider_tools as load_mcp_provider_tools, AgentConfig, AgentEvent, AgentEventKind,
    AgentLifecyclePhase, AgentSession, McpConfig, QueryOptions, SessionId, SessionMeta,
    SessionStorage, Skill, SkillLoader, SortOrder, StorageError, ToolCallingAgent,
};
use opencompany_extensions::{
    EditFileTool, ExecRuntime, ExecTool, ProcessTool, ReadFileTool, SqliteSessionStorage, TodoTool,
    WriteFileTool,
};
use provider::{ProviderClient, ProviderConfig, ProviderLanguageModel, ToolRegistry, Tools};
use tokio::sync::mpsc::{self as tokio_mpsc, Receiver as TokioReceiver, Sender as TokioSender};
use utils::{IdGenerator, UuidIdGenerator};

use crate::event::{
    BackendCommand, HistoryMessageRole, LogLevel, SessionInfo, StorageItem, UiEvent,
};
use crate::utils::{history_from_entries, make_log, storage_items_from_entries};

const DEFAULT_MODEL: &str = "gpt-4.1-mini";
const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_PROVIDER_NAME: &str = "openai-compatible";
const DEFAULT_TIMEOUT_SECS: u64 = 60;
const DEFAULT_SESSION_DB: &str = ".opencompany/session.db";

#[derive(Debug, Clone)]
pub struct RuntimeOptions {
    pub session_id: String,
    pub session_db: PathBuf,
    pub session_title: Option<String>,
    pub config_path: Option<PathBuf>,
    pub config: Option<AgentConfig>,
    pub model: String,
    pub base_url: String,
    pub api_key: String,
    pub provider_name: String,
    pub system_prompt: Option<String>,
    pub tool_root: PathBuf,
    pub mcp_config: Option<PathBuf>,
    pub timeout_secs: u64,
    pub langfuse: Option<LangfuseConfig>,
}

impl RuntimeOptions {
    pub fn from_env_and_args(
        session_id: String,
        session_db: Option<PathBuf>,
        session_title: Option<String>,
        config_path: Option<PathBuf>,
        model: Option<String>,
        base_url: Option<String>,
        api_key: Option<String>,
        provider_name: Option<String>,
        system_prompt: Option<String>,
        tool_root: Option<PathBuf>,
        mcp_config: Option<PathBuf>,
        timeout_secs: Option<u64>,
    ) -> Result<Self, Box<dyn Error>> {
        let config_path = config_path
            .or_else(|| env_var("OPENCOMPANY_CONFIG").map(PathBuf::from))
            .or_else(|| env_var("OPENCOMPANY_AGENT_CONFIG").map(PathBuf::from));
        let config = config_path.as_ref().map(AgentConfig::load).transpose()?;
        let api_key = api_key
            .or_else(|| env_var("OPENCOMPANY_AI_API_KEY"))
            .ok_or_else(|| missing_env_error("OPENCOMPANY_AI_API_KEY"))?;

        Ok(Self {
            session_id,
            session_db: session_db.unwrap_or_else(|| PathBuf::from(DEFAULT_SESSION_DB)),
            session_title,
            config_path,
            config: config.clone(),
            model: model
                .or_else(|| config.as_ref().map(|config| config.model.clone()))
                .or_else(|| env_var("OPENCOMPANY_AI_MODEL"))
                .unwrap_or_else(|| DEFAULT_MODEL.to_string()),
            base_url: base_url
                .or_else(|| env_var("OPENCOMPANY_AI_BASE_URL"))
                .unwrap_or_else(|| DEFAULT_BASE_URL.to_string()),
            api_key,
            provider_name: provider_name
                .or_else(|| env_var("OPENCOMPANY_AI_PROVIDER"))
                .unwrap_or_else(|| DEFAULT_PROVIDER_NAME.to_string()),
            system_prompt: system_prompt.or_else(|| env_var("OPENCOMPANY_AI_SYSTEM_PROMPT")),
            tool_root: match tool_root {
                Some(root) => root,
                None => env::current_dir()?,
            },
            mcp_config: mcp_config.or_else(|| env_var("OPENCOMPANY_MCP_CONFIG").map(PathBuf::from)),
            timeout_secs: timeout_secs
                .or_else(|| {
                    env_var("OPENCOMPANY_AI_TIMEOUT_SECS").and_then(|value| value.parse().ok())
                })
                .unwrap_or(DEFAULT_TIMEOUT_SECS),
            langfuse: LangfuseConfig::from_env()?,
        })
    }
}

pub struct BackendBootstrap {
    pub command_tx: Sender<BackendCommand>,
    pub ui_rx: TokioReceiver<UiEvent>,
    pub session_id: String,
    pub agent_name: String,
}

pub async fn bootstrap(options: RuntimeOptions) -> Result<BackendBootstrap, Box<dyn Error>> {
    ensure_parent_directory(&options.session_db)?;

    let id_generator: Arc<dyn IdGenerator + Send + Sync> = Arc::new(UuidIdGenerator::new());
    let storage = Arc::new(SqliteSessionStorage::open(&options.session_db)?);
    ensure_session_exists(
        storage.as_ref(),
        &SessionId::new(options.session_id.clone()),
        options.session_title.clone(),
    )
    .await?;

    let config = ProviderConfig::new(options.api_key.clone(), options.model.clone())?
        .with_base_url(options.base_url.clone())?
        .with_provider_name(options.provider_name.clone())?
        .with_timeout_secs(options.timeout_secs)?;
    let client = ProviderClient::new(config)?;
    let skills = load_agent_skills(options.config.as_ref())?;
    let tools = build_cli_tools(
        options.tool_root.clone(),
        options.mcp_config.as_deref(),
        options.config.as_ref(),
    )
    .await?;
    let model = ProviderLanguageModel::new(client, None);
    let agent_session = AgentSession::new(
        storage.clone(),
        SessionId::new(options.session_id.clone()),
        id_generator,
    );
    let mut agent = ToolCallingAgent::new().with_session(agent_session);
    if let Some(context_window) = options
        .config
        .as_ref()
        .and_then(|config| config.context_window)
    {
        agent = agent.with_context_window(context_window);
    }
    if let Some(system_prompt) = build_agent_system_prompt(
        options.system_prompt.as_deref(),
        options.config.as_ref(),
        &skills,
    ) {
        agent = agent.with_system_prompt(system_prompt);
    }
    let api = LocalAgentApi {
        model,
        agent,
        tools,
        storage,
        session_id: SessionId::new(options.session_id.clone()),
        agent_name: String::from("Tool Calling Agent"),
        langfuse: options.langfuse.map(LangfuseClient::new).transpose()?,
    };

    let (command_tx, command_rx) = mpsc::channel();
    let (ui_tx, ui_rx) = tokio_mpsc::channel(256);
    spawn_worker(api, command_rx, ui_tx);

    Ok(BackendBootstrap {
        command_tx,
        ui_rx,
        session_id: options.session_id,
        agent_name: String::from("Tool Calling Agent"),
    })
}

pub trait AgentApi {
    fn send_message(
        &self,
        session_id: &str,
        content: &str,
        ui_tx: &TokioSender<UiEvent>,
    ) -> Result<(), ApiError>;
    fn get_session_info(&self, session_id: &str) -> Result<SessionInfo, ApiError>;
    fn get_storage_list(&self, session_id: &str) -> Result<Vec<StorageItem>, ApiError>;
    fn get_chat_history(
        &self,
        session_id: &str,
    ) -> Result<Vec<(HistoryMessageRole, String)>, ApiError>;
    fn reset_session(&self, session_id: &str) -> Result<(), ApiError>;
}

#[derive(Debug)]
pub struct ApiError {
    message: String,
}

impl ApiError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for ApiError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "api error: {}", self.message)
    }
}

impl Error for ApiError {}

impl From<StorageError> for ApiError {
    fn from(value: StorageError) -> Self {
        Self::new(value.to_string())
    }
}

impl From<Box<dyn Error>> for ApiError {
    fn from(value: Box<dyn Error>) -> Self {
        Self::new(value.to_string())
    }
}

struct LocalAgentApi {
    model: ProviderLanguageModel,
    agent: ToolCallingAgent,
    tools: CliTools,
    storage: Arc<SqliteSessionStorage>,
    session_id: SessionId,
    agent_name: String,
    langfuse: Option<LangfuseClient>,
}

impl AgentApi for LocalAgentApi {
    fn send_message(
        &self,
        _session_id: &str,
        content: &str,
        ui_tx: &TokioSender<UiEvent>,
    ) -> Result<(), ApiError> {
        let tx = ui_tx.clone();
        let base_token_usage = self.get_session_info(self.session_id.as_str())?.token_usage;
        tx.blocking_send(UiEvent::Busy(true))
            .map_err(|error| ApiError::new(error.to_string()))?;
        tx.blocking_send(UiEvent::DebugLog(make_log(
            LogLevel::Network,
            format!("Sending message: {content}"),
        )))
        .map_err(|error| ApiError::new(error.to_string()))?;

        let mut saw_delta = false;
        let mut langfuse_exporter = self.langfuse.clone().map(|client| {
            LangfuseAgentExporter::new(client, self.session_id.as_str(), content.to_string())
        });
        let run = self
            .agent
            .run_message_with_events(&self.model, content, &self.tools, &mut |event| {
                if let Some(log) = agent_event_to_log(&event) {
                    let _ = tx.try_send(UiEvent::DebugLog(log));
                }

                if let Some(delta) = assistant_delta_from_event(&event) {
                    saw_delta = true;
                    let _ = tx.try_send(UiEvent::AssistantResponseDelta(delta.clone()));
                }

                if let Some(total_tokens) = provider_usage_total_from_event(&event) {
                    let _ = tx.try_send(UiEvent::TokenUsage(base_token_usage + total_tokens));
                }

                if let Some(exporter) = langfuse_exporter.as_mut() {
                    if let Err(error) = exporter.record_agent_event(&event) {
                        let _ = tx.try_send(UiEvent::DebugLog(make_log(
                            LogLevel::Error,
                            format!("langfuse export failed: {error}"),
                        )));
                    }
                }
            })
            .map_err(|error| {
                if let Some(exporter) = langfuse_exporter.as_mut() {
                    let _ = exporter.complete_failure(&error.to_string());
                }
                ApiError::new(error.to_string())
            })?;

        if let Some(exporter) = langfuse_exporter.as_mut() {
            if let Err(error) = exporter.complete_success(&run.final_answer) {
                let _ = tx.try_send(UiEvent::DebugLog(make_log(
                    LogLevel::Error,
                    format!("langfuse finalize failed: {error}"),
                )));
            }
        }

        if !saw_delta {
            tx.blocking_send(UiEvent::AssistantResponseComplete(run.final_answer.clone()))
                .map_err(|error| ApiError::new(error.to_string()))?;
        } else {
            tx.blocking_send(UiEvent::AssistantResponseComplete(run.final_answer.clone()))
                .map_err(|error| ApiError::new(error.to_string()))?;
        }

        tx.blocking_send(UiEvent::StorageRefresh(
            self.get_storage_list(self.session_id.as_str())?,
        ))
        .map_err(|error| ApiError::new(error.to_string()))?;
        tx.blocking_send(UiEvent::SessionInfo(
            self.get_session_info(self.session_id.as_str())?,
        ))
        .map_err(|error| ApiError::new(error.to_string()))?;
        tx.blocking_send(UiEvent::Busy(false))
            .map_err(|error| ApiError::new(error.to_string()))?;
        Ok(())
    }

    fn get_session_info(&self, session_id: &str) -> Result<SessionInfo, ApiError> {
        let meta = block_on(self.storage.get_meta(session_id))?;
        let entries = block_on(self.storage.get_entries(
            session_id,
            QueryOptions {
                sort: SortOrder::Ascending,
                ..Default::default()
            },
        ))?;

        Ok(SessionInfo {
            session_id: meta.session_id,
            agent_name: self.agent_name.clone(),
            model_name: self.model.config().model.clone(),
            token_usage: meta.total_tokens as u32,
            storage_count: entries.len(),
            pending: false,
        })
    }

    fn get_storage_list(&self, session_id: &str) -> Result<Vec<StorageItem>, ApiError> {
        let entries = block_on(self.storage.get_entries(
            session_id,
            QueryOptions {
                sort: SortOrder::Ascending,
                ..Default::default()
            },
        ))?;
        Ok(storage_items_from_entries(&entries))
    }

    fn get_chat_history(
        &self,
        session_id: &str,
    ) -> Result<Vec<(HistoryMessageRole, String)>, ApiError> {
        let entries = block_on(self.storage.get_entries(
            session_id,
            QueryOptions {
                sort: SortOrder::Ascending,
                ..Default::default()
            },
        ))?;
        Ok(history_from_entries(&entries))
    }

    fn reset_session(&self, session_id: &str) -> Result<(), ApiError> {
        let mut meta = block_on(self.storage.get_meta(session_id))?;
        block_on(self.storage.delete_session(session_id))?;
        meta.entry_count = 0;
        meta.total_tokens = 0;
        meta.updated_at = Utc::now();
        block_on(self.storage.create_session(meta))?;
        Ok(())
    }
}

fn spawn_worker(
    api: LocalAgentApi,
    command_rx: Receiver<BackendCommand>,
    ui_tx: TokioSender<UiEvent>,
) {
    thread::spawn(move || {
        while let Ok(command) = command_rx.recv() {
            match command {
                BackendCommand::Initialize => {
                    if let Err(error) = handle_initialize(&api, &ui_tx) {
                        let _ = ui_tx.blocking_send(UiEvent::Error(error.to_string()));
                    }
                }
                BackendCommand::SendMessage(message) => {
                    if let Err(error) = api.send_message(api.session_id.as_str(), &message, &ui_tx)
                    {
                        let _ = ui_tx.blocking_send(UiEvent::Busy(false));
                        let _ = ui_tx.blocking_send(UiEvent::Error(error.to_string()));
                    }
                }
                BackendCommand::ResetSession => {
                    if let Err(error) = handle_reset(&api, &ui_tx) {
                        let _ = ui_tx.blocking_send(UiEvent::Error(error.to_string()));
                    }
                }
                BackendCommand::Shutdown => break,
            }
        }
    });
}

fn handle_initialize(api: &LocalAgentApi, ui_tx: &TokioSender<UiEvent>) -> Result<(), ApiError> {
    ui_tx
        .blocking_send(UiEvent::DebugLog(make_log(
            LogLevel::Info,
            format!("Connecting to session {}...", api.session_id.as_str()),
        )))
        .map_err(|error| ApiError::new(error.to_string()))?;
    ui_tx
        .blocking_send(UiEvent::ChatHistoryLoaded(
            api.get_chat_history(api.session_id.as_str())?,
        ))
        .map_err(|error| ApiError::new(error.to_string()))?;
    ui_tx
        .blocking_send(UiEvent::StorageRefresh(
            api.get_storage_list(api.session_id.as_str())?,
        ))
        .map_err(|error| ApiError::new(error.to_string()))?;
    ui_tx
        .blocking_send(UiEvent::SessionInfo(
            api.get_session_info(api.session_id.as_str())?,
        ))
        .map_err(|error| ApiError::new(error.to_string()))?;
    Ok(())
}

fn handle_reset(api: &LocalAgentApi, ui_tx: &TokioSender<UiEvent>) -> Result<(), ApiError> {
    ui_tx
        .blocking_send(UiEvent::DebugLog(make_log(
            LogLevel::Info,
            String::from("Resetting session state"),
        )))
        .map_err(|error| ApiError::new(error.to_string()))?;
    api.reset_session(api.session_id.as_str())?;
    ui_tx
        .blocking_send(UiEvent::ResetCompleted)
        .map_err(|error| ApiError::new(error.to_string()))?;
    ui_tx
        .blocking_send(UiEvent::StorageRefresh(Vec::new()))
        .map_err(|error| ApiError::new(error.to_string()))?;
    ui_tx
        .blocking_send(UiEvent::SessionInfo(
            api.get_session_info(api.session_id.as_str())?,
        ))
        .map_err(|error| ApiError::new(error.to_string()))?;
    Ok(())
}

struct CliTools {
    local: ToolRegistry,
    mcp: Option<ToolRegistry>,
    allowed_tool_names: Option<BTreeSet<String>>,
}

impl Tools for CliTools {
    fn definitions(&self) -> Vec<provider::ToolDefinition> {
        let mut definitions = self.local.definitions();
        if let Some(mcp) = &self.mcp {
            definitions.extend(mcp.definitions());
        }
        self.filter_definitions(definitions)
    }

    fn get(&self, name: &str) -> Option<&dyn provider::Tool> {
        if let Some(allowed_tool_names) = &self.allowed_tool_names {
            if !allowed_tool_names.contains(name) {
                return None;
            }
        }
        self.local
            .get(name)
            .or_else(|| self.mcp.as_ref().and_then(|mcp| mcp.get(name)))
    }
}

impl CliTools {
    fn filter_definitions(
        &self,
        definitions: Vec<provider::ToolDefinition>,
    ) -> Vec<provider::ToolDefinition> {
        let Some(allowed_tool_names) = &self.allowed_tool_names else {
            return definitions;
        };

        definitions
            .into_iter()
            .filter(|definition| allowed_tool_names.contains(&definition.name))
            .collect()
    }
}

fn build_default_tools(tool_root: PathBuf) -> Result<ToolRegistry, Box<dyn Error>> {
    let exec_runtime = ExecRuntime::new(default_exec_workdir()?)?;
    Ok(ToolRegistry::new()
        .with_tool(ReadFileTool::new(tool_root.clone())?)
        .with_tool(WriteFileTool::new(tool_root.clone())?)
        .with_tool(EditFileTool::new(tool_root.clone())?)
        .with_tool(TodoTool::new(tool_root.clone())?)
        .with_tool(ExecTool::from_runtime(exec_runtime.clone()))
        .with_tool(ProcessTool::new(exec_runtime)))
}

fn default_exec_workdir() -> Result<PathBuf, Box<dyn Error>> {
    if let Some(home) = user_home_dir() {
        if home.exists() && home.is_dir() {
            return Ok(home);
        }
    }

    Ok(env::current_dir()?)
}

fn user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        env::var_os("USERPROFILE").map(PathBuf::from).or_else(|| {
            let drive = env::var_os("HOMEDRIVE")?;
            let path = env::var_os("HOMEPATH")?;
            Some(PathBuf::from(drive).join(path))
        })
    }

    #[cfg(not(windows))]
    {
        env::var_os("HOME").map(PathBuf::from)
    }
}

async fn build_cli_tools(
    tool_root: PathBuf,
    mcp_config_path: Option<&Path>,
    agent_config: Option<&AgentConfig>,
) -> Result<CliTools, Box<dyn Error>> {
    let local = build_default_tools(tool_root)?;

    let Some(mcp_config_path) = mcp_config_path else {
        return finalize_cli_tools(CliTools {
            local,
            mcp: None,
            allowed_tool_names: agent_config.and_then(allowed_tool_names),
        });
    };

    let config_contents = fs::read_to_string(mcp_config_path).map_err(|error| {
        format!(
            "failed to read MCP config from {}: {error}",
            mcp_config_path.display()
        )
    })?;
    let config = McpConfig::from_json_str(&config_contents)?;
    let mcp = load_mcp_provider_tools(&config).await?;

    finalize_cli_tools(CliTools {
        local,
        mcp: Some(mcp),
        allowed_tool_names: agent_config.and_then(allowed_tool_names),
    })
}

async fn ensure_session_exists(
    storage: &dyn SessionStorage,
    session_id: &SessionId,
    session_title: Option<String>,
) -> Result<(), StorageError> {
    match storage.get_meta(session_id.as_str()).await {
        Ok(_) => Ok(()),
        Err(StorageError::NotFound(_)) => {
            let now = Utc::now();
            storage
                .create_session(SessionMeta {
                    session_id: session_id.as_str().to_string(),
                    created_at: now,
                    updated_at: now,
                    entry_count: 0,
                    total_tokens: 0,
                    parent_session_id: None,
                    branch_entry_id: None,
                    referenced_resources: Vec::new(),
                    extension: session_title.map(|title| serde_json::json!({ "title": title })),
                })
                .await
        }
        Err(error) => Err(error),
    }
}

fn ensure_parent_directory(path: &Path) -> Result<(), Box<dyn Error>> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    Ok(())
}

fn env_var(key: &str) -> Option<String> {
    env::var(key).ok().filter(|value| !value.trim().is_empty())
}

fn build_agent_system_prompt(
    runtime_system_prompt: Option<&str>,
    agent_config: Option<&AgentConfig>,
    skills: &[Skill],
) -> Option<String> {
    let config_system_prompt = agent_config.and_then(|config| config.system_prompt.as_deref());
    let skills_prompt = agent_config
        .and_then(|config| config.skills_dir.as_ref())
        .and_then(|skills_dir| configured_skills_prompt(skills_dir, skills));

    let base = compose_system_prompt(runtime_system_prompt, config_system_prompt);
    let instructions_xml = (!base.trim().is_empty()).then(|| {
        format!("<instructions>\n{}\n</instructions>", base.trim())
    });
    let prompt = compose_system_prompt(instructions_xml.as_deref(), skills_prompt.as_deref());

    (!prompt.trim().is_empty()).then_some(prompt)
}

fn allowed_tool_names(agent_config: &AgentConfig) -> Option<BTreeSet<String>> {
    (!agent_config.tools.is_empty()).then(|| agent_config.tools.iter().cloned().collect())
}

fn finalize_cli_tools(tools: CliTools) -> Result<CliTools, Box<dyn Error>> {
    if let Some(allowed_tool_names) = &tools.allowed_tool_names {
        let available_tool_names = tools
            .local
            .definitions()
            .into_iter()
            .chain(
                tools
                    .mcp
                    .as_ref()
                    .into_iter()
                    .flat_map(|registry| registry.definitions().into_iter()),
            )
            .map(|definition| definition.name)
            .collect::<BTreeSet<_>>();
        let missing_tool_names = allowed_tool_names
            .difference(&available_tool_names)
            .cloned()
            .collect::<Vec<_>>();
        if !missing_tool_names.is_empty() {
            return Err(format!(
                "agent config references unavailable tools: {}",
                missing_tool_names.join(", ")
            )
            .into());
        }
    }

    Ok(tools)
}

pub(super) fn load_agent_skills(agent_config: Option<&AgentConfig>) -> Result<Vec<Skill>, Box<dyn Error>> {
    let Some(agent_config) = agent_config else {
        return Ok(Vec::new());
    };

    if agent_config.skills.is_empty() {
        return Ok(Vec::new());
    }

    let Some(skills_dir) = agent_config.skills_dir.as_ref() else {
        eprintln!(
            "OpenCompany warning: agent config lists skills but `skills_dir` is not set; skipping skills"
        );
        return Ok(Vec::new());
    };

    if !skills_dir.exists() {
        eprintln!(
            "OpenCompany warning: skills directory does not exist: {}; skipping skills",
            skills_dir.display()
        );
        return Ok(Vec::new());
    }

    if !skills_dir.is_dir() {
        eprintln!(
            "OpenCompany warning: `skills_dir` is not a directory: {}; skipping skills",
            skills_dir.display()
        );
        return Ok(Vec::new());
    }

    let loader = SkillLoader::new(skills_dir)?;
    let skills_by_name = loader
        .load_all()?
        .into_iter()
        .map(|skill| (skill.name.clone(), skill))
        .collect::<BTreeMap<_, _>>();

    let mut configured_skills = Vec::new();
    for skill_name in &agent_config.skills {
        match skills_by_name.get(skill_name) {
            Some(skill) => configured_skills.push(skill.clone()),
            None => eprintln!(
                "OpenCompany warning: configured skill not found (no matching SKILL.md name): {skill_name}"
            ),
        }
    }

    Ok(configured_skills)
}

fn missing_env_error(key: &str) -> Box<dyn Error> {
    format!("missing required configuration: {key}").into()
}

fn agent_event_to_log(event: &AgentEvent) -> Option<crate::event::LogEntry> {
    let message = match &event.kind {
        AgentEventKind::Lifecycle(payload) => match payload.phase {
            AgentLifecyclePhase::Started => {
                format!(
                    "agent started{}",
                    optional_detail(payload.detail.as_deref())
                )
            }
            AgentLifecyclePhase::Finished => {
                format!(
                    "agent finished{}",
                    optional_detail(payload.detail.as_deref())
                )
            }
            AgentLifecyclePhase::Error => {
                format!("agent error{}", optional_detail(payload.detail.as_deref()))
            }
            _ => String::from("agent lifecycle update"),
        },
        AgentEventKind::ModelDelta(payload) => format!("model delta: {}", payload.delta),
        AgentEventKind::Delta(payload) => format!("assistant delta: {}", payload.delta),
        AgentEventKind::ToolCall(payload) => format!(
            "tool call {} {}",
            payload.name.as_deref().unwrap_or("<unknown>"),
            payload.call_id
        ),
        AgentEventKind::ToolCallUpdate(payload) => format!("tool update {}", payload.call_id),
        AgentEventKind::ToolCallProgress(payload) => {
            format!("tool progress {} {}", payload.call_id, payload.output)
        }
        AgentEventKind::ToolCallResult(payload) => format!(
            "tool {} {}",
            if payload.is_error { "error" } else { "result" },
            payload.call_id
        ),
        AgentEventKind::Extension(payload) => format!(
            "event {} {}",
            payload.name,
            payload.data.clone().unwrap_or_default()
        ),
        _ => return None,
    };

    Some(make_log(
        match event.kind {
            AgentEventKind::Lifecycle(ref payload)
                if matches!(payload.phase, AgentLifecyclePhase::Error) =>
            {
                LogLevel::Error
            }
            AgentEventKind::ModelDelta(_) => LogLevel::Network,
            _ => LogLevel::Info,
        },
        message,
    ))
}

fn assistant_delta_from_event(event: &AgentEvent) -> Option<String> {
    match &event.kind {
        AgentEventKind::Delta(payload) => Some(payload.delta.clone()),
        _ => None,
    }
}

fn provider_usage_total_from_event(event: &AgentEvent) -> Option<u32> {
    match &event.kind {
        AgentEventKind::Extension(payload) if payload.name == "provider.usage" => payload
            .data
            .as_deref()
            .and_then(|data| serde_json::from_str::<serde_json::Value>(data).ok())
            .and_then(|value| value.get("total_tokens").and_then(|token| token.as_u64()))
            .map(|value| value as u32),
        _ => None,
    }
}

fn optional_detail(detail: Option<&str>) -> String {
    detail.map(|value| format!(": {value}")).unwrap_or_default()
}

#[cfg(test)]
mod tests;
