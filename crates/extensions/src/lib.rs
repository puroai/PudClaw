mod session;
mod tools;

pub use session::{
    FileSessionStore, InMemorySessionStorage, InMemorySessionStore, SqliteSessionStorage,
    SqliteSessionStore, TokioEventBus,
};
pub use tools::{
    tools_library_summary, ClearSessionsResponse, EditFileTool, ExecRequest, ExecResponse,
    ExecRuntime, ExecTool, LocalTextTools, ProcessListResponse, ProcessLogResponse,
    ProcessMutationResponse, ProcessPollResponse, ProcessRequest, ProcessSessionStatus,
    ProcessSessionView, ProcessTool, ReadFileTool, RemoveSessionResponse, TodoItem, TodoStatus,
    TodoTool, ToolsLibrarySummary, WriteFileTool,
};

pub struct LibrarySummary {
    pub name: &'static str,
    pub purpose: &'static str,
}

pub fn library_summary() -> LibrarySummary {
    LibrarySummary {
        name: "opencompany-extensions",
        purpose: "Provide concrete extension implementations such as session storage, event bus adapters, and local tool integrations.",
    }
}

#[cfg(test)]
mod tests;
