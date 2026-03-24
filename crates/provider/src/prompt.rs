use crate::api::{ChatContentPart, ChatMessage, ChatMessageContent, Role};
use crate::error::PromptError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub messages: Vec<PromptMessage>,
}

impl Prompt {
    pub fn new(messages: Vec<PromptMessage>) -> Self {
        Self { messages }
    }

    pub fn to_chat_messages(&self) -> Vec<ChatMessage> {
        self.messages
            .iter()
            .map(PromptMessage::to_chat_message)
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptTemplate {
    pub name: String,
    pub messages: Vec<PromptMessage>,
}

impl PromptTemplate {
    pub fn new(name: impl Into<String>, messages: Vec<PromptMessage>) -> Self {
        Self {
            name: name.into(),
            messages,
        }
    }

    pub fn render(&self, variables: &[PromptVariable]) -> Prompt {
        let messages = self
            .messages
            .iter()
            .map(|message| message.render(variables))
            .collect();

        Prompt::new(messages)
    }

    pub fn validate(&self) -> Result<(), PromptError> {
        if self.name.trim().is_empty() {
            return Err(PromptError::new("prompt template name must not be empty"));
        }

        if self.messages.is_empty() {
            return Err(PromptError::new(
                "prompt template must contain at least one message",
            ));
        }

        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptVariable {
    pub name: String,
    pub value: String,
}

impl PromptVariable {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptMessage {
    System(SystemInstruction),
    User(UserInstruction),
    Assistant(AssistantInstruction),
}

impl PromptMessage {
    pub fn system(content: impl Into<ChatMessageContent>) -> Self {
        Self::System(SystemInstruction::new(content))
    }

    pub fn system_parts(parts: Vec<ChatContentPart>) -> Self {
        Self::System(SystemInstruction::new(parts))
    }

    pub fn user(content: impl Into<ChatMessageContent>) -> Self {
        Self::User(UserInstruction::new(content))
    }

    pub fn user_parts(parts: Vec<ChatContentPart>) -> Self {
        Self::User(UserInstruction::new(parts))
    }

    pub fn assistant(content: impl Into<ChatMessageContent>) -> Self {
        Self::Assistant(AssistantInstruction::new(content))
    }

    pub fn assistant_parts(parts: Vec<ChatContentPart>) -> Self {
        Self::Assistant(AssistantInstruction::new(parts))
    }

    pub fn render(&self, variables: &[PromptVariable]) -> Self {
        match self {
            Self::System(message) => Self::System(message.render(variables)),
            Self::User(message) => Self::User(message.render(variables)),
            Self::Assistant(message) => Self::Assistant(message.render(variables)),
        }
    }

    pub fn to_chat_message(&self) -> ChatMessage {
        match self {
            Self::System(message) => ChatMessage {
                role: Role::System,
                content: Some(message.content.clone()),
                tool_calls: None,
                tool_call_id: None,
            },
            Self::User(message) => ChatMessage {
                role: Role::User,
                content: Some(message.content.clone()),
                tool_calls: None,
                tool_call_id: None,
            },
            Self::Assistant(message) => ChatMessage {
                role: Role::Assistant,
                content: Some(message.content.clone()),
                tool_calls: None,
                tool_call_id: None,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemInstruction {
    pub content: ChatMessageContent,
}

impl SystemInstruction {
    pub fn new(content: impl Into<ChatMessageContent>) -> Self {
        Self {
            content: content.into(),
        }
    }

    fn render(&self, variables: &[PromptVariable]) -> Self {
        Self::new(render_content_template(&self.content, variables))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserInstruction {
    pub content: ChatMessageContent,
}

impl UserInstruction {
    pub fn new(content: impl Into<ChatMessageContent>) -> Self {
        Self {
            content: content.into(),
        }
    }

    fn render(&self, variables: &[PromptVariable]) -> Self {
        Self::new(render_content_template(&self.content, variables))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssistantInstruction {
    pub content: ChatMessageContent,
}

impl AssistantInstruction {
    pub fn new(content: impl Into<ChatMessageContent>) -> Self {
        Self {
            content: content.into(),
        }
    }

    fn render(&self, variables: &[PromptVariable]) -> Self {
        Self::new(render_content_template(&self.content, variables))
    }
}

fn render_content_template(
    content: &ChatMessageContent,
    variables: &[PromptVariable],
) -> ChatMessageContent {
    match content {
        ChatMessageContent::Text(text) => {
            ChatMessageContent::text(render_template(text, variables))
        }
        ChatMessageContent::Parts(parts) => ChatMessageContent::parts(
            parts
                .iter()
                .cloned()
                .map(|part| match part {
                    ChatContentPart::Text { text } => {
                        ChatContentPart::text(render_template(&text, variables))
                    }
                    other => other,
                })
                .collect(),
        ),
    }
}

fn render_template(template: &str, variables: &[PromptVariable]) -> String {
    let mut rendered = template.to_string();

    for variable in variables {
        let placeholder = format!("{{{{{}}}}}", variable.name);
        rendered = rendered.replace(&placeholder, &variable.value);
    }

    rendered
}

#[cfg(test)]
mod tests;
