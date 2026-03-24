# Provider Configuration

The `provider` crate expects callers to construct and pass a `ProviderConfig`.

## Required fields

- `api_key`
- `model`

## Optional fields

- `provider_name`: defaults to `openai-compatible`
- `base_url`: defaults to `https://api.openai.com/v1`
- `timeout_secs`: defaults to `60`

## Example

```rust
let config = provider::ProviderConfig::new(api_key, "gpt-4.1-mini")?
    .with_base_url("https://api.openai.com/v1")?
    .with_provider_name("openai-compatible")?
    .with_timeout_secs(60)?;

let client = provider::ProviderClient::new(config)?;
```

## CLI environment variables

The `apps/cli` app reads these variables and then constructs `ProviderConfig`:

- `OPENCOMPANY_AI_API_KEY`
- `OPENCOMPANY_AI_MODEL`
- `OPENCOMPANY_AI_BASE_URL`
- `OPENCOMPANY_AI_PROVIDER`
- `OPENCOMPANY_AI_TIMEOUT_SECS`
- `OPENCOMPANY_AI_SYSTEM_PROMPT`
