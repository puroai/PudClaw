use std::path::PathBuf;

use provider::{Tool, ToolError};
use serde_json::Value;

use super::runtime::{ExecRequest, ExecRuntime};
use super::tool_schemas;

const EXEC_TOOL_NAME: &str = "exec";

#[derive(Debug, Clone)]
pub struct ExecTool {
    runtime: ExecRuntime,
}

impl ExecTool {
    pub fn new(default_workdir: impl Into<PathBuf>) -> Result<Self, ToolError> {
        Ok(Self {
            runtime: ExecRuntime::new(default_workdir)?,
        })
    }

    pub fn from_runtime(runtime: ExecRuntime) -> Self {
        Self { runtime }
    }

    pub fn runtime(&self) -> &ExecRuntime {
        &self.runtime
    }
}

impl Tool for ExecTool {
    fn name(&self) -> &str {
        EXEC_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Run shell commands with foreground or background session semantics. Input JSON: {\"command\":\"...\",\"workdir\":\"optional/path\",\"env\":{\"KEY\":\"VALUE\"},\"yieldMs\":1000,\"background\":false,\"timeout\":60,\"pty\":false}. Long-running commands return {\"status\":\"running\",\"sessionId\":\"...\"} and must be managed with the process tool."
    }

    fn parameters_schema(&self) -> Option<Value> {
        Some(tool_schemas::exec())
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        let request: ExecRequest = serde_json::from_str(input)
            .map_err(|error| ToolError::new(format!("invalid exec input JSON: {error}")))?;
        let response = self.runtime.execute(request)?;
        serde_json::to_string(&response)
            .map_err(|error| ToolError::new(format!("failed to serialize exec output: {error}")))
    }
}
