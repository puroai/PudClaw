use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChatMessageContent {
    Text(String),
    Parts(Vec<ChatContentPart>),
}

impl ChatMessageContent {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text(text.into())
    }

    pub fn parts(parts: Vec<ChatContentPart>) -> Self {
        Self::Parts(parts)
    }

    pub fn is_empty(&self) -> bool {
        match self {
            Self::Text(text) => text.trim().is_empty(),
            Self::Parts(parts) => parts.iter().all(ChatContentPart::is_empty),
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text.as_str()),
            Self::Parts(_) => None,
        }
    }

    pub fn to_plain_text(&self) -> Option<String> {
        match self {
            Self::Text(text) => (!text.is_empty()).then_some(text.clone()),
            Self::Parts(parts) => {
                let text = parts
                    .iter()
                    .filter_map(ChatContentPart::plain_text)
                    .collect::<Vec<_>>()
                    .join("");
                (!text.is_empty()).then_some(text)
            }
        }
    }

    pub fn merge(&mut self, other: Self, separator: &str) {
        if self.is_empty() {
            *self = other;
            return;
        }

        if other.is_empty() {
            return;
        }

        match (self, other) {
            (Self::Text(current), Self::Text(incoming)) => {
                merge_text_content(current, &incoming, separator);
            }
            (current, incoming) => {
                let mut parts = current.clone().into_parts();
                if !separator.is_empty() {
                    parts.push(ChatContentPart::text(separator));
                }
                parts.extend(incoming.into_parts());
                *current = Self::Parts(parts);
            }
        }
    }

    fn into_parts(self) -> Vec<ChatContentPart> {
        match self {
            Self::Text(text) => {
                if text.is_empty() {
                    Vec::new()
                } else {
                    vec![ChatContentPart::text(text)]
                }
            }
            Self::Parts(parts) => parts,
        }
    }
}

impl From<String> for ChatMessageContent {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for ChatMessageContent {
    fn from(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}

impl From<Vec<ChatContentPart>> for ChatMessageContent {
    fn from(value: Vec<ChatContentPart>) -> Self {
        Self::Parts(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatContentPart {
    Text { text: String },
    ImageUrl { image_url: ChatImageUrl },
    InputAudio { input_audio: ChatInputAudio },
    File { file: ChatFileInput },
    Refusal { refusal: String },
}

impl ChatContentPart {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    pub fn image_url(url: impl Into<String>) -> Self {
        Self::ImageUrl {
            image_url: ChatImageUrl::new(url),
        }
    }

    pub fn input_audio(data: impl Into<String>, format: impl Into<String>) -> Self {
        Self::InputAudio {
            input_audio: ChatInputAudio::new(data, format),
        }
    }

    pub fn file(file: ChatFileInput) -> Self {
        Self::File { file }
    }

    pub fn refusal(refusal: impl Into<String>) -> Self {
        Self::Refusal {
            refusal: refusal.into(),
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Text { text } => text.trim().is_empty(),
            Self::Refusal { refusal } => refusal.trim().is_empty(),
            Self::ImageUrl { .. } | Self::InputAudio { .. } | Self::File { .. } => false,
        }
    }

    fn plain_text(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text.as_str()),
            Self::Refusal { refusal } => Some(refusal.as_str()),
            Self::ImageUrl { .. } | Self::InputAudio { .. } | Self::File { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatImageUrl {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl ChatImageUrl {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatInputAudio {
    pub data: String,
    pub format: String,
}

impl ChatInputAudio {
    pub fn new(data: impl Into<String>, format: impl Into<String>) -> Self {
        Self {
            data: data.into(),
            format: format.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatFileInput {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
}

impl ChatFileInput {
    pub fn from_file_data(file_data: impl Into<String>) -> Self {
        Self {
            file_data: Some(file_data.into()),
            file_id: None,
            filename: None,
        }
    }

    pub fn from_file_id(file_id: impl Into<String>) -> Self {
        Self {
            file_data: None,
            file_id: Some(file_id.into()),
            filename: None,
        }
    }

    pub fn with_filename(mut self, filename: impl Into<String>) -> Self {
        self.filename = Some(filename.into());
        self
    }
}

/// Function tool invocation on an assistant message (Chat Completions `message.tool_calls[]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatAssistantToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub call_type: String,
    pub function: ChatAssistantToolFunctionBody,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatAssistantToolFunctionBody {
    pub name: String,
    #[serde(default)]
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<ChatMessageContent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ChatAssistantToolCall>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "tool_call_id"
    )]
    pub tool_call_id: Option<String>,
}

impl ChatMessage {
    pub fn system(content: impl Into<ChatMessageContent>) -> Self {
        Self {
            role: Role::System,
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn system_parts(parts: Vec<ChatContentPart>) -> Self {
        Self::system(ChatMessageContent::parts(parts))
    }

    pub fn user(content: impl Into<ChatMessageContent>) -> Self {
        Self {
            role: Role::User,
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn user_parts(parts: Vec<ChatContentPart>) -> Self {
        Self::user(ChatMessageContent::parts(parts))
    }

    pub fn assistant(content: impl Into<ChatMessageContent>) -> Self {
        Self {
            role: Role::Assistant,
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: None,
        }
    }

    pub fn assistant_parts(parts: Vec<ChatContentPart>) -> Self {
        Self::assistant(ChatMessageContent::parts(parts))
    }

    /// Assistant turn with optional visible text and/or native `tool_calls` (OpenAI function calling).
    pub fn assistant_tool_use(
        content: Option<impl Into<ChatMessageContent>>,
        tool_calls: Vec<ChatAssistantToolCall>,
    ) -> Self {
        Self {
            role: Role::Assistant,
            content: content.map(Into::into),
            tool_calls: if tool_calls.is_empty() {
                None
            } else {
                Some(tool_calls)
            },
            tool_call_id: None,
        }
    }

    /// `role: tool` message carrying the result for `tool_call_id`.
    pub fn tool_result(tool_call_id: impl Into<String>, content: impl Into<ChatMessageContent>) -> Self {
        Self {
            role: Role::Tool,
            content: Some(content.into()),
            tool_calls: None,
            tool_call_id: Some(tool_call_id.into()),
        }
    }

    pub fn is_empty(&self) -> bool {
        if self.tool_calls.as_ref().is_some_and(|c| !c.is_empty()) {
            return false;
        }
        self.content
            .as_ref()
            .map(ChatMessageContent::is_empty)
            .unwrap_or(true)
    }

    pub fn content_text(&self) -> Option<String> {
        self.content
            .as_ref()
            .and_then(ChatMessageContent::to_plain_text)
    }
}

/// OpenAI Chat Completions–compatible tool definition (`tools[]` item).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatCompletionTool {
    /// Must be `"function"` for function tools.
    #[serde(rename = "type")]
    pub tool_type: String,
    pub function: ChatToolFunction,
}

impl ChatCompletionTool {
    pub fn function(function: ChatToolFunction) -> Self {
        Self {
            tool_type: String::from("function"),
            function,
        }
    }
}

/// `function` object inside a [`ChatCompletionTool`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatToolFunction {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// JSON Schema for arguments (e.g. `{"type":"object","properties":{...}}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Value>,
}

impl ChatToolFunction {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: None,
            parameters: None,
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn with_parameters(mut self, parameters: Value) -> Self {
        self.parameters = Some(parameters);
        self
    }
}

/// OpenAI `tool_choice`: preset string or forced function call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChatToolChoice {
    Preset(ChatToolChoicePreset),
    Specific(ChatToolChoiceSpecific),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatToolChoicePreset {
    Auto,
    None,
    Required,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatToolChoiceSpecific {
    #[serde(rename = "type")]
    pub choice_type: String,
    pub function: ChatToolChoiceFunctionName,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChatToolChoiceFunctionName {
    pub name: String,
}

impl ChatToolChoiceSpecific {
    pub fn function_named(name: impl Into<String>) -> Self {
        Self {
            choice_type: String::from("function"),
            function: ChatToolChoiceFunctionName { name: name.into() },
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_options: Option<ChatStreamOptions>,
    /// OpenAI-compatible tool definitions for function calling.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ChatCompletionTool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_choice: Option<ChatToolChoice>,
}

impl ChatCompletionRequest {
    pub fn new(model: impl Into<String>, messages: Vec<ChatMessage>) -> Self {
        Self {
            model: model.into(),
            messages,
            temperature: None,
            stream: None,
            stream_options: None,
            tools: None,
            tool_choice: None,
        }
    }

    pub fn with_temperature(mut self, temperature: f32) -> Self {
        self.temperature = Some(temperature);
        self
    }

    pub fn with_stream(mut self, stream: bool) -> Self {
        self.stream = Some(stream);
        self
    }

    pub fn with_stream_options(mut self, stream_options: ChatStreamOptions) -> Self {
        self.stream_options = Some(stream_options);
        self
    }

    pub fn with_tools(mut self, tools: Vec<ChatCompletionTool>) -> Self {
        self.tools = Some(tools);
        self
    }

    pub fn with_tool_choice(mut self, tool_choice: ChatToolChoice) -> Self {
        self.tool_choice = Some(tool_choice);
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatStreamOptions {
    pub include_usage: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatCompletionResponse {
    pub id: Option<String>,
    pub model: Option<String>,
    pub choices: Vec<ChatChoice>,
    pub usage: Option<ChatUsage>,
}

impl ChatCompletionResponse {
    pub fn first_message_text(&self) -> Option<String> {
        self.choices
            .first()
            .and_then(|choice| choice.message.content_text())
    }

    pub fn first_choice(&self) -> Option<&ChatChoice> {
        self.choices.first()
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatChoice {
    pub index: usize,
    pub message: ChatMessage,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatCompletionChunk {
    pub id: Option<String>,
    pub model: Option<String>,
    pub choices: Vec<ChatChunkChoice>,
    pub usage: Option<ChatUsage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct ChatUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatChunkChoice {
    pub index: usize,
    pub delta: ChatDeltaMessage,
    pub finish_reason: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatDeltaMessage {
    pub role: Option<Role>,
    pub content: Option<String>,
    pub tool_calls: Option<Vec<ChatToolCallDelta>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatToolCallDelta {
    pub index: Option<usize>,
    pub id: Option<String>,
    pub function: Option<ChatFunctionCallDelta>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatFunctionCallDelta {
    pub name: Option<String>,
    pub arguments: Option<String>,
}

fn merge_text_content(current: &mut String, incoming: &str, separator: &str) {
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
