use provider::{ChatMessage, Role};

use super::build_history_chat_messages;

#[test]
fn context_window_trims_old_history_turns() {
    let history = vec![
        ChatMessage::user("first user message that should be dropped"),
        ChatMessage::assistant("first assistant reply that should be dropped"),
        ChatMessage::user("latest user context"),
        ChatMessage::assistant("latest assistant context"),
    ];

    let messages = build_history_chat_messages(&history, "current message", Some(1_050));

    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].role, Role::User);
    assert_eq!(messages[1].role, Role::Assistant);

    let user_message = &messages[0];
    assert_eq!(
        user_message.content_text().as_deref(),
        Some("latest user context")
    );

    let assistant_message = &messages[1];
    assert_eq!(
        assistant_message.content_text().as_deref(),
        Some("latest assistant context")
    );
}
