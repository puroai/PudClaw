use crate::error::ModelError;
use crate::{ChatCompletionTool, ChatMessage, ChatUsage, Prompt, ProviderEvent};

/// One model-issued function call (OpenAI `tool_calls[]` item, after aggregation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

/// A single non-streaming completion turn: optional assistant text and/or tool calls.
#[derive(Debug, Clone, PartialEq)]
pub struct AssistantTurn {
    pub content: Option<String>,
    pub tool_calls: Vec<ModelToolCall>,
    pub finish_reason: Option<String>,
    pub model: Option<String>,
    pub usage: Option<ChatUsage>,
}

pub trait LanguageModel {
    fn generate(&self, prompt: &Prompt) -> Result<String, ModelError>;

    fn stream_generate(
        &self,
        prompt: &Prompt,
        on_event: &mut dyn FnMut(ProviderEvent),
    ) -> Result<String, ModelError> {
        on_event(ProviderEvent::response_started(
            None::<String>,
            None::<String>,
        ));

        let response = self.generate(prompt)?;
        if !response.is_empty() {
            on_event(ProviderEvent::text_delta(response.clone()));
        }

        on_event(ProviderEvent::response_completed(None::<String>));
        Ok(response)
    }

    /// Native OpenAI-style tool calling: one chat completion request, non-streaming.
    ///
    /// Implementations should emit lifecycle-style [`ProviderEvent`]s on `on_event` where practical
    /// (e.g. response started/completed, text delta for final assistant text, usage).
    fn chat_with_tools(
        &self,
        _messages: Vec<ChatMessage>,
        _tools: Vec<ChatCompletionTool>,
        _on_event: &mut dyn FnMut(ProviderEvent),
    ) -> Result<AssistantTurn, ModelError> {
        Err(ModelError::new(
            "this language model does not support native tool calling (chat_with_tools)",
        ))
    }
}
