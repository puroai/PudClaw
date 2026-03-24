use chrono::{DateTime, Local, Utc};
use opencompany_core::{ContentPart, MessageContent, MessageRole, SessionEntry, StopType};

use crate::event::{HistoryMessageRole, LogEntry, LogLevel, StorageItem};

pub fn format_timestamp(timestamp: DateTime<Utc>) -> String {
    timestamp
        .with_timezone(&Local)
        .format("%H:%M:%S")
        .to_string()
}

pub fn make_log(level: LogLevel, message: impl Into<String>) -> LogEntry {
    LogEntry {
        level,
        message: message.into(),
        timestamp: format_timestamp(Utc::now()),
    }
}

pub fn history_from_entries(entries: &[SessionEntry]) -> Vec<(HistoryMessageRole, String)> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            SessionEntry::Message(message) => message_content_to_history(&message.message),
            SessionEntry::Stop(_) => None,
            SessionEntry::Compaction(compaction) => Some((
                HistoryMessageRole::System,
                format!("Compaction summary: {}", compaction.summary),
            )),
        })
        .collect()
}

pub fn storage_items_from_entries(entries: &[SessionEntry]) -> Vec<StorageItem> {
    entries
        .iter()
        .map(|entry| match entry {
            SessionEntry::Message(message) => StorageItem {
                id: message.id.clone(),
                content: preview_message_content(&message.message),
                timestamp: format_timestamp(message.timestamp),
                token_count: message_token_count(&message.message),
            },
            SessionEntry::Stop(stop) => StorageItem {
                id: stop.id.clone(),
                content: format!("stop: {}", format_stop_type(stop.stop_type.clone())),
                timestamp: format_timestamp(stop.timestamp),
                token_count: stop.usage.as_ref().map(|usage| usage.total_tokens),
            },
            SessionEntry::Compaction(compaction) => StorageItem {
                id: compaction.id.clone(),
                content: truncate_preview(&compaction.summary, 48),
                timestamp: format_timestamp(compaction.timestamp),
                token_count: None,
            },
        })
        .collect()
}

pub fn preview_message_content(message: &MessageContent) -> String {
    if let Some(text) = collect_text_parts(&message.content) {
        return truncate_preview(&text, 48);
    }

    if let Some(ContentPart::ToolCall { tool_name, .. }) = message
        .content
        .iter()
        .find(|part| matches!(part, ContentPart::ToolCall { .. }))
    {
        return format!("tool call: {tool_name}");
    }

    format!("{:?}", message.role).to_ascii_lowercase()
}

pub fn estimate_token_delta(delta: &str) -> u32 {
    let chars = delta.chars().count() as u32;
    chars.max(1).div_ceil(4)
}

pub fn message_token_count(message: &MessageContent) -> Option<u32> {
    message
        .llm_metadata
        .as_ref()
        .and_then(|metadata| metadata.usage.as_ref())
        .map(|usage| usage.total_tokens)
        .or_else(|| collect_text_parts(&message.content).map(|text| estimate_token_delta(&text)))
}

fn format_stop_type(stop_type: StopType) -> &'static str {
    match stop_type {
        StopType::ToolCall => "tool_call",
        StopType::Finish => "finish",
        StopType::Error => "error",
    }
}

fn message_content_to_history(message: &MessageContent) -> Option<(HistoryMessageRole, String)> {
    if let Some(text) = collect_text_parts(&message.content) {
        let role = match message.role {
            MessageRole::User => HistoryMessageRole::User,
            MessageRole::Assistant => HistoryMessageRole::Assistant,
            MessageRole::System => HistoryMessageRole::System,
            MessageRole::ToolResult => HistoryMessageRole::System,
        };
        let content = match message.role {
            MessageRole::ToolResult => format!("Tool result: {text}"),
            _ => text,
        };
        return Some((role, content));
    }

    if let Some(ContentPart::ToolCall { tool_name, .. }) = message
        .content
        .iter()
        .find(|part| matches!(part, ContentPart::ToolCall { .. }))
    {
        return Some((
            HistoryMessageRole::System,
            format!("Tool call: {tool_name}"),
        ));
    }

    None
}

fn collect_text_parts(parts: &[ContentPart]) -> Option<String> {
    let text = parts
        .iter()
        .filter_map(|part| match part {
            ContentPart::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn truncate_preview(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.replace('\n', " ");
    }

    let preview = input.chars().take(max_chars).collect::<String>();
    format!("{}...", preview.replace('\n', " "))
}

#[cfg(test)]
mod tests;
