use std::path::Path;

use provider::SystemInstruction;

use crate::Skill;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemPromptBuilder {
    sections: Vec<SystemPromptSection>,
}

impl SystemPromptBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_section(
        mut self,
        title: impl Into<String>,
        lines: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.sections.push(SystemPromptSection {
            title: title.into(),
            lines: lines.into_iter().map(Into::into).collect(),
        });
        self
    }

    pub fn with_rule(self, rule: impl Into<String>) -> Self {
        self.with_section(String::new(), [rule.into()])
    }

    pub fn build(self) -> String {
        self.sections
            .into_iter()
            .filter_map(|section| {
                let lines = section
                    .lines
                    .into_iter()
                    .map(|line| line.trim().to_string())
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>();
                if lines.is_empty() {
                    return None;
                }

                let mut rendered = Vec::new();
                if !section.title.trim().is_empty() {
                    rendered.push(section.title.trim().to_string());
                }
                rendered.extend(lines);
                Some(rendered.join("\n"))
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    pub fn build_instruction(self) -> SystemInstruction {
        SystemInstruction::new(self.build())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SystemPromptSection {
    title: String,
    lines: Vec<String>,
}

pub fn react_system_prompt() -> String {
    tool_system_prompt()
}

/// Instructions for models that use OpenAI-style function calling (no Thought/Action text protocol).
pub fn tool_system_prompt() -> String {
    let inner = SystemPromptBuilder::new()
        .with_rule("You are a helpful assistant with access to tools.")
        .with_rule(
            "When a task needs filesystem, shell, todos, or other registered capabilities, call the appropriate tools.",
        )
        .with_rule("Pass tool arguments as a single JSON object matching each tool's schema.")
        .with_rule("When you have enough information, reply with a clear final answer in natural language (no special section headers).")
        .build();

    format!("<tool_agent>\n{inner}\n</tool_agent>")
}

pub fn compose_system_prompt(prefix: Option<&str>, suffix: Option<&str>) -> String {
    [prefix, suffix]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|section| !section.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Builds the `<skill_system>` block listing configured skills (from [`SkillLoader`]) for progressive loading.
/// `skills_root` is the directory passed to [`crate::SkillLoader::new`] (shown to the model as the skills root).
pub fn configured_skills_prompt(skills_root: impl AsRef<Path>, skills: &[Skill]) -> Option<String> {
    if skills.is_empty() {
        return None;
    }

    let skills_root = skills_root.as_ref().display().to_string();
    let mut blocks = Vec::new();
    blocks.push("<skill_system>".to_string());
    blocks.push(
        "You have access to skills that provide optimized workflows for specific tasks. Each skill contains best practices, frameworks, and references to additional resources."
            .to_string(),
    );
    blocks.push(String::new());
    blocks.push("**Progressive Loading Pattern:**".to_string());
    blocks.push("1. When a user query matches a skill's use case, immediately call `read_file` on the skill's main file using the path attribute provided in the skill tag below".to_string());
    blocks.push("2. Read and understand the skill's workflow and instructions".to_string());
    blocks.push("3. The skill file contains references to external resources under the same folder".to_string());
    blocks.push("4. Load referenced resources only when needed during execution".to_string());
    blocks.push("5. Follow the skill's instructions precisely".to_string());
    blocks.push(String::new());
    blocks.push(format!(
        "**Skills are located at:** {}",
        escape_xml_text(&skills_root)
    ));
    blocks.push(String::new());
    blocks.push("<available_skills>".to_string());
    for skill in skills {
        blocks.push("    <skill>".to_string());
        blocks.push(format!(
            "        <name>{}</name>",
            escape_xml_text(&skill.name)
        ));
        blocks.push(format!(
            "        <description>{}</description>",
            escape_xml_text(&skill.description)
        ));
        let location = skill.skill_file.display().to_string();
        blocks.push(format!(
            "        <location>{}</location>",
            escape_xml_text(&location)
        ));
        blocks.push("    </skill>".to_string());
    }
    blocks.push("</available_skills>".to_string());
    blocks.push(String::new());
    blocks.push("</skill_system>".to_string());

    Some(blocks.join("\n"))
}

fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests;
