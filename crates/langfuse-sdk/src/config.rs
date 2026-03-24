use std::env;

use crate::error::LangfuseConfigError;

const DEFAULT_LANGFUSE_BASE_URL: &str = "https://cloud.langfuse.com";
const DEFAULT_LANGFUSE_FLUSH_BATCH_SIZE: usize = 16;
const DEFAULT_LANGFUSE_TIMEOUT_SECS: u64 = 8;

#[derive(Debug, Clone)]
pub struct LangfuseConfig {
    pub base_url: String,
    pub public_key: String,
    pub secret_key: String,
    pub release: Option<String>,
    pub environment: Option<String>,
    pub flush_batch_size: usize,
    pub timeout_secs: u64,
}

impl LangfuseConfig {
    pub fn from_env() -> Result<Option<Self>, LangfuseConfigError> {
        let public_key = env_var("OPENCOMPANY_LANGFUSE_PUBLIC_KEY");
        let secret_key = env_var("OPENCOMPANY_LANGFUSE_SECRET_KEY");

        if public_key.is_none() && secret_key.is_none() {
            return Ok(None);
        }

        let public_key =
            public_key.ok_or(LangfuseConfigError::MissingField("OPENCOMPANY_LANGFUSE_PUBLIC_KEY"))?;
        let secret_key =
            secret_key.ok_or(LangfuseConfigError::MissingField("OPENCOMPANY_LANGFUSE_SECRET_KEY"))?;

        let base_url = env_var("OPENCOMPANY_LANGFUSE_BASE_URL")
            .unwrap_or_else(|| DEFAULT_LANGFUSE_BASE_URL.to_string());
        let release = env_var("OPENCOMPANY_LANGFUSE_RELEASE");
        let environment = env_var("OPENCOMPANY_LANGFUSE_ENV");
        let flush_batch_size = env_var("OPENCOMPANY_LANGFUSE_FLUSH_BATCH_SIZE")
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(DEFAULT_LANGFUSE_FLUSH_BATCH_SIZE);
        let timeout_secs = env_var("OPENCOMPANY_LANGFUSE_TIMEOUT_SECS")
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(DEFAULT_LANGFUSE_TIMEOUT_SECS);

        Ok(Some(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            public_key,
            secret_key,
            release,
            environment,
            flush_batch_size,
            timeout_secs,
        }))
    }
}

fn env_var(key: &str) -> Option<String> {
    env::var(key).ok().map(|value| value.trim().to_string()).filter(|value| !value.is_empty())
}
