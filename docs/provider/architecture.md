# Provider Architecture

## Overview

The `provider` crate is a shared abstraction layer used by internal projects when they need to call upstream AI vendors.

```text
internal project code -> provider crate -> upstream AI SDKs / APIs
```

## Core responsibilities

1. expose OpenAI-compatible request and response models
2. resolve the target upstream provider and model mapping
3. transform the request into the upstream vendor SDK format
4. call the upstream SDK or API
5. normalize the response into consistent project-facing types

## Suggested module split

- `api`: OpenAI-compatible schemas and high-level request types
- `routing`: provider selection and model mapping
- `adapters`: vendor-specific request, response, and SDK conversion
- `config`: runtime configuration and upstream credentials
- `language_model`: provider-owned model contract consumed by agent runtimes
- `event`: provider-owned SSE event model for streamed upstream responses
- `prompt`: provider-owned prompt abstractions and template rendering
- `tools`: provider-owned tool contracts and registries for vendor-aware adaptation
- `model`: bridge from provider calls into the provider-owned `LanguageModel` trait

## Near-term milestones

1. scaffold the library module layout and configuration loading
2. define OpenAI-compatible request and response models
3. implement the first upstream adapter

## Current adapter status

The first implementation targets OpenAI-compatible upstreams by sending `chat/completions` requests. It also exposes a `ProviderLanguageModel` adapter so tool-calling agents can call those backends through `opencompany-core`. Tool contracts also live here so provider integrations can later adapt tool-calling capabilities per AI vendor. Additional vendor-specific adapters can plug into the same crate later.
