#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptRole {
    System,
    Developer,
    User,
    Assistant,
    Tool,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafePromptMessage {
    pub role: PromptRole,
    pub content: String,
}

impl SafePromptMessage {
    pub fn new(role: PromptRole, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
        }
    }

    pub fn system(content: impl Into<String>) -> Self {
        Self::new(PromptRole::System, content)
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self::new(PromptRole::User, content)
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self::new(PromptRole::Assistant, content)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptSafetyOptions {
    pub separator: String,
    pub drop_empty_messages: bool,
}

impl PromptSafetyOptions {
    pub fn new() -> Self {
        Self {
            separator: "\n\n".to_string(),
            drop_empty_messages: true,
        }
    }
}

impl Default for PromptSafetyOptions {
    fn default() -> Self {
        Self::new()
    }
}

pub fn sanitize_prompt_messages(messages: Vec<SafePromptMessage>) -> Vec<SafePromptMessage> {
    sanitize_prompt_messages_with_options(messages, &PromptSafetyOptions::default())
}

pub fn sanitize_prompt_messages_with_options(
    messages: Vec<SafePromptMessage>,
    options: &PromptSafetyOptions,
) -> Vec<SafePromptMessage> {
    let mut sanitized: Vec<SafePromptMessage> = Vec::new();

    for message in messages {
        if options.drop_empty_messages && message.content.trim().is_empty() {
            continue;
        }

        if let Some(last) = sanitized.last_mut() {
            if last.role == message.role {
                merge_message_content(&mut last.content, &message.content, &options.separator);
                continue;
            }
        }

        sanitized.push(message);
    }

    sanitized
}

fn merge_message_content(current: &mut String, incoming: &str, separator: &str) {
    if current.is_empty() {
        current.push_str(incoming);
        return;
    }

    if incoming.is_empty() {
        return;
    }

    current.push_str(separator);
    current.push_str(incoming);
}
