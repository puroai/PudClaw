mod id;
mod prompt_safety;
mod uuid_generator;

pub use id::{IdGenerationError, IdGenerator};
pub use prompt_safety::{
    sanitize_prompt_messages, sanitize_prompt_messages_with_options, PromptRole,
    PromptSafetyOptions, SafePromptMessage,
};
pub use uuid_generator::UuidIdGenerator;

pub struct LibrarySummary {
    pub name: &'static str,
    pub purpose: &'static str,
}

pub fn library_summary() -> LibrarySummary {
    LibrarySummary {
        name: "utils",
        purpose: "Provide shared utility abstractions for OpenCompany projects.",
    }
}

#[cfg(test)]
mod tests;
