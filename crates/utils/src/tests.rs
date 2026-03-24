use uuid::Uuid;

use super::{
    library_summary, sanitize_prompt_messages, IdGenerator, PromptRole, SafePromptMessage,
    UuidIdGenerator,
};

#[test]
fn library_summary_describes_utils_goal() {
    let summary = library_summary();

    assert_eq!(summary.name, "utils");
    assert!(summary.purpose.contains("utility"));
}

#[test]
fn uuid_generator_returns_valid_uuid_v4_strings() {
    let generator = UuidIdGenerator::new();

    let first = generator.generate_id().unwrap();
    let second = generator.generate_id().unwrap();

    assert_ne!(first, second);

    let parsed = Uuid::parse_str(&first).unwrap();
    assert_eq!(parsed.get_version_num(), 4);
}

#[test]
fn sanitize_prompt_messages_merges_consecutive_messages_with_same_role() {
    let sanitized = sanitize_prompt_messages(vec![
        SafePromptMessage::system("sys-1"),
        SafePromptMessage::system("sys-2"),
        SafePromptMessage::user("user-1"),
        SafePromptMessage::user("user-2"),
        SafePromptMessage::assistant("assistant-1"),
    ]);

    assert_eq!(sanitized.len(), 3);
    assert_eq!(sanitized[0].role, PromptRole::System);
    assert_eq!(sanitized[0].content, "sys-1\n\nsys-2");
    assert_eq!(sanitized[1].role, PromptRole::User);
    assert!(sanitized[1].content.contains("user-1"));
    assert!(sanitized[1].content.contains("user-2"));
    assert_eq!(sanitized[2].role, PromptRole::Assistant);
}

#[test]
fn sanitize_prompt_messages_keeps_latest_user_content_when_users_are_consecutive() {
    let sanitized = sanitize_prompt_messages(vec![
        SafePromptMessage::user("first question"),
        SafePromptMessage::user("latest question"),
    ]);

    assert_eq!(sanitized.len(), 1);
    assert_eq!(sanitized[0].role, PromptRole::User);
    assert!(sanitized[0].content.ends_with("latest question"));
}
