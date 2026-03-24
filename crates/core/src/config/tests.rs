use std::fs;

use super::{AgentConfig, AgentConfigError};

#[test]
fn config_from_json_normalizes_and_deduplicates_fields() {
    let config = AgentConfig::from_json_str(
        r#"{
            "model": " gpt-4.1-mini ",
            "context_window": 32000,
            "system_prompt": "  Be helpful.  ",
            "tools": ["read", "write", "read"],
            "skills": []
        }"#,
    )
    .unwrap();

    assert_eq!(config.model, "gpt-4.1-mini");
    assert_eq!(config.context_window, Some(32_000));
    assert_eq!(config.system_prompt.as_deref(), Some("Be helpful."));
    assert_eq!(config.tools, vec!["read", "write"]);
}

#[test]
fn config_load_resolves_relative_skills_dir_from_file() {
    let root = temp_dir("agent-config-relative-skills");
    let config_path = root.join("agent.json");
    fs::create_dir_all(root.join("skills")).unwrap();
    fs::write(
        &config_path,
        r#"{
            "model": "gpt-4.1-mini",
            "skills_dir": "./skills",
            "skills": ["code-review"]
        }"#,
    )
    .unwrap();

    let config = AgentConfig::load(&config_path).unwrap();

    assert_eq!(config.skills_dir, Some(root.join("skills")));
}

#[test]
fn config_requires_skills_dir_when_skills_are_declared() {
    let error = AgentConfig::from_json_str(
        r#"{
            "model": "gpt-4.1-mini",
            "skills": ["code-review"]
        }"#,
    )
    .unwrap_err();

    match error {
        AgentConfigError::InvalidField { field, .. } => assert_eq!(field, "skills_dir"),
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn config_rejects_zero_context_window() {
    let error = AgentConfig::from_json_str(
        r#"{
            "model": "gpt-4.1-mini",
            "context_window": 0
        }"#,
    )
    .unwrap_err();

    match error {
        AgentConfigError::InvalidField { field, .. } => assert_eq!(field, "context_window"),
        other => panic!("unexpected error: {other:?}"),
    }
}

fn temp_dir(label: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "opencompany-agent-config-{label}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}
