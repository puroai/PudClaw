# Agent Events

`core` defines agent-facing event types that sit above provider SSE events.

## Scope

- agent lifecycle events: started, finished, error
- raw model delta events for streamed model output
- user-visible delta events for streamed answer content
- tool call events
- tool call update events
- tool call result events
- extension events for future growth

## Design notes

- `provider` owns raw upstream streaming semantics
- `core` translates those lower-level events into agent-level events
- `AgentEventKind::ModelDelta` preserves the original model stream for debugging and advanced orchestration
- `AgentEventKind::Delta` is the user-visible assistant output stream; in the current tool-calling agent it mirrors assistant text emitted by the provider bridge
- the core event model uses both an `Extension` variant and `#[non_exhaustive]` enums so future event families can be added without reshaping the whole API
- `ProviderEventAdapter` is the boundary object that converts provider events into agent events while keeping room for agent-specific lifecycle events emitted by orchestration
