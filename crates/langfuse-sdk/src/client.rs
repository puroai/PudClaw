use std::env;
use std::time::Duration;

use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use serde_json::Value;
use tokio::runtime::{Handle, Runtime};
use tokio::task;
use uuid::Uuid;

use crate::config::LangfuseConfig;
use crate::error::LangfuseError;

const INGEST_PATH: &str = "/api/public/ingestion";

#[derive(Debug, Clone)]
pub struct LangfuseClient {
    config: LangfuseConfig,
    http: reqwest::Client,
}

impl LangfuseClient {
    pub fn new(config: LangfuseConfig) -> Result<Self, LangfuseError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()?;
        Ok(Self { config, http })
    }

    pub fn config(&self) -> &LangfuseConfig {
        &self.config
    }

    pub fn ingest(&self, events: &[IngestionEvent]) -> Result<(), LangfuseError> {
        if events.is_empty() {
            return Ok(());
        }

        let payload = IngestionRequest {
            batch: events.to_vec(),
        };

        match Handle::try_current() {
            Ok(handle) => task::block_in_place(|| handle.block_on(self.ingest_async(payload))),
            Err(_) => Runtime::new()
                .map_err(|error| LangfuseError::Runtime(error.to_string()))?
                .block_on(self.ingest_async(payload)),
        }
    }

    async fn ingest_async(&self, payload: IngestionRequest) -> Result<(), LangfuseError> {
        let url = format!("{}{}", self.config.base_url, INGEST_PATH);
        if langfuse_debug_enabled() {
            eprintln!(
                "[langfuse-sdk] request {} batch={} public_key={} payload={}",
                url,
                payload.batch.len(),
                redact_secret(&self.config.public_key),
                serde_json::to_string(&payload).unwrap_or_else(|_| "<invalid-json>".to_string())
            );
        }
        let response = self
            .http
            .post(url)
            .basic_auth(&self.config.public_key, Some(&self.config.secret_key))
            .json(&payload)
            .send()
            .await?;
        let status = response.status();
        let response_body = response
            .text()
            .await
            .unwrap_or_else(|_| "<unreadable body>".to_string());

        if status.is_success() {
            if langfuse_debug_enabled() {
                eprintln!(
                    "[langfuse-sdk] response status={} body={}",
                    status, response_body
                );
            }
            return Ok(());
        }

        if langfuse_debug_enabled() {
            eprintln!(
                "[langfuse-sdk] response status={} body={}",
                status, response_body
            );
        }
        Err(LangfuseError::Upstream {
            status,
            body: response_body,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct IngestionEvent {
    pub id: String,
    pub timestamp: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub body: Value,
}

impl IngestionEvent {
    pub fn with_id(id: impl Into<String>, event_type: impl Into<String>, body: Value) -> Self {
        Self {
            id: id.into(),
            timestamp: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            event_type: event_type.into(),
            body,
        }
    }

    pub fn new(event_type: impl Into<String>, body: Value) -> Self {
        Self::with_id(Uuid::new_v4().to_string(), event_type, body)
    }
}

#[derive(Debug, Clone, Serialize)]
struct IngestionRequest {
    batch: Vec<IngestionEvent>,
}

fn langfuse_debug_enabled() -> bool {
    matches!(
        env::var("OPENCOMPANY_LANGFUSE_DEBUG")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES")
    )
}

fn redact_secret(value: &str) -> String {
    if value.len() <= 6 {
        return "***".to_string();
    }
    let head = &value[..3];
    let tail = &value[value.len() - 3..];
    format!("{head}***{tail}")
}
