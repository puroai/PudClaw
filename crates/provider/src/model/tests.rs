use super::build_request;
use crate::{
    ChatCompletionTool, ChatContentPart, ChatToolFunction, Prompt, PromptMessage, ProviderConfig,
};

#[test]
fn build_request_keeps_system_prompt_before_user_prompt() {
    let config = ProviderConfig::new("key", "gpt-4.1-mini").unwrap();
    let client = crate::ProviderClient::new(config).unwrap();

    let prompt = Prompt::new(vec![PromptMessage::user("user prompt")]);
    let request = build_request(&client, Some("system"), &prompt, None, None);

    assert_eq!(request.messages.len(), 2);
    assert_eq!(
        request.messages[0].content_text().as_deref(),
        Some("system")
    );
    assert_eq!(
        request.messages[1].content_text().as_deref(),
        Some("user prompt")
    );
}

#[test]
fn build_request_merges_consecutive_system_messages() {
    let config = ProviderConfig::new("key", "gpt-4.1-mini").unwrap();
    let client = crate::ProviderClient::new(config).unwrap();

    let prompt = Prompt::new(vec![
        PromptMessage::system("template system"),
        PromptMessage::user("hello"),
    ]);
    let request = build_request(&client, Some("runtime system"), &prompt, None, None);

    assert_eq!(request.messages.len(), 2);
    assert_eq!(
        request.messages[0].content_text().as_deref(),
        Some("runtime system\n\ntemplate system")
    );
}

#[test]
fn build_request_merges_consecutive_user_messages_and_keeps_latest_user() {
    let config = ProviderConfig::new("key", "gpt-4.1-mini").unwrap();
    let client = crate::ProviderClient::new(config).unwrap();

    let prompt = Prompt::new(vec![
        PromptMessage::user("first user"),
        PromptMessage::user("latest user"),
    ]);
    let request = build_request(&client, None, &prompt, None, None);

    assert_eq!(request.messages.len(), 1);
    assert_eq!(
        request.messages[0].content_text().as_deref(),
        Some("first user\n\nlatest user")
    );
}

#[test]
fn build_request_preserves_multimodal_parts() {
    let config = ProviderConfig::new("key", "gpt-4.1-mini").unwrap();
    let client = crate::ProviderClient::new(config).unwrap();

    let prompt = Prompt::new(vec![PromptMessage::user_parts(vec![
        ChatContentPart::text("Describe this image."),
        ChatContentPart::image_url("https://example.com/cat.png"),
    ])]);
    let request = build_request(&client, None, &prompt, None, None);

    assert_eq!(request.messages.len(), 1);
    assert_eq!(
        request.messages[0].content_text().as_deref(),
        Some("Describe this image.")
    );
    assert!(matches!(
        request.messages[0].content,
        Some(crate::ChatMessageContent::Parts(_))
    ));
}

#[test]
fn build_request_includes_completion_tools_when_provided() {
    let config = ProviderConfig::new("key", "gpt-4.1-mini").unwrap();
    let client = crate::ProviderClient::new(config).unwrap();
    let prompt = Prompt::new(vec![PromptMessage::user("hi")]);
    let tool_slice = &[ChatCompletionTool::function(ChatToolFunction::new("echo"))];

    let request = build_request(&client, None, &prompt, Some(tool_slice), None);

    assert_eq!(request.tools.as_ref().map(|t| t.len()), Some(1));
    assert_eq!(request.tools.unwrap()[0].function.name, "echo");
}
