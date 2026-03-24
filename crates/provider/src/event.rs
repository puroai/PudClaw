use std::collections::BTreeMap;

pub type ProviderEventMetadata = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderEvent {
    pub kind: ProviderEventKind,
    pub metadata: ProviderEventMetadata,
}

impl ProviderEvent {
    pub fn new(kind: ProviderEventKind) -> Self {
        Self {
            kind,
            metadata: ProviderEventMetadata::new(),
        }
    }

    pub fn response_started(
        response_id: Option<impl Into<String>>,
        model: Option<impl Into<String>>,
    ) -> Self {
        Self::new(ProviderEventKind::ResponseStarted(
            ProviderResponseStartedEvent {
                response_id: response_id.map(Into::into),
                model: model.map(Into::into),
            },
        ))
    }

    pub fn text_delta(delta: impl Into<String>) -> Self {
        Self::new(ProviderEventKind::TextDelta(ProviderTextDeltaEvent {
            delta: delta.into(),
        }))
    }

    pub fn tool_call_delta(
        call_index: usize,
        call_id: Option<impl Into<String>>,
        name_delta: Option<impl Into<String>>,
        arguments_delta: Option<impl Into<String>>,
    ) -> Self {
        Self::new(ProviderEventKind::ToolCallDelta(
            ProviderToolCallDeltaEvent {
                call_index,
                call_id: call_id.map(Into::into),
                name_delta: name_delta.map(Into::into),
                arguments_delta: arguments_delta.map(Into::into),
            },
        ))
    }

    pub fn response_completed(finish_reason: Option<impl Into<String>>) -> Self {
        Self::new(ProviderEventKind::ResponseCompleted(
            ProviderResponseCompletedEvent {
                finish_reason: finish_reason.map(Into::into),
            },
        ))
    }

    pub fn usage(prompt_tokens: u32, completion_tokens: u32, total_tokens: u32) -> Self {
        Self::new(ProviderEventKind::Usage(ProviderUsageEvent {
            prompt_tokens,
            completion_tokens,
            total_tokens,
        }))
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self::new(ProviderEventKind::Error(ProviderErrorEvent {
            message: message.into(),
        }))
    }

    pub fn raw(event: Option<impl Into<String>>, data: impl Into<String>) -> Self {
        Self::new(ProviderEventKind::Raw(ProviderRawEvent {
            event: event.map(Into::into),
            data: data.into(),
        }))
    }

    pub fn with_metadata(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata.insert(key.into(), value.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProviderEventKind {
    ResponseStarted(ProviderResponseStartedEvent),
    TextDelta(ProviderTextDeltaEvent),
    ToolCallDelta(ProviderToolCallDeltaEvent),
    Usage(ProviderUsageEvent),
    ResponseCompleted(ProviderResponseCompletedEvent),
    Error(ProviderErrorEvent),
    Raw(ProviderRawEvent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderResponseStartedEvent {
    pub response_id: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderTextDeltaEvent {
    pub delta: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderToolCallDeltaEvent {
    pub call_index: usize,
    pub call_id: Option<String>,
    pub name_delta: Option<String>,
    pub arguments_delta: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderUsageEvent {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderResponseCompletedEvent {
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderErrorEvent {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRawEvent {
    pub event: Option<String>,
    pub data: String,
}
