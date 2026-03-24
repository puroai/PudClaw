use chrono::Utc;
use opencompany_core::{MessageContent, MessageEntry, MessageRole, SessionEntry};

use super::{estimate_token_delta, history_from_entries, storage_items_from_entries};

#[test]
fn token_estimate_never_returns_zero() {
    assert_eq!(estimate_token_delta(""), 1);
    assert!(estimate_token_delta("hello world") >= 1);
}

#[test]
fn history_and_storage_extract_text_messages() {
    let entry = SessionEntry::Message(MessageEntry {
        id: String::from("m1"),
        parent_id: None,
        timestamp: Utc::now(),
        message: MessageContent {
            role: MessageRole::User,
            content: vec![opencompany_core::ContentPart::Text {
                text: String::from("hello"),
                format: None,
            }],
            timestamp: None,
            llm_metadata: None,
            tool_metadata: None,
        },
    });

    assert_eq!(history_from_entries(&[entry.clone()]).len(), 1);
    assert_eq!(storage_items_from_entries(&[entry]).len(), 1);
}
