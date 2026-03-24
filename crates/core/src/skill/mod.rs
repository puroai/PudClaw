use std::fs;
use std::path::{Path, PathBuf};

use thiserror::Error;

const SKILL_FILE_NAME: &str = "SKILL.md";
const REFERENCE_FILE_NAME: &str = "reference.md";
const LICENSE_FILE_NAME: &str = "LICENSE.txt";
const RESOURCES_DIR_NAME: &str = "resources";
const SCRIPTS_DIR_NAME: &str = "scripts";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillHeader {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub dir: PathBuf,
    pub skill_file: PathBuf,
    pub reference_file: Option<PathBuf>,
    pub license_file: Option<PathBuf>,
    pub resources_dir: Option<PathBuf>,
    pub scripts_dir: Option<PathBuf>,
    pub name: String,
    pub description: String,
    pub content: String,
}

impl Skill {
    pub fn header(&self) -> SkillHeader {
        SkillHeader {
            name: self.name.clone(),
            description: self.description.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SkillLoader {
    root_dir: PathBuf,
}

impl SkillLoader {
    pub fn new(root_dir: impl Into<PathBuf>) -> Result<Self, SkillError> {
        let root_dir = root_dir.into();
        if !root_dir.exists() {
            return Err(SkillError::RootNotFound(root_dir));
        }

        if !root_dir.is_dir() {
            return Err(SkillError::RootIsNotDirectory(root_dir));
        }

        Ok(Self { root_dir })
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn load_all(&self) -> Result<Vec<Skill>, SkillError> {
        let mut skills = Vec::new();

        for entry in fs::read_dir(&self.root_dir)
            .map_err(|source| SkillError::ReadDirFailed(self.root_dir.clone(), source))?
        {
            let entry =
                entry.map_err(|source| SkillError::ReadDirFailed(self.root_dir.clone(), source))?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            if !path.join(SKILL_FILE_NAME).exists() {
                continue;
            }

            skills.push(self.load_skill_dir(&path)?);
        }

        skills.sort_by(|left, right| {
            left.name
                .cmp(&right.name)
                .then_with(|| left.dir.cmp(&right.dir))
        });

        Ok(skills)
    }

    pub fn load_skill_dir(&self, skill_dir: impl AsRef<Path>) -> Result<Skill, SkillError> {
        let skill_dir = skill_dir.as_ref();
        if !skill_dir.exists() {
            return Err(SkillError::SkillDirectoryNotFound(skill_dir.to_path_buf()));
        }

        if !skill_dir.is_dir() {
            return Err(SkillError::SkillDirectoryIsNotDirectory(
                skill_dir.to_path_buf(),
            ));
        }

        let skill_file = skill_dir.join(SKILL_FILE_NAME);
        if !skill_file.exists() {
            return Err(SkillError::MissingSkillFile(skill_dir.to_path_buf()));
        }

        let document = fs::read_to_string(&skill_file)
            .map_err(|source| SkillError::ReadSkillFileFailed(skill_file.clone(), source))?;
        let parsed = parse_skill_markdown(&document, &skill_file)?;

        Ok(Skill {
            dir: skill_dir.to_path_buf(),
            skill_file,
            reference_file: optional_file(skill_dir.join(REFERENCE_FILE_NAME)),
            license_file: optional_file(skill_dir.join(LICENSE_FILE_NAME)),
            resources_dir: optional_dir(skill_dir.join(RESOURCES_DIR_NAME)),
            scripts_dir: optional_dir(skill_dir.join(SCRIPTS_DIR_NAME)),
            name: parsed.header.name,
            description: parsed.header.description,
            content: parsed.content,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedSkillMarkdown {
    header: SkillHeader,
    content: String,
}

#[derive(Debug, Error)]
pub enum SkillError {
    #[error("skill root does not exist: {0}")]
    RootNotFound(PathBuf),
    #[error("skill root is not a directory: {0}")]
    RootIsNotDirectory(PathBuf),
    #[error("failed to scan skill root {0}: {1}")]
    ReadDirFailed(PathBuf, #[source] std::io::Error),
    #[error("skill directory does not exist: {0}")]
    SkillDirectoryNotFound(PathBuf),
    #[error("skill path is not a directory: {0}")]
    SkillDirectoryIsNotDirectory(PathBuf),
    #[error("missing SKILL.md in skill directory: {0}")]
    MissingSkillFile(PathBuf),
    #[error("failed to read skill file {0}: {1}")]
    ReadSkillFileFailed(PathBuf, #[source] std::io::Error),
    #[error("invalid skill front matter in {path}: {message}")]
    InvalidSkillFrontMatter { path: PathBuf, message: String },
}

fn parse_skill_markdown(input: &str, path: &Path) -> Result<ParsedSkillMarkdown, SkillError> {
    let normalized = input.replace("\r\n", "\n");
    let mut lines = normalized.lines();

    if lines.next() != Some("---") {
        return Err(SkillError::InvalidSkillFrontMatter {
            path: path.to_path_buf(),
            message: String::from("expected `---` to start header"),
        });
    }

    let mut header_lines = Vec::new();
    let mut found_header_end = false;
    for line in lines.by_ref() {
        if line == "---" {
            found_header_end = true;
            break;
        }
        header_lines.push(line);
    }

    if !found_header_end {
        return Err(SkillError::InvalidSkillFrontMatter {
            path: path.to_path_buf(),
            message: String::from("expected closing `---` for header"),
        });
    }

    let header = parse_skill_header(&header_lines.join("\n"), path)?;
    let content = lines.collect::<Vec<_>>().join("\n").trim().to_string();

    if content.is_empty() {
        return Err(SkillError::InvalidSkillFrontMatter {
            path: path.to_path_buf(),
            message: String::from("skill content must not be empty"),
        });
    }

    Ok(ParsedSkillMarkdown { header, content })
}

fn parse_skill_header(input: &str, path: &Path) -> Result<SkillHeader, SkillError> {
    let mut name = None;
    let mut description = None;

    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let Some((key, value)) = trimmed.split_once(':') else {
            return Err(SkillError::InvalidSkillFrontMatter {
                path: path.to_path_buf(),
                message: format!("invalid header line `{trimmed}`"),
            });
        };

        let key = key.trim();
        let value = value.trim().trim_matches('"').trim_matches('\'');

        match key {
            "name" => name = Some(value.to_string()),
            "description" => description = Some(value.to_string()),
            _ => {}
        }
    }

    let name = name.filter(|value| !value.is_empty()).ok_or_else(|| {
        SkillError::InvalidSkillFrontMatter {
            path: path.to_path_buf(),
            message: String::from("missing required `name`"),
        }
    })?;
    let description = description
        .filter(|value| !value.is_empty())
        .ok_or_else(|| SkillError::InvalidSkillFrontMatter {
            path: path.to_path_buf(),
            message: String::from("missing required `description`"),
        })?;

    Ok(SkillHeader { name, description })
}

fn optional_file(path: PathBuf) -> Option<PathBuf> {
    path.is_file().then_some(path)
}

fn optional_dir(path: PathBuf) -> Option<PathBuf> {
    path.is_dir().then_some(path)
}

#[cfg(test)]
mod tests;
