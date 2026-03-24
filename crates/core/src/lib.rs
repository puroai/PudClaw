mod agent;
mod config;
mod error;
mod event;
mod mcp;
mod memory;
mod prompts;
mod session;
mod skill;

pub use agent::{AgentRun, AgentToolRound, RecordedToolCall, ToolCallingAgent};
pub use config::{AgentConfig, AgentConfigError};
pub use error::{AgentError, ParseError};
pub use event::{
    AgentDeltaEvent, AgentEvent, AgentEventKind, AgentEventMetadata, AgentExtensionEvent,
    AgentLifecycleEvent, AgentLifecyclePhase, AgentModelDeltaEvent, AgentToolCallEvent,
    AgentToolCallProgressEvent, AgentToolCallResultEvent, AgentToolCallUpdateEvent,
    ProviderEventAdapter,
};
pub use mcp::{
    load_mcp_adapter_bundle, load_provider_tools, McpAdapterBundle, McpClientError, McpConfig,
    McpPromptArgument, McpPromptDescriptor, McpPromptRegistry, McpServerConfig, McpToolAdapter,
    McpToolCallResult, McpToolContent, McpToolDescriptor, McpToolUpdate,
};
pub use memory::{
    MemoryError, MemoryId, MemoryKind, MemoryMetadata, MemoryQuery, MemoryRecord, MemoryScope,
    MemoryStore, UpsertMemoryRequest,
};
pub use prompts::{
    compose_system_prompt, configured_skills_prompt, tool_system_prompt,
    react_system_prompt, SystemPromptBuilder,
};
pub use provider::{
    AssistantInstruction, AssistantTurn, ChatContentPart, ChatFileInput, ChatImageUrl,
    ChatInputAudio, ChatMessage, ChatMessageContent, LanguageModel, ModelError, ModelToolCall,
    NoTools, Prompt, PromptMessage, PromptTemplate, PromptVariable, SystemInstruction, Tool,
    ToolDefinition, ToolError, ToolRegistry, ToolUpdate, Tools, UserInstruction,
};
pub use session::*;
pub use skill::{Skill, SkillError, SkillHeader, SkillLoader};

#[allow(deprecated)]
#[deprecated(note = "use ToolCallingAgent instead")]
pub type ReActAgent = ToolCallingAgent;

pub struct LibrarySummary {
    pub name: &'static str,
    pub purpose: &'static str,
}

pub fn library_summary() -> LibrarySummary {
    LibrarySummary {
        name: "opencompany-core",
        purpose:
            "Provide reusable agent primitives (native tool calling), MCP integrations, skills, and orchestration for OpenCompany projects.",
    }
}

#[cfg(test)]
mod tests;
