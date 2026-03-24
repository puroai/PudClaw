mod exec;
mod local_text;
mod process;
mod runtime;
mod todo;
mod tool_schemas;

pub use exec::ExecTool;
pub use local_text::{EditFileTool, LocalTextTools, ReadFileTool, WriteFileTool};
pub use process::ProcessTool;
pub use runtime::{
    ClearSessionsResponse, ExecRequest, ExecResponse, ExecRuntime, ProcessListResponse,
    ProcessLogResponse, ProcessMutationResponse, ProcessPollResponse, ProcessRequest,
    ProcessSessionStatus, ProcessSessionView, RemoveSessionResponse,
};
pub use todo::{TodoItem, TodoStatus, TodoTool};

pub struct ToolsLibrarySummary {
    pub name: &'static str,
    pub purpose: &'static str,
}

pub fn tools_library_summary() -> ToolsLibrarySummary {
    ToolsLibrarySummary {
        name: "opencompany-extensions-tools",
        purpose:
            "Provide concrete provider-compatible tools for local coding and runtime workflows.",
    }
}

#[cfg(test)]
mod tests;
