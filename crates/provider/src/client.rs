use std::time::Duration;

use crate::api::{
    ChatCompletionChunk, ChatCompletionRequest, ChatCompletionResponse, ChatStreamOptions,
};
use crate::config::ProviderConfig;
use crate::error::ProviderError;
use crate::ProviderEvent;

#[derive(Debug, Clone)]
pub struct ProviderClient {
    config: ProviderConfig,
    http: reqwest::Client,
}

impl ProviderClient {
    pub fn new(config: ProviderConfig) -> Result<Self, ProviderError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()?;

        Ok(Self { config, http })
    }

    pub fn config(&self) -> &ProviderConfig {
        &self.config
    }

    pub async fn chat(
        &self,
        request: ChatCompletionRequest,
    ) -> Result<ChatCompletionResponse, ProviderError> {
        let response = self
            .http
            .post(self.config.chat_completions_url())
            .bearer_auth(&self.config.api_key)
            .json(&request)
            .send()
            .await?;

        if response.status().is_success() {
            Ok(response.json::<ChatCompletionResponse>().await?)
        } else {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());

            Err(ProviderError::Upstream { status, body })
        }
    }

    pub async fn chat_stream(
        &self,
        request: ChatCompletionRequest,
        on_event: &mut dyn FnMut(ProviderEvent),
    ) -> Result<String, ProviderError> {
        let mut response = self
            .http
            .post(self.config.chat_completions_url())
            .bearer_auth(&self.config.api_key)
            .json(
                &request
                    .with_stream(true)
                    .with_stream_options(ChatStreamOptions {
                        include_usage: true,
                    }),
            )
            .send()
            .await?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response
                .text()
                .await
                .unwrap_or_else(|_| "<unreadable body>".to_string());

            return Err(ProviderError::Upstream { status, body });
        }

        let mut state = StreamState::default();
        let mut buffer = String::new();

        while let Some(chunk) = response.chunk().await? {
            let chunk_text = String::from_utf8_lossy(&chunk);
            let normalized = chunk_text.replace("\r\n", "\n").replace('\r', "\n");
            buffer.push_str(&normalized);

            while let Some(frame) = take_next_sse_frame(&mut buffer) {
                let is_done = process_sse_frame(&frame, &mut state, on_event);
                if is_done {
                    break;
                }
            }
        }

        if !buffer.trim().is_empty() {
            process_sse_frame(&buffer, &mut state, on_event);
        }

        if !state.started {
            on_event(ProviderEvent::response_started(
                None::<String>,
                None::<String>,
            ));
        }

        if !state.completed {
            on_event(ProviderEvent::response_completed(
                state.finish_reason.clone(),
            ));
        }

        if state.response_text.is_empty() {
            Err(ProviderError::EmptyResponse)
        } else {
            Ok(state.response_text)
        }
    }
}

#[derive(Debug, Default)]
struct StreamState {
    started: bool,
    completed: bool,
    response_text: String,
    finish_reason: Option<String>,
}

fn take_next_sse_frame(buffer: &mut String) -> Option<String> {
    let delimiter = buffer.find("\n\n")?;
    let frame = buffer[..delimiter].to_string();
    let remainder = buffer[(delimiter + 2)..].to_string();
    *buffer = remainder;
    Some(frame)
}

fn process_sse_frame(
    frame: &str,
    state: &mut StreamState,
    on_event: &mut dyn FnMut(ProviderEvent),
) -> bool {
    let mut event_name = None;
    let mut data_lines = Vec::new();

    for line in frame.lines() {
        if let Some(value) = line.strip_prefix("event:") {
            event_name = Some(value.trim_start().to_string());
            continue;
        }

        if let Some(value) = line.strip_prefix("data:") {
            data_lines.push(value.trim_start().to_string());
            continue;
        }

        if line.starts_with(':') || line.trim().is_empty() {
            continue;
        }
    }

    let data = data_lines.join("\n");
    if data.is_empty() {
        return false;
    }

    if data == "[DONE]" {
        if !state.started {
            on_event(ProviderEvent::response_started(
                None::<String>,
                None::<String>,
            ));
            state.started = true;
        }

        if !state.completed {
            on_event(ProviderEvent::response_completed(
                state.finish_reason.clone(),
            ));
            state.completed = true;
        }

        return true;
    }

    match serde_json::from_str::<ChatCompletionChunk>(&data) {
        Ok(chunk) => {
            emit_chunk_events(chunk, state, on_event);
            false
        }
        Err(_) => {
            on_event(ProviderEvent::raw(event_name, data));
            false
        }
    }
}

fn emit_chunk_events(
    chunk: ChatCompletionChunk,
    state: &mut StreamState,
    on_event: &mut dyn FnMut(ProviderEvent),
) {
    if !state.started {
        on_event(ProviderEvent::response_started(
            chunk.id.clone(),
            chunk.model.clone(),
        ));
        state.started = true;
    }

    if let Some(usage) = chunk.usage {
        on_event(ProviderEvent::usage(
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.total_tokens,
        ));
    }

    for choice in chunk.choices {
        if let Some(content) = choice.delta.content {
            if !content.is_empty() {
                state.response_text.push_str(&content);
                on_event(ProviderEvent::text_delta(content));
            }
        }

        if let Some(tool_calls) = choice.delta.tool_calls {
            for tool_call in tool_calls {
                let call_index = tool_call.index.unwrap_or(choice.index);
                let name_delta = tool_call
                    .function
                    .as_ref()
                    .and_then(|value| value.name.clone());
                let arguments_delta = tool_call
                    .function
                    .as_ref()
                    .and_then(|value| value.arguments.clone());

                on_event(ProviderEvent::tool_call_delta(
                    call_index,
                    tool_call.id.clone(),
                    name_delta,
                    arguments_delta,
                ));
            }
        }

        if let Some(finish_reason) = choice.finish_reason {
            state.finish_reason = Some(finish_reason.clone());
            on_event(ProviderEvent::response_completed(Some(finish_reason)));
            state.completed = true;
        }
    }
}

#[cfg(test)]
mod tests;
