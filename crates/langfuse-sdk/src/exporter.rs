use std::collections::BTreeMap;

use opencompany_core::{AgentEvent, AgentEventKind};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::client::{IngestionEvent, LangfuseClient};
use crate::error::LangfuseError;

#[derive(Debug, Clone)]
pub struct LangfuseAgentExporter {
    client: LangfuseClient,
    session_id: String,
    user_input: String,
    flush_batch_size: usize,
    trace_id: Option<String>,
    pending: Vec<IngestionEvent>,
    latest_model_request_by_step: BTreeMap<usize, Value>,
    pending_model_rounds: BTreeMap<usize, PendingModelRound>,
    pending_tool_calls: BTreeMap<String, PendingToolCall>,
}

impl LangfuseAgentExporter {
    pub fn new(
        client: LangfuseClient,
        session_id: impl Into<String>,
        user_input: impl Into<String>,
    ) -> Self {
        let flush_batch_size = client.config().flush_batch_size;
        Self {
            client,
            session_id: session_id.into(),
            user_input: user_input.into(),
            flush_batch_size,
            trace_id: None,
            pending: Vec::new(),
            latest_model_request_by_step: BTreeMap::new(),
            pending_model_rounds: BTreeMap::new(),
            pending_tool_calls: BTreeMap::new(),
        }
    }

    pub fn record_agent_event(&mut self, event: &AgentEvent) -> Result<(), LangfuseError> {
        match &event.kind {
            AgentEventKind::Extension(payload) if payload.name == "opencompany.model.request" => {
                if let Some(payload_value) = parse_json_value(payload.data.as_deref()) {
                    if let Some(step) = step_from_event(event) {
                        self.latest_model_request_by_step
                            .insert(step, payload_value.clone());
                        self.pending_model_rounds.insert(
                            step,
                            PendingModelRound {
                                request: payload_value,
                                assistant_output: String::new(),
                                tool_calls: Vec::new(),
                            },
                        );
                    }
                }
            }
            AgentEventKind::Delta(payload) => {
                if let Some(step) = step_from_event(event) {
                    if let Some(round) = self.pending_model_rounds.get_mut(&step) {
                        round.assistant_output.push_str(&payload.delta);
                    }
                }
            }
            AgentEventKind::ToolCall(payload) => {
                if let Some(step) = step_from_event(event) {
                    if let Some(round) = self.pending_model_rounds.get_mut(&step) {
                        round.tool_calls.push(json!({
                            "tool_call_id": payload.call_id.clone(),
                            "tool_name": payload.name.clone(),
                            "tool_input": parse_json_value(payload.input.as_deref()).unwrap_or_else(|| {
                                payload
                                    .input
                                    .clone()
                                    .map(Value::String)
                                    .unwrap_or(Value::Null)
                            }),
                        }));
                    }
                }
                self.pending_tool_calls.insert(
                    payload.call_id.clone(),
                    PendingToolCall {
                        step: step_from_event(event),
                        tool_name: payload.name.clone(),
                        tool_input: payload.input.clone(),
                        progress_updates: Vec::new(),
                    },
                );
            }
            AgentEventKind::ToolCallUpdate(payload) => {
                if let Some(pending_call) = self.pending_tool_calls.get_mut(&payload.call_id) {
                    if payload.name_delta.is_some() {
                        pending_call.tool_name = payload.name_delta.clone();
                    }
                    if let Some(input_delta) = payload.input_delta.as_ref() {
                        let merged_input = pending_call
                            .tool_input
                            .as_ref()
                            .map(|existing| format!("{existing}{input_delta}"))
                            .unwrap_or_else(|| input_delta.clone());
                        pending_call.tool_input = Some(merged_input);
                    }
                }
            }
            AgentEventKind::ToolCallProgress(payload) => {
                if let Some(pending_call) = self.pending_tool_calls.get_mut(&payload.call_id) {
                    pending_call.progress_updates.push(payload.output.clone());
                }
            }
            AgentEventKind::ToolCallResult(payload) => {
                let trace_id = self.trace_id_for_event(event);
                let pending_call = self.pending_tool_calls.remove(&payload.call_id);
                let step = pending_call
                    .as_ref()
                    .and_then(|call| call.step)
                    .or_else(|| step_from_event(event));

                if let Some(step) = step {
                    if let Some(round) = self.pending_model_rounds.remove(&step) {
                        self.latest_model_request_by_step.remove(&step);
                        self.pending.push(model_round_event_to_langfuse_event(
                            &trace_id, event, step, round,
                        ));
                    }
                }

                self.pending.push(tool_round_event_to_langfuse_event(
                    &trace_id,
                    event,
                    pending_call,
                    payload.call_id.clone(),
                    payload.output.clone(),
                    payload.is_error,
                ));
            }
            _ => {}
        }

        self.flush_if_needed()
    }

    pub fn complete_success(&mut self, output: &str) -> Result<(), LangfuseError> {
        self.complete("completed", Some(output), None)
    }

    pub fn complete_failure(&mut self, error_message: &str) -> Result<(), LangfuseError> {
        self.complete("failed", None, Some(error_message))
    }

    fn complete(
        &mut self,
        status: &str,
        output: Option<&str>,
        error_message: Option<&str>,
    ) -> Result<(), LangfuseError> {
        let trace_id = self.trace_id.take().unwrap_or_else(|| Uuid::new_v4().to_string());

        if let Some((step, round)) = self.pending_model_rounds.pop_last() {
            self.latest_model_request_by_step.remove(&step);
            self.pending.push(final_model_round_event_to_langfuse_event(
                &trace_id,
                step,
                round.request,
                output,
                error_message,
                status,
            ));
        } else if let Some((step, request)) = self
            .latest_model_request_by_step
            .iter()
            .next_back()
            .map(|(step, request)| (*step, request.clone()))
        {
            self.pending.push(final_model_round_event_to_langfuse_event(
                &trace_id,
                step,
                request,
                output,
                error_message,
                status,
            ));
        }

        for (step, round) in std::mem::take(&mut self.pending_model_rounds) {
            self.pending.push(model_round_event_without_event(
                &trace_id,
                step,
                round,
            ));
        }

        let trace_event = IngestionEvent::new(
            "trace-create",
            json!({
                "id": trace_id,
                "name": "opencompany.agent.run",
                "sessionId": self.session_id,
                "input": self.user_input,
                "output": {
                    "final_output": output,
                    "error": error_message,
                    "status": status,
                },
                "release": self.client.config().release,
                "environment": self.client.config().environment,
            }),
        );

        let mut batch = Vec::with_capacity(self.pending.len() + 1);
        batch.push(trace_event);
        batch.append(&mut self.pending);
        self.client.ingest(&batch)
    }

    fn trace_id_for_event(&mut self, event: &AgentEvent) -> String {
        if let Some(trace_id) = self.trace_id.as_ref() {
            return trace_id.clone();
        }

        let trace_id = event
            .run_id
            .clone()
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        self.trace_id = Some(trace_id.clone());
        trace_id
    }

    fn flush_if_needed(&mut self) -> Result<(), LangfuseError> {
        if self.pending.len() < self.flush_batch_size {
            return Ok(());
        }
        self.flush_all()
    }

    fn flush_all(&mut self) -> Result<(), LangfuseError> {
        if self.pending.is_empty() {
            return Ok(());
        }

        let batch = std::mem::take(&mut self.pending);
        self.client.ingest(&batch)
    }
}

fn model_round_event_to_langfuse_event(
    trace_id: &str,
    event: &AgentEvent,
    step: usize,
    round: PendingModelRound,
) -> IngestionEvent {
    IngestionEvent::new(
        "generation-create",
        json!({
            "id": Uuid::new_v4().to_string(),
            "traceId": trace_id,
            "name": "agent.round.model",
            "input": round.request,
            "output": {
                "assistant_output": (!round.assistant_output.trim().is_empty()).then_some(round.assistant_output),
                "tool_calls": round.tool_calls,
            },
            "level": "DEFAULT",
            "metadata": {
                "step": step,
                "run_id": event.run_id,
                "message_id": event.message_id,
                "opencompany_metadata": event.metadata,
            }
        }),
    )
}

fn model_round_event_without_event(
    trace_id: &str,
    step: usize,
    round: PendingModelRound,
) -> IngestionEvent {
    IngestionEvent::new(
        "generation-create",
        json!({
            "id": Uuid::new_v4().to_string(),
            "traceId": trace_id,
            "name": "agent.round.model",
            "input": round.request,
            "output": {
                "assistant_output": (!round.assistant_output.trim().is_empty()).then_some(round.assistant_output),
                "tool_calls": round.tool_calls,
            },
            "level": "DEFAULT",
            "metadata": {
                "step": step,
            }
        }),
    )
}

fn tool_round_event_to_langfuse_event(
    trace_id: &str,
    event: &AgentEvent,
    pending_call: Option<PendingToolCall>,
    call_id: String,
    tool_output: String,
    is_error: bool,
) -> IngestionEvent {
    let step = pending_call
        .as_ref()
        .and_then(|call| call.step)
        .or_else(|| step_from_event(event));
    let tool_name = pending_call
        .as_ref()
        .and_then(|call| call.tool_name.clone())
        .or_else(|| event.metadata.get("tool_name").cloned())
        .unwrap_or_else(|| "unknown".to_string());
    let tool_input = pending_call.as_ref().and_then(|call| call.tool_input.clone());
    let progress_updates = pending_call
        .as_ref()
        .map(|call| call.progress_updates.clone())
        .unwrap_or_default();

    IngestionEvent::new(
        "span-create",
        json!({
            "id": Uuid::new_v4().to_string(),
            "traceId": trace_id,
            "name": "agent.round.tool",
            "input": parse_json_value(tool_input.as_deref()).unwrap_or_else(|| {
                tool_input
                    .map(Value::String)
                    .unwrap_or(Value::Null)
            }),
            "output": {
                "tool_result": tool_output,
                "is_error": is_error,
                "progress_updates": progress_updates,
            },
            "level": if is_error { "ERROR" } else { "DEFAULT" },
            "metadata": {
                "tool_name": tool_name,
                "tool_call_id": call_id,
                "step": step,
                "run_id": event.run_id,
                "message_id": event.message_id,
                "opencompany_metadata": event.metadata,
            }
        }),
    )
}

fn final_model_round_event_to_langfuse_event(
    trace_id: &str,
    step: usize,
    request: Value,
    output: Option<&str>,
    error_message: Option<&str>,
    status: &str,
) -> IngestionEvent {
    IngestionEvent::new(
        "generation-create",
        json!({
            "id": Uuid::new_v4().to_string(),
            "traceId": trace_id,
            "name": "agent.round.model",
            "input": request,
            "output": {
                "assistant_output": output,
                "error": error_message,
                "status": status,
            },
            "level": if status == "failed" { "ERROR" } else { "DEFAULT" },
            "metadata": {
                "step": step,
                "status": status,
            }
        }),
    )
}

fn step_from_event(event: &AgentEvent) -> Option<usize> {
    event
        .metadata
        .get("step")
        .and_then(|value| value.parse::<usize>().ok())
}

fn parse_json_value(payload: Option<&str>) -> Option<Value> {
    let payload = payload?;
    serde_json::from_str::<Value>(payload)
        .ok()
        .or_else(|| Some(Value::String(payload.to_string())))
}

#[derive(Debug, Clone)]
struct PendingToolCall {
    step: Option<usize>,
    tool_name: Option<String>,
    tool_input: Option<String>,
    progress_updates: Vec<String>,
}

#[derive(Debug, Clone)]
struct PendingModelRound {
    request: Value,
    assistant_output: String,
    tool_calls: Vec<Value>,
}
