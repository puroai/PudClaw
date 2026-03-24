# ADR 0002: Let provider own model and tool contracts

- Status: Accepted
- Date: 2026-03-18

## Context

`opencompany-core` originally defined both the model abstraction and the tool abstraction used by the agent runtime.

As the design evolved, it became clear that tool interfaces may need vendor-aware adaptation just like model access does. Different AI providers can differ in how they describe tools, what constraints they impose, and what tool-calling features they support.

If those contracts stay in `core`, the provider layer becomes responsible only for transport while the vendor-facing interface semantics remain elsewhere.

## Decision

We move model and tool contract definitions into `crates/provider`.

This includes:

- `LanguageModel`
- `Tool`
- `Tools`
- `ToolDefinition` (optional JSON Schema in `parameters` for OpenAI-style `tools`)
- `ToolRegistry`
- related `ModelError` and `ToolError`

`crates/core` now depends on these provider-owned contracts and focuses on agent orchestration only.

## Consequences

This makes it easier to:

- adapt both model and tool behavior per provider
- keep vendor-facing contracts in one place
- inject provider-owned tool registries into agents

This also means:

- `core` now depends on `provider`
- provider becomes the contract owner for both model and tool interfaces
- architecture documentation must reflect the new dependency direction

## Alternatives considered

### Keep tools in core and only move provider-specific conversion logic later

Rejected because it would split tool semantics from provider adaptation and make future provider-specific tool support harder to centralize.

### Move tools to provider but leave model contracts in core

Rejected because it would create an awkward split where vendor-adapted contracts live across two crates and increase coupling complexity.
