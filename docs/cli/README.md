# CLI

`cli` is a terminal client for chatting with AI models through the shared `provider` crate and the `core` tool-calling agent runtime.

## Configuration

The CLI reads configuration in this order:

1. command-line flags
2. environment variables
3. values loaded from a `.env` file in the current directory or a parent directory

- `OPENCOMPANY_AI_API_KEY`: required unless `--api-key` is passed
- `OPENCOMPANY_AI_MODEL`: defaults to `gpt-4.1-mini`
- `OPENCOMPANY_AI_BASE_URL`: defaults to `https://api.openai.com/v1`
- `OPENCOMPANY_AI_PROVIDER`: defaults to `openai-compatible`
- `OPENCOMPANY_AI_TIMEOUT_SECS`: defaults to `60`
- `OPENCOMPANY_AI_SYSTEM_PROMPT`: optional
- `OPENCOMPANY_CLI_SHOW_EVENTS`: optional, prints agent events when set to `true`, `1`, `yes`, or `on`

Example `.env`:

```bash
OPENCOMPANY_AI_API_KEY=your-api-key
OPENCOMPANY_AI_MODEL=gpt-4.1-mini
OPENCOMPANY_AI_BASE_URL=https://api.openai.com/v1
```

## Usage

One-shot prompt:

```bash
cargo run -p cli -- --message "Say hello in one sentence."
```

One-shot prompt with event output:

```bash
cargo run -p cli -- --show-events --message "Say hello in one sentence."
```

Use a custom tool root so file and terminal tools can access a larger directory tree:

```bash
cargo run -p cli -- \
  --tool-root /Volumes/Data/work/src/github.com/xinjiyuan97 \
  --message "列出可用工具并在 apps/cli 目录运行测试"
```

Use SQLite persistence and let the CLI create a new session automatically:

```bash
cargo run -p cli -- \
  --session-db ./data/opencompany-cli.db \
  --message "你好"
```

Create a persisted SQLite session with an explicit session id:

```bash
cargo run -p cli -- \
  --session-db ./data/opencompany-cli.db \
  --session-id demo-1 \
  --new-session \
  --message "你好"
```

Reuse an existing persisted session:

```bash
cargo run -p cli -- \
  --session-db ./data/opencompany-cli.db \
  --session-id demo-1
```

Interactive mode:

```bash
cargo run -p cli --
```

Inside interactive mode:

- `/help`: show commands
- `/reset`: clear conversation history, including the active persisted session if configured
- `/exit`: quit the session

## Agent behavior

The CLI now routes each request through `opencompany-core`'s `ToolCallingAgent`.

- each prompt is sent through a native tool-calling instruction set
- the CLI registers local tools from `crates/extensions`
- available tools are `read`, `write`, `edit`, `todo`, `exec`, and `process`
- the tool root defaults to the current working directory and can be overridden with `--tool-root <path>`
- `read`, `write`, and `edit` stay confined to the configured tool root and still expect relative file paths
- `todo` manages workspace todos in `.opencompany/todos.json` under the tool root
- `exec` runs a command directly without workspace or permission validation
- `process` manages background `exec` sessions
- when a session is injected, the core agent rebuilds prior `ChatMessage` history from the session store, including tool calls and tool results
- the model bridge lives in `crates/provider`, so the CLI no longer implements provider-calling logic itself
- when `--show-events` is enabled, the CLI prints agent lifecycle, delta, tool-call, and tool-result events to `stderr`
- each printed event includes a shared `run_id` for the agent execution and a unique `message_id` for that individual event
- long-running terminal waits also emit per-second tool progress events to `stderr` when `--show-events` is enabled
- delta events currently reflect the agent's raw streamed model output, so this mode is best treated as a debugging and integration view

Tool input contracts:

- `read`: `{"path":"relative/path.txt"}`
- `write`: `{"path":"relative/path.txt","content":"...","create_parents":true}`
- `edit`: `{"path":"relative/path.txt","old_text":"before","new_text":"after","replace_all":false}`
- `todo`: `{"action":"list|add|update|complete|reopen|remove",...}`
- `todo` examples:
  - `{"action":"add","title":"Ship CLI session support","details":"move persistence into core","tags":["cli","core"]}`
  - `{"action":"complete","id":"<todo-id>"}`
  - `{"action":"list","status":"open|completed"}`
- `exec`: `{"command":"cargo","args":["test"],"cwd":"optional/path","env":{"RUST_LOG":"debug"}}`
- `terminal`: `{"action":"run|start|list|status|wait|terminate",...}`
- `terminal` command execution uses `{"command":"cargo","args":["test"],"env":{"RUST_LOG":"debug"}}`
- `terminal` management calls use `call_id` and return task state with runtime, status, pid, exit code, and output tail

## Session Persistence

The CLI can persist conversation state into SQLite when `--session-db` is provided.

- `--session-db <path>`: open or create the SQLite database
- `--session-id <id>`: attach to an existing session id
- `--new-session`: force creation of a new session
- `--session-title <text>`: optional title used when creating a new session

Current SQLite schema:

- `sessions`
  - `id TEXT PRIMARY KEY`
  - `title TEXT`
  - `status TEXT NOT NULL`
  - `metadata TEXT NOT NULL`
- `session_messages`
  - `session_id TEXT NOT NULL`
  - `message_index INTEGER NOT NULL`
  - `role TEXT NOT NULL`
  - `content TEXT NOT NULL`
  - `run_id TEXT`
  - `status TEXT NOT NULL`
  - `call_id TEXT`
  - `name TEXT`
  - `metadata TEXT NOT NULL`
  - primary key: `(session_id, message_index)`

Behavior:

- `--session-db <path>` by itself creates a new active session automatically and prints the generated session id
- `--new-session --session-id <id>` creates a new empty session with that exact id
- `--session-id <id>` without `--new-session` requires that the session already exist
- when `--session-db` is enabled, the CLI constructs and injects a core `AgentSession`; the core agent then loads history and appends user, assistant, tool-call, and tool-result messages into SQLite
- messages created during the same agent execution share one `run_id`
- if an agent run fails, every message written under that `run_id` is marked as `failed`; successful runs are marked as `completed`
