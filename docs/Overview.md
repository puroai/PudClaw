# Overview

This document is the top-level architecture overview for OpenCompany.

Its purpose is to keep the system structure clear as more projects, agents, tools, and provider integrations are added.

It should describe the current stable architecture, while detailed architectural decisions should be recorded under `docs/adr/`.

## System goal

OpenCompany is a Rust monorepo for building AI-powered applications on top of a shared agent runtime and a unified provider layer.

## Current architecture

```text
apps/cli
  -> crates/core
  -> crates/extensions
  -> crates/provider
  -> crates/tools (compat)
  -> crates/utils
  -> upstream AI providers
```

More specifically:

```text
CLI
  -> ToolCallingAgent (core)
  -> workspace tools (extensions)
  -> ProviderLanguageModel (provider)
  -> OpenAI-compatible upstream API
```

## Module responsibilities

### `crates/core`

Owns reusable agent abstractions and orchestration.

- implements the native tool-calling agent loop
- rebuilds prior session history into provider-native `ChatMessage` sequences, including tool calls and tool results

`core` depends on provider-owned model and tool contracts, but should still avoid direct vendor-specific transport logic.

### `crates/provider`

Owns model access and provider normalization.

- defines provider configuration
- defines provider-owned model and tool contracts
- defines provider-owned prompt abstractions
- defines OpenAI-compatible request and response models
- sends requests to upstream AI backends
- exposes `ProviderLanguageModel` so `core` agents can call providers through a stable trait

`provider` is the boundary between OpenCompany code and external AI services.

### `crates/extensions`

Owns adapters for integration ecosystems that need to bridge into OpenCompany contracts.

- provides local tool implementations such as `read`, `write`, `edit`, `todo`, `exec`, and `process`
- constrains file access to the active workspace root where appropriate
- provides concrete session infrastructure such as in-memory/file/SQLite stores and an event bus
- keeps concrete infrastructure and integration code out of `core` and `provider`

`extensions` should hold concrete infrastructure and integration code, not core orchestration logic.

### `crates/tools`

Deprecated compatibility shim that re-exports tool implementations from `crates/extensions`.

- exists to preserve old imports while the codebase migrates
- should not receive new feature work

### `crates/utils`

Owns lightweight shared utilities that do not belong to a specific domain crate.

- defines common utility abstractions
- provides pluggable ID generation contracts
- offers a default local `uuid`-based implementation

`utils` should stay small and generic, and should not absorb domain behavior from `core` or `provider`.

### `apps/cli`

Owns command-line interaction.

- loads local configuration and `.env`
- accepts user input
- invokes `ToolCallingAgent`
- displays answers in the terminal

`cli` should stay thin. Business logic belongs in crates, not in the app layer.

### `docs/`

Owns architecture notes, design decisions, and project-specific documentation.

- `docs/Overview.md`: top-level system architecture
- `docs/adr/`: architecture decision records
- `docs/core/`: agent runtime design
- `docs/extensions/`: integration bridge design
- `docs/provider/`: provider abstraction design
- `docs/cli/`: CLI usage and behavior

## Dependency direction

The preferred dependency direction is:

```text
apps/* -> crates/core
apps/* -> crates/extensions
apps/* -> crates/provider
apps/* -> crates/tools (temporary compatibility only)
apps/* -> crates/utils
crates/core -> crates/provider
crates/core -> crates/utils (optional)
crates/extensions -> crates/core
crates/extensions -> crates/utils
crates/extensions -> crates/provider
crates/tools -> crates/extensions
crates/provider -> crates/utils (optional)
crates/provider -> no app dependency
```

Rules:

- app projects may depend on library crates
- library crates must not depend on app projects
- `core` should remain focused on orchestration even when it consumes provider-owned contracts
- `provider` owns vendor-adapted model and tool interface definitions

## Design principles

1. Keep orchestration separate from transport.
2. Keep provider integration separate from agent logic.
3. Keep application entrypoints thin.
4. Put reusable logic in `crates/` first.
5. Put project-specific design decisions into `docs/<project>/`.

## Current request flow

For a CLI message today:

1. the user enters a prompt in `apps/cli`
2. `cli` builds runtime configuration
3. `cli` calls `ToolCallingAgent` from `crates/core`
4. `ToolCallingAgent` calls `ProviderLanguageModel` from `crates/provider`
5. `ToolCallingAgent` can call workspace tools from `crates/extensions` when the model chooses a tool action
6. `provider` sends an OpenAI-compatible request to the configured upstream model
7. tool observations and model responses are returned back up to the CLI

## Planned evolution

This structure is intended to support:

- more apps besides `cli`
- more agent types besides the first tool-calling agent
- more tool families beyond the initial local text file tools
- more provider adapters beyond the initial OpenAI-compatible path
- shared memory, planning, and workflow modules in future crates

## Architecture guardrails

When adding new code, use these checks:

- if it is reusable agent logic, it belongs in `crates/core`
- if it is a session/resource/event contract, it belongs in `crates/core`
- if it is a concrete adapter or infrastructure implementation, it belongs in `crates/extensions`
- if it is upstream model access or provider normalization, it belongs in `crates/provider`
- if it is a reusable concrete tool implementation, it belongs in `crates/extensions`
- if it is user-interface or entrypoint logic, it belongs in `apps/*`
- if it explains structure or decisions, it belongs in `docs/`

If a new feature seems to span multiple layers, document the boundary here before expanding the implementation.

If the change also represents a lasting architectural decision, add an ADR under `docs/adr/`.
