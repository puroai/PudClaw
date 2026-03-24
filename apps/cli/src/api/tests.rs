use std::fs;
use std::path::PathBuf;

use clap::Parser;
use opencompany_core::{AgentConfig, Skill};

use crate::CliArgs;

use super::{build_agent_system_prompt, default_exec_workdir, load_agent_skills, RuntimeOptions};

#[test]
fn runtime_options_default_session_db_is_applied() {
    let options = RuntimeOptions::from_env_and_args(
        String::from("sess-1"),
        None,
        None,
        None,
        Some(String::from("gpt-4.1-mini")),
        Some(String::from("https://example.com")),
        Some(String::from("key")),
        Some(String::from("provider")),
        None,
        Some(std::env::temp_dir()),
        None,
        Some(30),
    )
    .unwrap();

    assert!(options.session_db.ends_with(".opencompany/session.db"));
}

#[test]
fn runtime_options_load_config_and_use_its_model() {
    let root = temp_dir("runtime-options-agent-config");
    let config_path = root.join("agent.json");
    fs::create_dir_all(root.join("skills")).unwrap();
    fs::write(
        &config_path,
        r#"{
            "model": "gpt-4.1",
            "context_window": 24000,
            "skills_dir": "./skills",
            "skills": ["code-review"]
        }"#,
    )
    .unwrap();

    let options = RuntimeOptions::from_env_and_args(
        String::from("sess-1"),
        None,
        None,
        Some(config_path.clone()),
        None,
        Some(String::from("https://example.com")),
        Some(String::from("key")),
        Some(String::from("provider")),
        None,
        Some(std::env::temp_dir()),
        None,
        Some(30),
    )
    .unwrap();

    assert_eq!(options.config_path, Some(config_path));
    assert_eq!(options.model, "gpt-4.1");
    assert_eq!(
        options
            .config
            .as_ref()
            .and_then(|config| config.context_window),
        Some(24_000)
    );
}

#[test]
fn clap_requires_session_id() {
    let result = CliArgs::try_parse_from(["agent-tui"]);

    assert!(result.is_err());
}

#[test]
fn clap_accepts_config_flag() {
    let args = CliArgs::try_parse_from([
        "agent-tui",
        "--session-id",
        "sess-1",
        "--config",
        "agent.json",
    ])
    .unwrap();

    assert_eq!(args.config, Some(PathBuf::from("agent.json")));
}

#[test]
fn default_exec_workdir_resolves_to_existing_directory() {
    let workdir = default_exec_workdir().unwrap();

    assert!(workdir.exists());
    assert!(workdir.is_dir());
}

#[test]
fn build_agent_system_prompt_keeps_runtime_prompt_before_config_and_skills() {
    let config = AgentConfig {
        model: String::from("gpt-4.1-mini"),
        context_window: Some(32_000),
        system_prompt: Some(String::from("Config instructions.")),
        tools: vec![String::from("read")],
        skills: vec![String::from("code-review")],
        skills_dir: Some(PathBuf::from("/tmp/skills")),
    };
    let skills = vec![Skill {
        dir: PathBuf::from("/tmp/skills/code-review"),
        skill_file: PathBuf::from("/tmp/skills/code-review/SKILL.md"),
        reference_file: None,
        license_file: None,
        resources_dir: None,
        scripts_dir: None,
        name: String::from("code-review"),
        description: String::from("Review code carefully"),
        content: String::from("# Code Review\n\n## Instructions\nLook for bugs."),
    }];

    let prompt =
        build_agent_system_prompt(Some("Runtime instructions."), Some(&config), &skills).unwrap();

    assert!(prompt.starts_with("Runtime instructions.\n\nConfig instructions."));
    assert!(prompt.contains("Skill: code-review"));
}

#[test]
fn load_agent_skills_returns_empty_when_skills_dir_missing() {
    let root = temp_dir("skills-dir-missing");
    let config = AgentConfig {
        model: String::from("gpt-4.1-mini"),
        context_window: None,
        system_prompt: None,
        tools: vec![],
        skills: vec![String::from("any")],
        skills_dir: Some(root.join("no-such-skills-dir")),
    };

    let skills = load_agent_skills(Some(&config)).unwrap();
    assert!(skills.is_empty());
}

#[test]
fn load_agent_skills_skips_unknown_skill_names() {
    let root = temp_dir("unknown-skill");
    let skills_dir = root.join("skills");
    fs::create_dir_all(&skills_dir).unwrap();
    let skill_dir = skills_dir.join("known");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        r#"---
name: known-skill
description: A known skill
---

# Known

Body.
"#,
    )
    .unwrap();

    let config = AgentConfig {
        model: String::from("gpt-4.1-mini"),
        context_window: None,
        system_prompt: None,
        tools: vec![],
        skills: vec![String::from("missing-skill"), String::from("known-skill")],
        skills_dir: Some(skills_dir),
    };

    let skills = load_agent_skills(Some(&config)).unwrap();
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].name, "known-skill");
}

fn temp_dir(label: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "opencompany-cli-api-tests-{label}-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    root
}
