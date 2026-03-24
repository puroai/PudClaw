# Core Architecture

## Overview

The `core` crate owns reusable agent orchestration primitives.

```text
app or service -> opencompany-core -> model adapter -> provider or other backend
```

## Main components

- `session`: session lifecycle contracts and `AgentSession` integration APIs; concrete stores live in `crates/extensions`
- `memory`: memory storage and recall contracts
- `agent`: native tool-calling loop: chat messages + OpenAI `tools` / `tool_calls` / `role: tool` turns
- `error`: shared error types for model calls, tool execution, and sessions

## External contracts consumed by core

- `provider::LanguageModel`: model abstraction; the agent uses `LanguageModel::chat_with_tools` for multi-turn native tool calling
- `provider::ChatMessage` / `provider::Role`: OpenAI-shaped chat payloads (including `tool` role)
- `provider::Prompt` and `provider::PromptTemplate`: still used by other call sites (e.g. MCP prompts), not by the default agent loop
- `provider::Tool`: single-tool abstraction
- `provider::Tools`: tool collection or registry abstraction

## Tool-calling loop

1. Build initial `messages`: optional composed system prompt, prior dialogue rebuilt as full `ChatMessage` history (including tool turns), then the current user message
2. Build the OpenAI-compatible `tools` snapshot from the active `provider::Tools` registry
3. Call `LanguageModel::chat_with_tools(messages, openai_tools)` (non-streaming completion in `ProviderLanguageModel`)
4. If the assistant turn has `tool_calls`, run each tool, append the assistant message (with `tool_calls`) and one `tool` message per result to `messages`, then go to step 2
5. If there are no `tool_calls`, treat assistant `content` as the final answer (until max steps)

## Near-term follow-ups

1. add concrete session and memory implementations
2. add real tool registrations and provider-specific tool adaptation
3. optional: streaming `chat_with_tools` with aggregated `tool_calls`
