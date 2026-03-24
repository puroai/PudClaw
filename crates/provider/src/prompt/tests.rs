use crate::ChatContentPart;

use super::{PromptMessage, PromptTemplate, PromptVariable};

#[test]
fn prompt_template_renders_variables_into_messages() {
    let template = PromptTemplate::new(
        "test",
        vec![
            PromptMessage::system("You are {{persona}}."),
            PromptMessage::user("Question: {{question}}"),
        ],
    );

    let prompt = template.render(&[
        PromptVariable::new("persona", "helpful"),
        PromptVariable::new("question", "What is OpenCompany?"),
    ]);

    assert_eq!(prompt.messages.len(), 2);
    assert_eq!(
        prompt.messages[0]
            .to_chat_message()
            .content_text()
            .as_deref(),
        Some("You are helpful.")
    );
    assert_eq!(
        prompt.messages[1]
            .to_chat_message()
            .content_text()
            .as_deref(),
        Some("Question: What is OpenCompany?")
    );
}

#[test]
fn prompt_template_renders_text_parts_without_touching_non_text_parts() {
    let template = PromptTemplate::new(
        "multimodal",
        vec![PromptMessage::user_parts(vec![
            ChatContentPart::text("Look at {{target}}"),
            ChatContentPart::image_url("https://example.com/cat.png"),
        ])],
    );

    let prompt = template.render(&[PromptVariable::new("target", "this image")]);
    let message = prompt.messages[0].to_chat_message();

    assert_eq!(
        message.content_text().as_deref(),
        Some("Look at this image")
    );
}

#[test]
fn prompt_template_requires_name_and_messages() {
    let template = PromptTemplate::new("", Vec::new());

    assert!(template.validate().is_err());
}
