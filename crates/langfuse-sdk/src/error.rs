use std::error::Error;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LangfuseConfigError {
    MissingField(&'static str),
}

impl Display for LangfuseConfigError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingField(field) => write!(f, "missing required langfuse config: {field}"),
        }
    }
}

impl Error for LangfuseConfigError {}

#[derive(Debug)]
pub enum LangfuseError {
    Config(LangfuseConfigError),
    Runtime(String),
    Http(reqwest::Error),
    Upstream {
        status: reqwest::StatusCode,
        body: String,
    },
}

impl Display for LangfuseError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Config(error) => error.fmt(f),
            Self::Runtime(message) => write!(f, "langfuse runtime setup failed: {message}"),
            Self::Http(error) => write!(f, "langfuse request failed: {error}"),
            Self::Upstream { status, body } => {
                write!(f, "langfuse upstream returned {}: {body}", status.as_u16())
            }
        }
    }
}

impl Error for LangfuseError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Config(error) => Some(error),
            Self::Http(error) => Some(error),
            Self::Runtime(_) | Self::Upstream { .. } => None,
        }
    }
}

impl From<LangfuseConfigError> for LangfuseError {
    fn from(value: LangfuseConfigError) -> Self {
        Self::Config(value)
    }
}

impl From<reqwest::Error> for LangfuseError {
    fn from(value: reqwest::Error) -> Self {
        Self::Http(value)
    }
}
