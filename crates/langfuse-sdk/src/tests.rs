use serde_json::json;
use uuid::Uuid;

use crate::{IngestionEvent, LangfuseClient, LangfuseConfig};

#[test]
fn env_config_is_disabled_when_keys_are_missing() {
    // Safety: unit tests here intentionally mutate process env variables.
    unsafe {
        std::env::remove_var("OPENCOMPANY_LANGFUSE_PUBLIC_KEY");
        std::env::remove_var("OPENCOMPANY_LANGFUSE_SECRET_KEY");
    }

    let config = LangfuseConfig::from_env().unwrap();
    assert!(config.is_none());
}

#[test]
#[ignore = "manual connectivity test; requires real Langfuse credentials in env"]
fn report_basic_payload_to_langfuse() -> Result<(), Box<dyn std::error::Error>> {
    let config = LangfuseConfig::from_env()?
        .ok_or("Langfuse config is missing, set OPENCOMPANY_LANGFUSE_PUBLIC_KEY/SECRET_KEY")?;
    let client = LangfuseClient::new(config)?;

    let trace_id = format!("opencompany-test-{}", Uuid::new_v4());
    let observation_id = Uuid::new_v4().to_string();

    let events = vec![
        IngestionEvent::new(
            "trace-create",
            json!({
                "id": trace_id,
                "name": "opencompany.langfuse.connectivity.test",
                "sessionId": "opencompany-connectivity-test",
                "input": {
                    "message": "manual connectivity ping"
                }
            }),
        ),
        IngestionEvent::with_id(
            observation_id.clone(),
            "event-create",
            json!({
                "id": observation_id,
                "traceId": trace_id,
                "name": "opencompany.langfuse.connectivity.event",
                "input": "hello langfuse",
                "output": "connectivity ok",
                "level": "DEFAULT",
                "metadata": {
                    "source": "langfuse-sdk-test"
                }
            }),
        ),
        IngestionEvent::new(
            "event-create",
            json!({
                "id": Uuid::new_v4().to_string(),
                "traceId": trace_id,
                "name": "opencompany.langfuse.connectivity.completed",
                "output": "connectivity test completed",
                "level": "DEFAULT",
                "metadata": {
                    "status": "completed"
                }
            }),
        ),
    ];

    client.ingest(&events)?;
    Ok(())
}
