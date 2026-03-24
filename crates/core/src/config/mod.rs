use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConfig {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills_dir: Option<PathBuf>,
}

impl AgentConfig {
    pub fn from_json_str(input: &str) -> Result<Self, AgentConfigError> {
        let config: Self = serde_json::from_str(input).map_err(AgentConfigError::InvalidJson)?;
        config.normalize(None)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, AgentConfigError> {
        let path = path.as_ref();
        let content = fs::read_to_string(path)
            .map_err(|source| AgentConfigError::ReadFailed(path.to_path_buf(), source))?;
        let config: Self = serde_json::from_str(&content)
            .map_err(|source| AgentConfigError::InvalidJsonFile(path.to_path_buf(), source))?;

        config.normalize(path.parent())
    }

    fn normalize(mut self, base_dir: Option<&Path>) -> Result<Self, AgentConfigError> {
        self.model = normalize_required_string(self.model, "model")?;
        self.context_window = match self.context_window {
            Some(0) => {
                return Err(AgentConfigError::InvalidField {
                    field: "context_window",
                    message: String::from("must be greater than 0"),
                });
            }
            other => other,
        };
        self.system_prompt = normalize_optional_string(self.system_prompt);
        self.tools = normalize_name_list(self.tools, "tools")?;
        self.skills = normalize_name_list(self.skills, "skills")?;

        if let Some(skills_dir) = self.skills_dir.take() {
            let resolved = if skills_dir.is_relative() {
                base_dir.unwrap_or_else(|| Path::new(".")).join(skills_dir)
            } else {
                skills_dir
            };
            self.skills_dir = Some(resolved);
        }

        if !self.skills.is_empty() && self.skills_dir.is_none() {
            return Err(AgentConfigError::InvalidField {
                field: "skills_dir",
                message: String::from("must be set when skills are configured"),
            });
        }

        Ok(self)
    }
}

#[derive(Debug, Error)]
pub enum AgentConfigError {
    #[error("failed to read agent config {0}: {1}")]
    ReadFailed(PathBuf, #[source] std::io::Error),
    #[error("failed to parse agent config JSON: {0}")]
    InvalidJson(#[source] serde_json::Error),
    #[error("failed to parse agent config JSON from {0}: {1}")]
    InvalidJsonFile(PathBuf, #[source] serde_json::Error),
    #[error("invalid agent config field `{field}`: {message}")]
    InvalidField {
        field: &'static str,
        message: String,
    },
}

fn normalize_required_string(
    value: impl Into<String>,
    field: &'static str,
) -> Result<String, AgentConfigError> {
    let value = value.into().trim().to_string();
    if value.is_empty() {
        return Err(AgentConfigError::InvalidField {
            field,
            message: String::from("must not be empty"),
        });
    }

    Ok(value)
}

fn normalize_optional_string(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let value = value.trim().to_string();
        (!value.is_empty()).then_some(value)
    })
}

fn normalize_name_list(
    values: Vec<String>,
    field: &'static str,
) -> Result<Vec<String>, AgentConfigError> {
    let mut normalized = Vec::new();

    for value in values {
        let value = value.trim().to_string();
        if value.is_empty() {
            return Err(AgentConfigError::InvalidField {
                field,
                message: String::from("entries must not be empty"),
            });
        }
        if !normalized.contains(&value) {
            normalized.push(value);
        }
    }

    Ok(normalized)
}

#[cfg(test)]
mod tests;
