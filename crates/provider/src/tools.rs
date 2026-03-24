use crate::error::ToolError;
use crate::{ChatCompletionTool, ChatToolFunction};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    /// JSON Schema object for function arguments (`type`, `properties`, …), for OpenAI `tools[]`.
    pub parameters: Option<Value>,
}

impl ToolDefinition {
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            parameters: None,
        }
    }

    pub fn with_parameters(mut self, parameters: Value) -> Self {
        self.parameters = Some(parameters);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUpdate {
    pub message: String,
}

impl ToolUpdate {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn call(&self, input: &str) -> Result<String, ToolError>;

    /// JSON Schema for the tool call arguments object. Used for OpenAI Chat Completions `tools`.
    fn parameters_schema(&self) -> Option<Value> {
        None
    }

    fn call_with_updates(
        &self,
        input: &str,
        on_update: &mut dyn FnMut(ToolUpdate),
    ) -> Result<String, ToolError> {
        let _ = on_update;
        self.call(input)
    }

    fn definition(&self) -> ToolDefinition {
        ToolDefinition {
            name: self.name().to_string(),
            description: self.description().to_string(),
            parameters: self.parameters_schema(),
        }
    }
}

pub trait Tools: Send + Sync {
    fn definitions(&self) -> Vec<ToolDefinition>;
    fn get(&self, name: &str) -> Option<&dyn Tool>;

    fn is_empty(&self) -> bool {
        self.definitions().is_empty()
    }

    /// Build OpenAI Chat Completions `tools` payloads from [`definitions`](Tools::definitions).
    fn openai_completion_tools(&self) -> Vec<ChatCompletionTool> {
        self.definitions()
            .iter()
            .map(ChatCompletionTool::from)
            .collect()
    }
}

impl From<&ToolDefinition> for ChatCompletionTool {
    fn from(def: &ToolDefinition) -> Self {
        let parameters = def.parameters.clone().unwrap_or_else(|| {
            serde_json::json!({
                "type": "object",
                "properties": {}
            })
        });
        ChatCompletionTool::function(
            ChatToolFunction::new(&def.name)
                .with_description(&def.description)
                .with_parameters(parameters),
        )
    }
}

#[derive(Default)]
pub struct ToolRegistry {
    tools: Vec<Box<dyn Tool>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<T>(&mut self, tool: T)
    where
        T: Tool + 'static,
    {
        self.tools.push(Box::new(tool));
    }

    pub fn with_tool<T>(mut self, tool: T) -> Self
    where
        T: Tool + 'static,
    {
        self.register(tool);
        self
    }
}

impl Tools for ToolRegistry {
    fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools.iter().map(|tool| tool.definition()).collect()
    }

    fn get(&self, name: &str) -> Option<&dyn Tool> {
        self.tools
            .iter()
            .find(|tool| tool.name() == name)
            .map(|tool| tool.as_ref())
    }
}

pub struct NoTools;

impl Tools for NoTools {
    fn definitions(&self) -> Vec<ToolDefinition> {
        Vec::new()
    }

    fn get(&self, _name: &str) -> Option<&dyn Tool> {
        None
    }
}
