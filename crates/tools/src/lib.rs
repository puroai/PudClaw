#![doc = "Deprecated compatibility shim. Prefer importing tool implementations from `opencompany_extensions`."]

pub use opencompany_extensions::{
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
        name: "opencompany-tools",
        purpose:
            "Deprecated compatibility shim that re-exports tool implementations from opencompany-extensions.",
    }
}

#[cfg(test)]
mod tests;
