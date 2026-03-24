use super::{
    library_summary, ChatCompletionRequest, ChatCompletionTool, ChatContentPart, ChatMessage,
    ChatMessageContent, ChatToolChoice, ChatToolChoicePreset, ChatToolFunction, ProviderEvent,
    ProviderEventKind, ToolDefinition,
};

#[test]
fn library_summary_describes_provider_goal() {
    let summary = library_summary();

    assert_eq!(summary.name, "provider");
    assert!(summary.purpose.contains("OpenAI-compatible"));
    assert!(summary.purpose.contains("SDKs"));
}

#[test]
fn request_builder_preserves_messages() {
    let request =
        ChatCompletionRequest::new("gpt-4.1-mini", vec![ChatMessage::user("hello from test")])
            .with_temperature(0.2);

    assert_eq!(request.messages.len(), 1);
    assert_eq!(request.model, "gpt-4.1-mini");
    assert_eq!(request.temperature, Some(0.2));
}

#[test]
fn chat_completion_request_serializes_tools_and_tool_choice_openai_shape() {
    let tools = vec![ChatCompletionTool::function(
        ChatToolFunction::new("get_weather")
            .with_description("Get weather for a city")
            .with_parameters(serde_json::json!({
                "type": "object",
                "properties": { "city": { "type": "string" } },
                "required": ["city"]
            })),
    )];
    let request = ChatCompletionRequest::new("gpt-4.1-mini", vec![ChatMessage::user("hi")])
        .with_tools(tools)
        .with_tool_choice(ChatToolChoice::Preset(ChatToolChoicePreset::Auto));

    let v = serde_json::to_value(&request).unwrap();
    assert_eq!(v["tools"][0]["type"], "function");
    assert_eq!(v["tools"][0]["function"]["name"], "get_weather");
    assert_eq!(v["tool_choice"], "auto");
}

#[test]
fn tool_definition_maps_to_openai_completion_tool() {
    let def = ToolDefinition::new("echo", "Echo input");
    let tool = ChatCompletionTool::from(&def);
    assert_eq!(tool.tool_type, "function");
    assert_eq!(tool.function.name, "echo");
    assert!(tool.function.parameters.is_some());
}

#[test]
fn tool_definition_with_parameters_maps_into_completion_tool() {
    let schema = serde_json::json!({
        "type": "object",
        "properties": { "q": { "type": "string" } },
        "required": ["q"]
    });
    let def = ToolDefinition::new("search", "Search").with_parameters(schema.clone());
    let tool = ChatCompletionTool::from(&def);
    assert_eq!(tool.function.parameters, Some(schema));
}

#[test]
fn chat_message_serializes_multimodal_content_parts() {
    let message = ChatMessage::user_parts(vec![
        ChatContentPart::text("Look at this image."),
        ChatContentPart::image_url("https://example.com/cat.png"),
    ]);

    let value = serde_json::to_value(&message).unwrap();

    assert_eq!(value["role"], "user");
    assert!(value["content"].is_array());
    assert_eq!(value["content"][0]["type"], "text");
    assert_eq!(value["content"][1]["type"], "image_url");
}

#[test]
fn content_text_collects_text_from_content_parts() {
    let content = ChatMessageContent::parts(vec![
        ChatContentPart::text("Alpha"),
        ChatContentPart::image_url("https://example.com/cat.png"),
        ChatContentPart::text("Beta"),
    ]);

    assert_eq!(content.to_plain_text().as_deref(), Some("AlphaBeta"));
}

#[test]
fn provider_event_constructors_capture_expected_payloads() {
    let event = ProviderEvent::tool_call_delta(1, Some("call-1"), Some("search"), Some("{"));

    match event.kind {
        ProviderEventKind::ToolCallDelta(payload) => {
            assert_eq!(payload.call_index, 1);
            assert_eq!(payload.call_id.as_deref(), Some("call-1"));
            assert_eq!(payload.name_delta.as_deref(), Some("search"));
            assert_eq!(payload.arguments_delta.as_deref(), Some("{"));
        }
        other => panic!("unexpected event kind: {other:?}"),
    }
}
