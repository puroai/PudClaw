//! JSON Schemas for OpenAI Chat Completions `tools[].function.parameters`.
//! Shapes match the `serde_json` inputs expected by each tool implementation.

use serde_json::{json, Value};

pub(crate) fn exec() -> Value {
    json!({
        "type": "object",
        "properties": {
            "command": {
                "type": "string",
                "description": "Shell command to run (non-empty)."
            },
            "workdir": {
                "type": "string",
                "description": "Optional working directory path."
            },
            "env": {
                "type": "object",
                "additionalProperties": { "type": "string" },
                "description": "Optional environment variables."
            },
            "yieldMs": {
                "type": "integer",
                "description": "Milliseconds to wait before returning a running session (0 = background immediately)."
            },
            "background": { "type": "boolean" },
            "timeout": { "type": "integer", "description": "Timeout in seconds." },
            "pty": { "type": "boolean" },
            "elevated": { "type": "boolean" },
            "host": { "type": "string" },
            "security": { "type": "string" },
            "ask": { "type": "string" },
            "node": { "type": "string" }
        },
        "required": ["command"]
    })
}

pub(crate) fn process() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": [
                    "list",
                    "poll",
                    "log",
                    "write",
                    "send-keys",
                    "submit",
                    "paste",
                    "kill",
                    "clear",
                    "remove"
                ],
                "description": "Process session operation (kebab-case, matches JSON input)."
            },
            "sessionId": { "type": "string", "description": "Background session id from exec." },
            "data": { "type": "string", "description": "Stdin payload for write." },
            "eof": { "type": "boolean" },
            "offset": { "type": "integer", "description": "Byte offset for log." },
            "limit": { "type": "integer", "description": "Max bytes/lines for log." },
            "keys": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Key names for send-keys."
            },
            "text": { "type": "string", "description": "Text for paste." },
            "bracketed": { "type": "boolean", "description": "Bracketed paste mode." }
        },
        "required": ["action"]
    })
}

pub(crate) fn read_file() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": "Path relative to workspace root."
            }
        },
        "required": ["path"]
    })
}

pub(crate) fn write_file() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Path relative to workspace root." },
            "content": { "type": "string", "description": "File contents (UTF-8)." },
            "create_parents": { "type": "boolean", "description": "Create missing parent directories." }
        },
        "required": ["path", "content"]
    })
}

pub(crate) fn edit_file() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": { "type": "string", "description": "Path relative to workspace root." },
            "old_text": { "type": "string", "description": "Text to replace (non-empty)." },
            "new_text": { "type": "string", "description": "Replacement text." },
            "replace_all": { "type": "boolean", "description": "Replace every occurrence." }
        },
        "required": ["path", "old_text", "new_text"]
    })
}

pub(crate) fn todo() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": ["list", "add", "update", "complete", "reopen", "remove"],
                "description": "Todo operation (snake_case, matches JSON input)."
            },
            "status": {
                "type": "string",
                "enum": ["open", "completed"],
                "description": "For list: filter by status."
            },
            "title": { "type": "string" },
            "details": { "type": "string" },
            "tags": { "type": "array", "items": { "type": "string" } },
            "id": { "type": "string", "description": "Todo id for update/complete/reopen/remove." }
        },
        "required": ["action"]
    })
}
