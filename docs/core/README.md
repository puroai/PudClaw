# Core

`core` is the shared agent runtime crate for OpenCompany.

## Purpose

- provide reusable agent abstractions that are independent from any specific model vendor
- host the default `ToolCallingAgent` implementation
- give other projects one place to share agent interaction semantics, orchestration logic, and session integration rules

## Current scope

- `ToolCallingAgent`: multi-turn native function-calling loop
- agent event types for lifecycle, delta, tool call, tool call update, tool call progress, and tool call result
- session DTOs, traits, and agent-facing session APIs
- `MemoryStore`: memory write and recall contract

## Integration boundaries

`core` owns agent orchestration, but vendor-adapted model and tool interfaces now live in `crates/provider`.

- `provider::LanguageModel`: model abstraction consumed by agents
- `provider::Prompt` and `provider::PromptTemplate`: prompt representations used by non-agent call sites such as MCP prompt rendering
- `provider::Tool`: abstraction for a single callable tool
- `provider::Tools`: abstraction for a tool collection or registry

`core` also owns the contracts for:

- agent memory storage and recall
- session storage, resource, event-bus, and session-manager abstractions

Concrete session persistence and event-bus implementations live in `crates/extensions`, while `core` keeps the contracts and the `AgentSession` integration surface used by the agent runtime.

## Integration direction

The crate focuses on orchestration and consumes provider-owned interfaces. This lets the provider layer adapt both models and tools to different AI vendor capabilities while `core` stays focused on agent execution.
