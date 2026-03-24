# ADR 0001: Adopt a layered architecture around core, provider, and apps

- Status: Accepted
- Date: 2026-03-18

## Context

The repository is growing from a single CLI-oriented codebase into a multi-project AI system.

Without clear boundaries, agent orchestration, provider integration, and application entrypoints would easily mix together and create coupling that is hard to unwind later.

We also need a structure that allows:

- multiple applications
- reusable agent logic
- reusable provider integration
- future expansion into tools, memory, and workflows

## Decision

We adopt a layered architecture with these primary roles:

- `crates/core` owns reusable agent abstractions and orchestration
- `crates/provider` owns provider integration and model access
- `apps/*` owns entrypoints and user-facing application logic
- `docs/Overview.md` owns the stable top-level architecture summary
- `docs/adr/*.md` owns decision history

The current CLI flow follows:

```text
cli -> ToolCallingAgent (core) -> ProviderLanguageModel (provider) -> upstream AI
```

## Consequences

This makes it easier to:

- reuse agent logic across multiple apps
- replace or extend provider backends without changing app structure
- keep app entrypoints thinner
- document architecture changes incrementally

This also introduces some constraints:

- `core` should avoid provider-specific knowledge
- apps should not become the place where reusable orchestration logic lives
- cross-layer changes should be documented before they spread

Follow-up work created by this decision:

- add ADRs for future memory, tool, and workflow systems
- keep `Overview` updated when the stable architecture changes

## Alternatives considered

### Put all logic in `apps/cli`

Rejected because it would tightly couple the first application to the entire architecture.

### Make `core` depend directly on provider details

Rejected because it would reduce reuse and make the agent runtime infrastructure-aware.

### Use only one evolving overview document without ADRs

Rejected because it would lose decision history and make architecture changes harder to reason about over time.
