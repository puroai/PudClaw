use std::collections::BTreeSet;

use provider::{ProviderEvent, ProviderEventKind};

pub type AgentEventMetadata = std::collections::BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentEvent {
    pub run_id: Option<String>,
    pub message_id: Option<String>,
    pub kind: AgentEventKind,
    pub metadata: AgentEventMetadata,
}

impl AgentEvent {
    pub fn new(kind: AgentEventKind) -> Self {
        Self {
            run_id: None,
            message_id: None,
            kind,
            metadata: AgentEventMetadata::new(),
        }
    }

    pub fn lifecycle(phase: AgentLifecyclePhase, detail: Option<impl Into<String>>) -> Self {
        Self::new(AgentEventKind::Lifecycle(AgentLifecycleEvent {
            phase,
            detail: detail.map(Into::into),
        }))
    }

    pub fn started(detail: Option<impl Into<String>>) -> Self {
        Self::lifecycle(AgentLifecyclePhase::Started, detail)
    }

    pub fn finished(detail: Option<impl Into<String>>) -> Self {
        Self::lifecycle(AgentLifecyclePhase::Finished, detail)
    }

    pub fn failed(detail: impl Into<String>) -> Self {
        Self::lifecycle(AgentLifecyclePhase::Error, Some(detail))
    }

    pub fn model_delta(delta: impl Into<String>) -> Self {
        Self::new(AgentEventKind::ModelDelta(AgentModelDeltaEvent {
            delta: delta.into(),
        }))
    }

    pub fn delta(delta: impl Into<String>) -> Self {
        Self::new(AgentEventKind::Delta(AgentDeltaEvent {
            delta: delta.into(),
        }))
    }

    pub fn tool_call(
        call_id: impl Into<String>,
        name: Option<impl Into<String>>,
        input: Option<impl Into<String>>,
    ) -> Self {
        Self::new(AgentEventKind::ToolCall(AgentToolCallEvent {
            call_id: call_id.into(),
            name: name.map(Into::into),
            input: input.map(Into::into),
        }))
    }

    pub fn tool_call_update(
        call_id: impl Into<String>,
        name_delta: Option<impl Into<String>>,
        input_delta: Option<impl Into<String>>,
    ) -> Self {
        Self::new(AgentEventKind::ToolCallUpdate(AgentToolCallUpdateEvent {
            call_id: call_id.into(),
            name_delta: name_delta.map(Into::into),
            input_delta: input_delta.map(Into::into),
        }))
    }

    pub fn tool_call_result(
        call_id: impl Into<String>,
        output: impl Into<String>,
        is_error: bool,
    ) -> Self {
        Self::new(AgentEventKind::ToolCallResult(AgentToolCallResultEvent {
            call_id: call_id.into(),
            output: output.into(),
            is_error,
        }))
    }

    pub fn tool_call_progress(call_id: impl Into<String>, output: impl Into<String>) -> Self {
        Self::new(AgentEventKind::ToolCallProgress(
            AgentToolCallProgressEvent {
                call_id: call_id.into(),
                output: output.into(),
            },
        ))
    }

    pub fn extension(name: impl Into<String>, data: Option<impl Into<String>>) -> Self {
        Self::new(AgentEventKind::Extension(AgentExtensionEvent {
            name: name.into(),
            data: data.map(Into::into),
        }))
    }

    pub fn with_metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), value.into());
        self
    }

    pub fn with_run_id(mut self, run_id: impl Into<String>) -> Self {
        self.run_id = Some(run_id.into());
        self
    }

    pub fn with_message_id(mut self, message_id: impl Into<String>) -> Self {
        self.message_id = Some(message_id.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AgentEventKind {
    Lifecycle(AgentLifecycleEvent),
    ModelDelta(AgentModelDeltaEvent),
    Delta(AgentDeltaEvent),
    ToolCall(AgentToolCallEvent),
    ToolCallUpdate(AgentToolCallUpdateEvent),
    ToolCallProgress(AgentToolCallProgressEvent),
    ToolCallResult(AgentToolCallResultEvent),
    Extension(AgentExtensionEvent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentLifecycleEvent {
    pub phase: AgentLifecyclePhase,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum AgentLifecyclePhase {
    Started,
    Finished,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDeltaEvent {
    pub delta: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentModelDeltaEvent {
    pub delta: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentToolCallEvent {
    pub call_id: String,
    pub name: Option<String>,
    pub input: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentToolCallUpdateEvent {
    pub call_id: String,
    pub name_delta: Option<String>,
    pub input_delta: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentToolCallProgressEvent {
    pub call_id: String,
    pub output: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentToolCallResultEvent {
    pub call_id: String,
    pub output: String,
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentExtensionEvent {
    pub name: String,
    pub data: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct ProviderEventAdapter {
    seen_tool_calls: BTreeSet<String>,
}

impl ProviderEventAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn saw_tool_call(&self) -> bool {
        !self.seen_tool_calls.is_empty()
    }

    pub fn translate(&mut self, event: ProviderEvent) -> Vec<AgentEvent> {
        match event.kind {
            ProviderEventKind::ResponseStarted(_) | ProviderEventKind::ResponseCompleted(_) => {
                Vec::new()
            }
            ProviderEventKind::TextDelta(payload) => {
                vec![
                    copy_metadata(
                        AgentEvent::model_delta(payload.delta.clone()),
                        event.metadata.clone(),
                    ),
                    copy_metadata(AgentEvent::delta(payload.delta), event.metadata),
                ]
            }
            ProviderEventKind::ToolCallDelta(payload) => {
                let call_id = payload
                    .call_id
                    .clone()
                    .unwrap_or_else(|| format!("provider-tool-call-{}", payload.call_index));

                let agent_event = if self.seen_tool_calls.insert(call_id.clone()) {
                    AgentEvent::tool_call(call_id, payload.name_delta, payload.arguments_delta)
                } else {
                    AgentEvent::tool_call_update(
                        call_id,
                        payload.name_delta,
                        payload.arguments_delta,
                    )
                };

                vec![copy_metadata(agent_event, event.metadata)]
            }
            ProviderEventKind::Usage(payload) => vec![copy_metadata(
                AgentEvent::extension(
                    "provider.usage",
                    Some(
                        serde_json::json!({
                            "prompt_tokens": payload.prompt_tokens,
                            "completion_tokens": payload.completion_tokens,
                            "total_tokens": payload.total_tokens,
                        })
                        .to_string(),
                    ),
                ),
                event.metadata,
            )],
            ProviderEventKind::Error(payload) => vec![copy_metadata(
                AgentEvent::failed(payload.message),
                event.metadata,
            )],
            ProviderEventKind::Raw(payload) => vec![copy_metadata(
                AgentEvent::extension(
                    payload.event.unwrap_or_else(|| "provider.raw".to_string()),
                    Some(payload.data),
                ),
                event.metadata,
            )],
            _ => vec![copy_metadata(
                AgentEvent::extension("provider.unknown", None::<String>),
                event.metadata,
            )],
        }
    }
}

fn copy_metadata(mut event: AgentEvent, metadata: AgentEventMetadata) -> AgentEvent {
    event.metadata = metadata;
    event
}
