use std::error::Error;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone)]
pub enum ConfigError {
    MissingField(&'static str),
    InvalidValue(&'static str, String),
}

impl Display for ConfigError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingField(field) => write!(f, "missing required config field: {field}"),
            Self::InvalidValue(field, message) => {
                write!(f, "invalid config value for {field}: {message}")
            }
        }
    }
}

impl Error for ConfigError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelError {
    message: String,
}

impl ModelError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for ModelError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "model error: {}", self.message)
    }
}

impl Error for ModelError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError {
    message: String,
}

impl ToolError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for ToolError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "tool error: {}", self.message)
    }
}

impl Error for ToolError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptError {
    message: String,
}

impl PromptError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for PromptError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "prompt error: {}", self.message)
    }
}

impl Error for PromptError {}

#[derive(Debug)]
pub enum ProviderError {
    Config(ConfigError),
    Http(reqwest::Error),
    Upstream {
        status: reqwest::StatusCode,
        body: String,
    },
    EmptyResponse,
}

impl Display for ProviderError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(error) => error.fmt(f),
            Self::Http(error) => write!(f, "provider request failed: {error}"),
            Self::Upstream { status, body } => write!(
                f,
                "provider upstream returned {}: {}",
                status.as_u16(),
                body
            ),
            Self::EmptyResponse => write!(f, "provider upstream returned no assistant message"),
        }
    }
}

impl Error for ProviderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Config(error) => Some(error),
            Self::Http(error) => Some(error),
            Self::Upstream { .. } | Self::EmptyResponse => None,
        }
    }
}

impl From<ConfigError> for ProviderError {
    fn from(value: ConfigError) -> Self {
        Self::Config(value)
    }
}

impl From<reqwest::Error> for ProviderError {
    fn from(value: reqwest::Error) -> Self {
        Self::Http(value)
    }
}
