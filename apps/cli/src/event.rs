#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Error,
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub level: LogLevel,
    pub message: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub session_id: String,
    pub agent_name: String,
    pub model_name: String,
    pub token_usage: u32,
    pub storage_count: usize,
    pub pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageItem {
    pub id: String,
    pub content: String,
    pub timestamp: String,
    pub token_count: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryMessageRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEvent {
    DebugLog(LogEntry),
    SessionInfo(SessionInfo),
    ChatHistoryLoaded(Vec<(HistoryMessageRole, String)>),
    TokenUsage(u32),
    AssistantResponseDelta(String),
    AssistantResponseComplete(String),
    StorageRefresh(Vec<StorageItem>),
    Busy(bool),
    Error(String),
    ResetCompleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendCommand {
    Initialize,
    SendMessage(String),
    ResetSession,
    Shutdown,
}
