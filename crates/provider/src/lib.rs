mod api;
mod client;
mod config;
mod error;
mod event;
mod language_model;
mod model;
mod prompt;
mod tools;

pub use api::{
    ChatAssistantToolCall, ChatAssistantToolFunctionBody, ChatChoice, ChatChunkChoice,
    ChatCompletionChunk, ChatCompletionRequest, ChatCompletionResponse, ChatCompletionTool,
    ChatContentPart, ChatDeltaMessage, ChatFileInput, ChatFunctionCallDelta, ChatImageUrl,
    ChatInputAudio, ChatMessage, ChatMessageContent, ChatToolCallDelta, ChatToolChoice,
    ChatToolChoiceFunctionName, ChatToolChoicePreset, ChatToolChoiceSpecific, ChatToolFunction,
    ChatUsage, Role,
};
pub use client::ProviderClient;
pub use config::ProviderConfig;
pub use error::{ConfigError, ModelError, PromptError, ProviderError, ToolError};
pub use event::{
    ProviderErrorEvent, ProviderEvent, ProviderEventKind, ProviderEventMetadata, ProviderRawEvent,
    ProviderResponseCompletedEvent, ProviderResponseStartedEvent, ProviderTextDeltaEvent,
    ProviderToolCallDeltaEvent, ProviderUsageEvent,
};
pub use language_model::{AssistantTurn, LanguageModel, ModelToolCall};
pub use model::ProviderLanguageModel;
pub use prompt::{
    AssistantInstruction, Prompt, PromptMessage, PromptTemplate, PromptVariable, SystemInstruction,
    UserInstruction,
};
pub use tools::{NoTools, Tool, ToolDefinition, ToolRegistry, ToolUpdate, Tools};

pub struct LibrarySummary {
    pub name: &'static str,
    pub purpose: &'static str,
}

pub fn library_summary() -> LibrarySummary {
    LibrarySummary {
        name: "provider",
        purpose: "Unify multiple AI vendor SDKs behind an OpenAI-compatible calling abstraction.",
    }
}

#[cfg(test)]
mod tests;
