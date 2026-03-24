use std::error::Error;
use std::fmt::{Display, Formatter};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdGenerationError {
    message: String,
}

impl IdGenerationError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for IdGenerationError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "id generation error: {}", self.message)
    }
}

impl Error for IdGenerationError {}

pub trait IdGenerator {
    fn generate_id(&self) -> Result<String, IdGenerationError>;
}
