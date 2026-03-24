use provider::{Tool, ToolError};
use serde_json::Value;

use super::runtime::{
    ClearSessionsResponse, ExecRuntime, ProcessListResponse, ProcessLogResponse,
    ProcessMutationResponse, ProcessPollResponse, ProcessRequest, RemoveSessionResponse,
};
use super::tool_schemas;

const PROCESS_TOOL_NAME: &str = "process";
const DEFAULT_LOG_LIMIT: usize = 4096;

#[derive(Debug, Clone)]
pub struct ProcessTool {
    runtime: ExecRuntime,
}

impl ProcessTool {
    pub fn new(runtime: ExecRuntime) -> Self {
        Self { runtime }
    }
}

impl Tool for ProcessTool {
    fn name(&self) -> &str {
        PROCESS_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Manage background exec sessions. Input JSON: {\"action\":\"list|poll|log|write|send-keys|submit|paste|kill|clear|remove\",...}. Use sessionId from exec running responses to inspect output, write stdin, terminate, or remove cached sessions."
    }

    fn parameters_schema(&self) -> Option<Value> {
        Some(tool_schemas::process())
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        let request: ProcessRequest = serde_json::from_str(input)
            .map_err(|error| ToolError::new(format!("invalid process input JSON: {error}")))?;

        match request {
            ProcessRequest::List => serialize(&ProcessListResponse {
                sessions: self.runtime.list_sessions(),
            }),
            ProcessRequest::Poll { session_id } => {
                let response: ProcessPollResponse = self.runtime.poll_session(&session_id)?;
                serialize(&response)
            }
            ProcessRequest::Log {
                session_id,
                offset,
                limit,
            } => {
                let response: ProcessLogResponse = self.runtime.session_log(
                    &session_id,
                    offset.unwrap_or(0),
                    limit.unwrap_or(DEFAULT_LOG_LIMIT),
                )?;
                serialize(&response)
            }
            ProcessRequest::Write {
                session_id,
                data,
                eof,
            } => {
                let response: ProcessMutationResponse =
                    self.runtime
                        .write_session(&session_id, &data, eof.unwrap_or(false))?;
                serialize(&response)
            }
            ProcessRequest::SendKeys { session_id, keys } => {
                let response: ProcessMutationResponse =
                    self.runtime.send_keys(&session_id, &keys)?;
                serialize(&response)
            }
            ProcessRequest::Submit { session_id } => {
                let response: ProcessMutationResponse = self.runtime.submit_session(&session_id)?;
                serialize(&response)
            }
            ProcessRequest::Paste {
                session_id,
                text,
                bracketed,
            } => {
                let response: ProcessMutationResponse =
                    self.runtime
                        .paste_session(&session_id, &text, bracketed.unwrap_or(false))?;
                serialize(&response)
            }
            ProcessRequest::Kill { session_id } => {
                let response: ProcessMutationResponse = self.runtime.kill_session(&session_id)?;
                serialize(&response)
            }
            ProcessRequest::Clear => {
                let response: ClearSessionsResponse = self.runtime.clear_finished();
                serialize(&response)
            }
            ProcessRequest::Remove { session_id } => {
                let response: RemoveSessionResponse = self.runtime.remove_session(&session_id)?;
                serialize(&response)
            }
        }
    }
}

fn serialize<T: serde::Serialize>(value: &T) -> Result<String, ToolError> {
    serde_json::to_string(value)
        .map_err(|error| ToolError::new(format!("failed to serialize process output: {error}")))
}
