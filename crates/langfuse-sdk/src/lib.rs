mod client;
mod config;
mod error;
mod exporter;

pub use client::{IngestionEvent, LangfuseClient};
pub use config::LangfuseConfig;
pub use error::{LangfuseConfigError, LangfuseError};
pub use exporter::LangfuseAgentExporter;

pub struct LibrarySummary {
    pub name: &'static str,
    pub purpose: &'static str,
}

pub fn library_summary() -> LibrarySummary {
    LibrarySummary {
        name: "langfuse-sdk",
        purpose: "Send OpenCompany agent run events to Langfuse for troubleshooting and observability.",
    }
}

#[cfg(test)]
mod tests;
