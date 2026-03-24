use crate::error::ConfigError;

const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
const DEFAULT_PROVIDER_NAME: &str = "openai-compatible";
const DEFAULT_TIMEOUT_SECS: u64 = 60;

#[derive(Debug, Clone)]
pub struct ProviderConfig {
    pub provider_name: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub timeout_secs: u64,
}

impl ProviderConfig {
    pub fn new(api_key: impl Into<String>, model: impl Into<String>) -> Result<Self, ConfigError> {
        let api_key = api_key.into();
        let model = model.into();

        if api_key.trim().is_empty() {
            return Err(ConfigError::MissingField("api_key"));
        }

        if model.trim().is_empty() {
            return Err(ConfigError::MissingField("model"));
        }

        Ok(Self {
            provider_name: DEFAULT_PROVIDER_NAME.to_string(),
            base_url: DEFAULT_BASE_URL.to_string(),
            api_key,
            model,
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        })
    }

    pub fn with_provider_name(
        mut self,
        provider_name: impl Into<String>,
    ) -> Result<Self, ConfigError> {
        let provider_name = provider_name.into();

        if provider_name.trim().is_empty() {
            return Err(ConfigError::MissingField("provider_name"));
        }

        self.provider_name = provider_name;
        Ok(self)
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Result<Self, ConfigError> {
        let base_url = base_url.into();

        if base_url.trim().is_empty() {
            return Err(ConfigError::MissingField("base_url"));
        }

        self.base_url = base_url.trim_end_matches('/').to_string();
        Ok(self)
    }

    pub fn with_timeout_secs(mut self, timeout_secs: u64) -> Result<Self, ConfigError> {
        if timeout_secs == 0 {
            return Err(ConfigError::InvalidValue(
                "timeout_secs",
                "must be greater than 0".to_string(),
            ));
        }

        self.timeout_secs = timeout_secs;
        Ok(self)
    }

    pub fn chat_completions_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }
}

#[cfg(test)]
mod tests;
