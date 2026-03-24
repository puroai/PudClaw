use std::path::PathBuf;

use provider::SystemInstruction;

use super::{
    compose_system_prompt, configured_skills_prompt, react_system_prompt, tool_system_prompt,
    SystemPromptBuilder,
};
use crate::Skill;

#[test]
fn builder_joins_sections_with_blank_lines() {
    let prompt = SystemPromptBuilder::new()
        .with_rule("You are an agent.")
        .with_section("Rules:", ["Rule one", "Rule two"])
        .build();

    assert_eq!(prompt, "You are an agent.\n\nRules:\nRule one\nRule two");
}

#[test]
fn builder_skips_empty_lines_and_empty_sections() {
    let prompt = SystemPromptBuilder::new()
        .with_section("", ["", "Keep this line", "   "])
        .with_section("Ignored", ["   "])
        .build();

    assert_eq!(prompt, "Keep this line");
}

#[test]
fn builder_can_build_system_instruction() {
    let instruction: SystemInstruction = SystemPromptBuilder::new()
        .with_rule("System message")
        .build_instruction();

    assert_eq!(
        instruction.content.to_plain_text().as_deref(),
        Some("System message")
    );
}

#[test]
fn tool_system_prompt_contains_tool_calling_instructions() {
    let prompt = tool_system_prompt();

    assert!(prompt.starts_with("<tool_agent>"));
    assert!(prompt.ends_with("</tool_agent>"));
    assert!(prompt.contains("You are a helpful assistant with access to tools."));
    assert!(prompt.contains("call the appropriate tools."));
    assert!(prompt.contains("Pass tool arguments as a single JSON object"));
}

#[test]
fn react_system_prompt_delegates_to_tool_system_prompt() {
    assert_eq!(react_system_prompt(), tool_system_prompt());
}

#[test]
fn compose_system_prompt_puts_prefix_first() {
    let prompt = compose_system_prompt(Some("Custom rules"), Some("Base rules"));

    assert_eq!(prompt, "Custom rules\n\nBase rules");
}

#[test]
fn compose_system_prompt_skips_empty_sections() {
    let prompt = compose_system_prompt(Some("  "), Some("Base rules"));

    assert_eq!(prompt, "Base rules");
}

#[test]
fn configured_skills_prompt_renders_xml_skill_system_and_locations() {
    let prompt = configured_skills_prompt(
        PathBuf::from("/mnt/skills"),
        &[Skill {
            dir: PathBuf::from("/tmp/review"),
            skill_file: PathBuf::from("/tmp/review/SKILL.md"),
            reference_file: None,
            license_file: None,
            resources_dir: None,
            scripts_dir: None,
            name: String::from("code-review"),
            description: String::from("Review code carefully"),
            content: String::from("# Code Review\n\n## Instructions\nCheck for regressions."),
        }],
    )
    .unwrap();

    assert!(prompt.starts_with("<skill_system>"));
    assert!(prompt.ends_with("</skill_system>"));
    assert!(prompt.contains("<available_skills>"));
    assert!(prompt.contains("</available_skills>"));
    assert!(prompt.contains("<name>code-review</name>"));
    assert!(prompt.contains("<description>Review code carefully</description>"));
    assert!(prompt.contains("<location>/tmp/review/SKILL.md</location>"));
    assert!(prompt.contains("**Skills are located at:** /mnt/skills"));
    assert!(!prompt.contains("# Code Review"));
}
