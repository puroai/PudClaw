# Provider

`provider` is a shared library crate that unifies different AI vendor SDKs behind an OpenAI-compatible calling abstraction for internal projects.

## Goals

- hide vendor-specific request and response differences
- offer one stable OpenAI-compatible calling model to other projects
- make upstream switching and multi-provider routing easier

## Initial scope

- define shared request and response models aligned with OpenAI semantics
- translate those models into the target upstream provider SDK or API calls
- normalize upstream responses back into consistent project-facing types

## Current implementation

- includes a first OpenAI-compatible adapter over `POST /chat/completions`
- owns the `LanguageModel`, `Tool`, and `Tools` contracts that may need vendor-aware adaptation
- allows tools to emit incremental updates during long-running calls
- owns prompt abstractions and prompt template rendering used before model calls
- owns provider streaming event types used to represent upstream SSE chunks
- includes a `ProviderLanguageModel` adapter so `opencompany-core` agents can call provider backends
- is designed so more vendor-specific adapters can be added later

## Related docs

- `architecture.md`: library boundaries and core modules
- `configuration.md`: configuration model and environment variable examples
- `prompt-template.md`: prompt abstraction and rendering design
