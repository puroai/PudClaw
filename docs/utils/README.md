# Utils

The `utils` crate holds small shared utilities that can be reused across OpenCompany projects without pulling in domain-specific logic.

## Current scope

- ID generation abstraction via `IdGenerator`
- local default implementation via `UuidIdGenerator`
- prompt safety helpers that normalize consecutive prompt roles before model requests

## Design notes

- keep interfaces generic so future implementations can come from other local strategies or remote services
- avoid putting agent, provider, or app-specific behavior into this crate
- prefer small, composable utilities over broad helper collections
