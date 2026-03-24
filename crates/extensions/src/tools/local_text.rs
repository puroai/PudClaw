use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

use provider::{Tool, ToolDefinition, ToolError, ToolRegistry, Tools};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::tool_schemas;

const READ_TOOL_NAME: &str = "read";
const WRITE_TOOL_NAME: &str = "write";
const EDIT_TOOL_NAME: &str = "edit";

pub struct LocalTextTools {
    registry: ToolRegistry,
}

impl LocalTextTools {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, ToolError> {
        let scope = AccessScope::new(root)?;
        let registry = ToolRegistry::new()
            .with_tool(ReadFileTool::from_scope(scope.clone()))
            .with_tool(WriteFileTool::from_scope(scope.clone()))
            .with_tool(EditFileTool::from_scope(scope));

        Ok(Self { registry })
    }
}

impl Tools for LocalTextTools {
    fn definitions(&self) -> Vec<ToolDefinition> {
        self.registry.definitions()
    }

    fn get(&self, name: &str) -> Option<&dyn Tool> {
        self.registry.get(name)
    }
}

#[derive(Debug, Clone)]
pub struct ReadFileTool {
    scope: AccessScope,
}

impl ReadFileTool {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, ToolError> {
        Ok(Self {
            scope: AccessScope::new(root)?,
        })
    }

    fn from_scope(scope: AccessScope) -> Self {
        Self { scope }
    }
}

impl Tool for ReadFileTool {
    fn name(&self) -> &str {
        READ_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Read a UTF-8 text file inside the workspace. Input JSON: {\"path\":\"relative/path.txt\"}."
    }

    fn parameters_schema(&self) -> Option<Value> {
        Some(tool_schemas::read_file())
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        let request: ReadFileRequest = parse_request(input, self.name())?;
        let path = self.scope.resolve_existing_file(&request.path)?;
        let content = fs::read_to_string(&path).map_err(|error| {
            ToolError::new(format!("failed to read {}: {error}", path.display()))
        })?;

        to_json(&ReadFileResponse {
            path: self.scope.display_path(&path),
            content,
        })
    }
}

#[derive(Debug, Clone)]
pub struct WriteFileTool {
    scope: AccessScope,
}

impl WriteFileTool {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, ToolError> {
        Ok(Self {
            scope: AccessScope::new(root)?,
        })
    }

    fn from_scope(scope: AccessScope) -> Self {
        Self { scope }
    }
}

impl Tool for WriteFileTool {
    fn name(&self) -> &str {
        WRITE_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Write UTF-8 text to a file inside the workspace. Input JSON: {\"path\":\"relative/path.txt\",\"content\":\"...\",\"create_parents\":true}."
    }

    fn parameters_schema(&self) -> Option<Value> {
        Some(tool_schemas::write_file())
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        let request: WriteFileRequest = parse_request(input, self.name())?;
        let path = self
            .scope
            .resolve_for_write(&request.path, request.create_parents)?;

        if request.create_parents {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|error| {
                    ToolError::new(format!(
                        "failed to create parent directories for {}: {error}",
                        path.display()
                    ))
                })?;
            }
        } else if let Some(parent) = path.parent() {
            if !parent.exists() {
                return Err(ToolError::new(format!(
                    "parent directory does not exist for {}",
                    self.scope.display_path(&path)
                )));
            }
        }

        fs::write(&path, request.content.as_bytes()).map_err(|error| {
            ToolError::new(format!("failed to write {}: {error}", path.display()))
        })?;

        to_json(&WriteFileResponse {
            path: self.scope.display_path(&path),
            bytes_written: request.content.len(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct EditFileTool {
    scope: AccessScope,
}

impl EditFileTool {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, ToolError> {
        Ok(Self {
            scope: AccessScope::new(root)?,
        })
    }

    fn from_scope(scope: AccessScope) -> Self {
        Self { scope }
    }
}

impl Tool for EditFileTool {
    fn name(&self) -> &str {
        EDIT_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Edit a UTF-8 text file inside the workspace by replacing text. Input JSON: {\"path\":\"relative/path.txt\",\"old_text\":\"before\",\"new_text\":\"after\",\"replace_all\":false}."
    }

    fn parameters_schema(&self) -> Option<Value> {
        Some(tool_schemas::edit_file())
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        let request: EditFileRequest = parse_request(input, self.name())?;
        if request.old_text.is_empty() {
            return Err(ToolError::new("edit requires a non-empty old_text value"));
        }

        let path = self.scope.resolve_existing_file(&request.path)?;
        let content = fs::read_to_string(&path).map_err(|error| {
            ToolError::new(format!("failed to read {}: {error}", path.display()))
        })?;
        let matches = content.matches(&request.old_text).count();

        if matches == 0 {
            return Err(ToolError::new(format!(
                "text to replace was not found in {}",
                self.scope.display_path(&path)
            )));
        }

        if !request.replace_all && matches > 1 {
            return Err(ToolError::new(format!(
                "found {} matches in {}; set replace_all to true or provide a more specific old_text",
                matches,
                self.scope.display_path(&path)
            )));
        }

        let updated = if request.replace_all {
            content.replace(&request.old_text, &request.new_text)
        } else {
            content.replacen(&request.old_text, &request.new_text, 1)
        };

        fs::write(&path, updated.as_bytes()).map_err(|error| {
            ToolError::new(format!("failed to write {}: {error}", path.display()))
        })?;

        to_json(&EditFileResponse {
            path: self.scope.display_path(&path),
            replacements: if request.replace_all { matches } else { 1 },
        })
    }
}

#[derive(Debug, Clone)]
struct AccessScope {
    root: PathBuf,
}

impl AccessScope {
    fn new(root: impl Into<PathBuf>) -> Result<Self, ToolError> {
        let root = absolute_normalized(root.into())?;
        if !root.exists() {
            return Err(ToolError::new(format!(
                "tool root does not exist: {}",
                root.display()
            )));
        }

        let canonical_root = fs::canonicalize(&root).map_err(|error| {
            ToolError::new(format!(
                "failed to resolve tool root {}: {error}",
                root.display()
            ))
        })?;

        Ok(Self {
            root: canonical_root,
        })
    }

    fn resolve_existing_file(&self, requested_path: &str) -> Result<PathBuf, ToolError> {
        let candidate = self.resolve_candidate(requested_path)?;
        let canonical = fs::canonicalize(&candidate).map_err(|error| {
            ToolError::new(format!(
                "failed to resolve {}: {error}",
                candidate.display()
            ))
        })?;
        self.ensure_within_root(&canonical)?;

        if !canonical.is_file() {
            return Err(ToolError::new(format!(
                "{} is not a file",
                self.display_path(&canonical)
            )));
        }

        Ok(canonical)
    }

    fn resolve_for_write(
        &self,
        requested_path: &str,
        create_parents: bool,
    ) -> Result<PathBuf, ToolError> {
        let candidate = self.resolve_candidate(requested_path)?;
        let parent = candidate.parent().ok_or_else(|| {
            ToolError::new(format!(
                "path has no parent directory: {}",
                self.display_path(&candidate)
            ))
        })?;

        if !parent.exists() && !create_parents {
            return Err(ToolError::new(format!(
                "parent directory does not exist for {}",
                self.display_path(&candidate)
            )));
        }

        let anchor = nearest_existing_path(parent)?;
        let canonical_anchor = fs::canonicalize(&anchor).map_err(|error| {
            ToolError::new(format!("failed to resolve {}: {error}", anchor.display()))
        })?;
        self.ensure_within_root(&canonical_anchor)?;

        Ok(candidate)
    }

    fn resolve_candidate(&self, requested_path: &str) -> Result<PathBuf, ToolError> {
        let requested = Path::new(requested_path);
        if requested.as_os_str().is_empty() {
            return Err(ToolError::new("path must not be empty"));
        }

        if requested.is_absolute() {
            return Err(ToolError::new(
                "absolute paths are not allowed; provide a path relative to the workspace root",
            ));
        }

        let candidate = normalize_path(self.root.join(requested));
        self.ensure_within_root(&candidate)?;

        Ok(candidate)
    }

    fn ensure_within_root(&self, candidate: &Path) -> Result<(), ToolError> {
        if candidate.starts_with(&self.root) {
            Ok(())
        } else {
            Err(ToolError::new(format!(
                "path escapes the workspace root: {}",
                candidate.display()
            )))
        }
    }

    fn display_path(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .map(|relative| relative.display().to_string())
            .unwrap_or_else(|_| path.display().to_string())
    }
}

#[derive(Debug, Deserialize)]
struct ReadFileRequest {
    path: String,
}

#[derive(Debug, Serialize)]
struct ReadFileResponse {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct WriteFileRequest {
    path: String,
    content: String,
    #[serde(default)]
    create_parents: bool,
}

#[derive(Debug, Serialize)]
struct WriteFileResponse {
    path: String,
    bytes_written: usize,
}

#[derive(Debug, Deserialize)]
struct EditFileRequest {
    path: String,
    old_text: String,
    new_text: String,
    #[serde(default)]
    replace_all: bool,
}

#[derive(Debug, Serialize)]
struct EditFileResponse {
    path: String,
    replacements: usize,
}

fn parse_request<T>(input: &str, tool_name: &str) -> Result<T, ToolError>
where
    T: for<'de> Deserialize<'de>,
{
    serde_json::from_str(input)
        .map_err(|error| ToolError::new(format!("invalid {tool_name} input JSON: {error}")))
}

fn to_json<T>(value: &T) -> Result<String, ToolError>
where
    T: Serialize,
{
    serde_json::to_string(value)
        .map_err(|error| ToolError::new(format!("failed to serialize tool output: {error}")))
}

fn absolute_normalized(path: PathBuf) -> Result<PathBuf, ToolError> {
    let absolute = if path.is_absolute() {
        path
    } else {
        env::current_dir()
            .map_err(|error| {
                ToolError::new(format!("failed to resolve current directory: {error}"))
            })?
            .join(path)
    };

    Ok(normalize_path(absolute))
}

fn normalize_path(path: PathBuf) -> PathBuf {
    let mut normalized = PathBuf::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    normalized.push(component.as_os_str());
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    normalized
}

fn nearest_existing_path(path: &Path) -> Result<PathBuf, ToolError> {
    let mut candidate = path.to_path_buf();

    loop {
        if candidate.exists() {
            return Ok(candidate);
        }

        if !candidate.pop() {
            return Err(ToolError::new(format!(
                "no existing parent directory was found for {}",
                path.display()
            )));
        }
    }
}

#[cfg(test)]
mod tests;
