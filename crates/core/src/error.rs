use std::error::Error;
use std::fmt::{Display, Formatter};

use provider::{ModelError, PromptError, ToolError};
use utils::IdGenerationError;

use crate::session::SessionError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    message: String,
}

impl ParseError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for ParseError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "parse error: {}", self.message)
    }
}

impl Error for ParseError {}

#[derive(Debug)]
pub enum AgentError {
    Model(ModelError),
    Prompt(PromptError),
    Parse(ParseError),
    IdGeneration(IdGenerationError),
    Session(SessionError),
    Tool(ToolError),
    ToolNotFound(String),
    MaxStepsExceeded(usize),
}

impl Display for AgentError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Model(error) => error.fmt(f),
            Self::Prompt(error) => error.fmt(f),
            Self::Parse(error) => error.fmt(f),
            Self::IdGeneration(error) => error.fmt(f),
            Self::Session(error) => error.fmt(f),
            Self::Tool(error) => error.fmt(f),
            Self::ToolNotFound(name) => write!(f, "tool not found: {name}"),
            Self::MaxStepsExceeded(max_steps) => {
                write!(
                    f,
                    "agent exceeded max steps without producing a final answer: {max_steps}"
                )
            }
        }
    }
}

impl Error for AgentError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Model(error) => Some(error),
            Self::Prompt(error) => Some(error),
            Self::Parse(error) => Some(error),
            Self::IdGeneration(error) => Some(error),
            Self::Session(error) => Some(error),
            Self::Tool(error) => Some(error),
            Self::ToolNotFound(_) | Self::MaxStepsExceeded(_) => None,
        }
    }
}

impl From<ModelError> for AgentError {
    fn from(value: ModelError) -> Self {
        Self::Model(value)
    }
}

impl From<PromptError> for AgentError {
    fn from(value: PromptError) -> Self {
        Self::Prompt(value)
    }
}

impl From<ParseError> for AgentError {
    fn from(value: ParseError) -> Self {
        Self::Parse(value)
    }
}

impl From<IdGenerationError> for AgentError {
    fn from(value: IdGenerationError) -> Self {
        Self::IdGeneration(value)
    }
}

impl From<SessionError> for AgentError {
    fn from(value: SessionError) -> Self {
        Self::Session(value)
    }
}

impl From<ToolError> for AgentError {
    fn from(value: ToolError) -> Self {
        Self::Tool(value)
    }
}
