# Extensions

`crates/extensions` holds concrete extension implementations that sit on top of the contracts defined in `core`.

Current scope:

- session stores such as SQLite-backed persistence
- in-memory testing implementations
- event bus adapters used by the runtime

`MCP` client and adapter logic now lives in `crates/core`, because core is responsible for tool and prompt orchestration directly.
