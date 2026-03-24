# OpenCompany

Rust monorepo workspace.

## Layout

- `crates/`: shared libraries
- `apps/`: executable applications and services
- `docs/`: design notes and project-specific documentation

## Getting started

Create a new library crate:

```bash
cargo new crates/my-lib --lib
```

Create a new binary app:

```bash
cargo new apps/my-app --bin
```

Run workspace checks from the repository root:

```bash
cargo check --workspace
```

## Projects

- `crates/core`: reusable agent runtime primitives, including the `ToolCallingAgent`, session contracts, and agent-facing session APIs
- `crates/extensions`: concrete session storage/event-bus implementations plus local tool integrations
- `crates/langfuse-sdk`: Langfuse ingestion client and OpenCompany agent event exporter
- `crates/provider`: unify upstream AI SDKs behind an OpenAI-compatible calling abstraction
- `crates/tools`: deprecated compatibility shim re-exporting tool implementations from `crates/extensions`
- `crates/utils`: shared utility abstractions such as ID generation
- `apps/cli`: interact with configured AI providers from the command line

## Agent config (`config.json`)

If the `tools` array is **non-empty**, it acts as an **allowlist**: only those tool names are exposed to the agent. Local tool names include `read`, `write`, `edit`, `todo`, `process`, and **`exec`** (shell / foreground-background exec). Omit `tools` or use `[]` to allow every default tool.

The agent uses **native OpenAI-style function calling**: tools are sent as the Chat Completions `tools` field (with JSON Schema per tool where defined), and the orchestration loop executes `tool_calls` from the assistant message, then sends `role: tool` results back until the model returns a final text answer.

## Optional Langfuse tracing

Set `OPENCOMPANY_LANGFUSE_PUBLIC_KEY` and `OPENCOMPANY_LANGFUSE_SECRET_KEY` to enable Langfuse export in `apps/cli`.
Additional knobs: `OPENCOMPANY_LANGFUSE_BASE_URL`, `OPENCOMPANY_LANGFUSE_ENV`, `OPENCOMPANY_LANGFUSE_RELEASE`,
`OPENCOMPANY_LANGFUSE_FLUSH_BATCH_SIZE`, and `OPENCOMPANY_LANGFUSE_TIMEOUT_SECS`.

## Documentation

Project documentation lives under `docs/<project-name>/`.

Start with `docs/Overview.md` for the top-level architecture.
Use `docs/adr/` to record major architecture decisions over time.
