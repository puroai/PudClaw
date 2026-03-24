use tokio::runtime::{Handle, Runtime};
use tokio::task;

use crate::{
    AssistantTurn, ChatCompletionRequest, ChatCompletionTool, ChatMessage, ChatToolChoice,
    ChatToolChoicePreset, LanguageModel, ModelError, ModelToolCall, Prompt, ProviderClient,
    ProviderConfig, ProviderEvent,
};

#[derive(Debug, Clone)]
pub struct ProviderLanguageModel {
    client: ProviderClient,
    system_prompt: Option<String>,
    /// When set, included as OpenAI Chat Completions `tools` on each request.
    completion_tools: Option<Vec<ChatCompletionTool>>,
    tool_choice: Option<ChatToolChoice>,
}

impl ProviderLanguageModel {
    pub fn new(client: ProviderClient, system_prompt: Option<String>) -> Self {
        Self {
            client,
            system_prompt,
            completion_tools: None,
            tool_choice: None,
        }
    }

    /// Attach OpenAI-style tool definitions (e.g. from [`crate::Tools::openai_completion_tools`]).
    pub fn with_completion_tools(mut self, tools: Vec<ChatCompletionTool>) -> Self {
        self.completion_tools = Some(tools);
        self
    }

    pub fn with_tool_choice(mut self, tool_choice: ChatToolChoice) -> Self {
        self.tool_choice = Some(tool_choice);
        self
    }

    pub fn config(&self) -> &ProviderConfig {
        self.client.config()
    }
}

impl LanguageModel for ProviderLanguageModel {
    fn chat_with_tools(
        &self,
        messages: Vec<ChatMessage>,
        tools: Vec<ChatCompletionTool>,
        on_event: &mut dyn FnMut(ProviderEvent),
    ) -> Result<AssistantTurn, ModelError> {
        let mut request = ChatCompletionRequest::new(self.client.config().model.clone(), messages);
        if !tools.is_empty() {
            request = request
                .with_tools(tools)
                .with_tool_choice(ChatToolChoice::Preset(ChatToolChoicePreset::Auto));
        }

        let response = match Handle::try_current() {
            Ok(handle) => task::block_in_place(|| handle.block_on(self.client.chat(request))),
            Err(_) => Runtime::new()
                .map_err(|error| ModelError::new(error.to_string()))?
                .block_on(self.client.chat(request)),
        }
        .map_err(|error| ModelError::new(error.to_string()))?;

        on_event(ProviderEvent::response_started(
            response.id.clone(),
            response.model.clone(),
        ));

        if let Some(usage) = response.usage {
            on_event(ProviderEvent::usage(
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.total_tokens,
            ));
        }

        let choice = response
            .choices
            .first()
            .ok_or_else(|| ModelError::new("provider returned no choices"))?;

        let msg = &choice.message;
        let content = msg.content_text();
        if let Some(text) = content.as_ref() {
            if !text.is_empty() {
                on_event(ProviderEvent::text_delta(text.clone()));
            }
        }

        let tool_calls: Vec<ModelToolCall> = msg
            .tool_calls
            .as_ref()
            .map(|calls| {
                calls
                    .iter()
                    .map(|c| ModelToolCall {
                        id: c.id.clone(),
                        name: c.function.name.clone(),
                        arguments: c.function.arguments.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        on_event(ProviderEvent::response_completed(choice.finish_reason.clone()));

        Ok(AssistantTurn {
            content,
            tool_calls,
            finish_reason: choice.finish_reason.clone(),
            model: response.model.clone(),
            usage: response.usage,
        })
    }

    fn generate(&self, prompt: &Prompt) -> Result<String, ModelError> {
        let request = build_request(
            &self.client,
            self.system_prompt.as_deref(),
            prompt,
            self.completion_tools.as_deref(),
            self.tool_choice.as_ref(),
        );
        let response = match Handle::try_current() {
            Ok(handle) => task::block_in_place(|| handle.block_on(self.client.chat(request))),
            Err(_) => Runtime::new()
                .map_err(|error| ModelError::new(error.to_string()))?
                .block_on(self.client.chat(request)),
        }
        .map_err(|error| ModelError::new(error.to_string()))?;

        response
            .first_message_text()
            .ok_or_else(|| ModelError::new("provider returned no assistant message"))
    }

    fn stream_generate(
        &self,
        prompt: &Prompt,
        on_event: &mut dyn FnMut(ProviderEvent),
    ) -> Result<String, ModelError> {
        let request = build_request(
            &self.client,
            self.system_prompt.as_deref(),
            prompt,
            self.completion_tools.as_deref(),
            self.tool_choice.as_ref(),
        );
        match Handle::try_current() {
            Ok(handle) => {
                task::block_in_place(|| handle.block_on(self.client.chat_stream(request, on_event)))
            }
            Err(_) => Runtime::new()
                .map_err(|error| ModelError::new(error.to_string()))?
                .block_on(self.client.chat_stream(request, on_event)),
        }
        .map_err(|error| ModelError::new(error.to_string()))
    }
}

fn build_request(
    client: &ProviderClient,
    system_prompt: Option<&str>,
    prompt: &Prompt,
    completion_tools: Option<&[ChatCompletionTool]>,
    tool_choice: Option<&ChatToolChoice>,
) -> ChatCompletionRequest {
    let mut messages = prompt.to_chat_messages();
    if let Some(system_prompt) = system_prompt {
        messages.insert(0, crate::ChatMessage::system(system_prompt.to_string()));
    }

    let messages = sanitize_chat_messages(messages);

    let mut request = ChatCompletionRequest::new(client.config().model.clone(), messages);
    if let Some(tools) = completion_tools {
        if !tools.is_empty() {
            request = request.with_tools(tools.to_vec());
        }
    }
    if let Some(choice) = tool_choice {
        request = request.with_tool_choice(choice.clone());
    }
    request
}

fn sanitize_chat_messages(messages: Vec<crate::ChatMessage>) -> Vec<crate::ChatMessage> {
    let mut sanitized: Vec<crate::ChatMessage> = Vec::new();

    for message in messages {
        if message.is_empty() {
            continue;
        }

        // Never merge `tool` messages or messages that carry `tool_calls` (OpenAI ordering).
        let mergeable = message.role != crate::Role::Tool && message.tool_calls.is_none();

        if mergeable {
            if let Some(last) = sanitized.last_mut() {
                let last_mergeable = last.role != crate::Role::Tool && last.tool_calls.is_none();
                if last_mergeable && last.role == message.role {
                    match (&mut last.content, message.content) {
                        (Some(current), Some(incoming)) => current.merge(incoming, "\n\n"),
                        (None, incoming) => last.content = incoming,
                        _ => {}
                    }
                    continue;
                }
            }
        }

        sanitized.push(message);
    }

    sanitized
}

#[cfg(test)]
mod tests;
