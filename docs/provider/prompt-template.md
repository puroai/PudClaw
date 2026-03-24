# Prompt Template Design

## Purpose

This document describes the first prompt abstraction owned by `crates/provider`.

The goal is to keep prompt representation and rendering in the provider layer while leaving memory, agent state, and orchestration in `crates/core`.

## Boundary

### `crates/provider` owns

- prompt data structures
- prompt templates
- prompt variable substitution
- rendering prompt messages into provider request messages

### `crates/core` owns

- memory and future memory strategies
- agent orchestration and tool execution flow
- deciding which context should be injected into a prompt template

## Why provider owns prompt

Different AI providers may vary in:

- supported message roles
- prompt serialization rules
- system instruction handling
- tool calling conventions

Even when OpenAI-compatible messages are the initial target, prompt representation is still part of the provider boundary.

## First version scope

The first version intentionally stays small.

It includes:

- `Prompt`
- `PromptTemplate`
- `PromptVariable`
- `PromptMessage`
- `SystemInstruction`
- `UserInstruction`
- `AssistantInstruction`

It does not yet include:

- memory storage
- tool schemas inside prompt templates
- provider-specific prompt routing
- multimodal content blocks

## Data model

### `Prompt`

Represents a rendered prompt ready for model consumption.

```rust
pub struct Prompt {
    pub messages: Vec<PromptMessage>,
}
```

### `PromptTemplate`

Represents a reusable message template with placeholder values.

```rust
pub struct PromptTemplate {
    pub name: String,
    pub messages: Vec<PromptMessage>,
}
```

### `PromptVariable`

Represents one runtime substitution value.

```rust
pub struct PromptVariable {
    pub name: String,
    pub value: String,
}
```

### `PromptMessage`

Represents one role-scoped prompt message.

```rust
pub enum PromptMessage {
    System(SystemInstruction),
    User(UserInstruction),
    Assistant(AssistantInstruction),
}
```

## Rendering model

`PromptTemplate::render()` produces a `Prompt`.

The first rendering strategy is simple placeholder replacement:

- placeholders use `{{name}}`
- variables are injected into each message content string
- the result is a rendered `Prompt`

Example:

```text
Question: {{question}}
Scratchpad: {{scratchpad}}
```

## Mapping to provider messages

The rendered `Prompt` is converted to provider request messages as follows:

- `SystemInstruction` -> `system`
- `UserInstruction` -> `user`
- `AssistantInstruction` -> `assistant`

This is currently serialized into OpenAI-compatible `ChatMessage` values.

## Core usage

The default **agent loop** in `crates/core` builds OpenAI-style `ChatMessage` lists directly (system + history + user, then assistant/tool turns). It does **not** use `PromptTemplate` for orchestration.

`PromptTemplate` / `Prompt` remain available for MCP prompts, ad-hoc completions, and other features that render templated text into provider messages.

## Future evolution

Likely next steps:

1. introduce `DeveloperInstruction`
2. add richer prompt validation
3. support tool-related prompt sections if provider-specific rendering requires them
4. allow different templates for chat, reasoning, planning, and summarization flows

## Design decision

Memory is intentionally not part of the prompt abstraction.

Memory belongs to the agent layer. The provider layer only receives already-selected context and renders it into a prompt shape suitable for the current model backend.
