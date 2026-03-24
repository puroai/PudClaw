use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use provider::{Tool, ToolError};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::tool_schemas;
use utils::{IdGenerator, UuidIdGenerator};

const TODO_TOOL_NAME: &str = "todo";
const TODO_STORAGE_DIR: &str = ".opencompany";
const TODO_STORAGE_FILE: &str = "todos.json";

#[derive(Debug, Clone)]
pub struct TodoTool {
    root: PathBuf,
    id_generator: UuidIdGenerator,
}

impl TodoTool {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, ToolError> {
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
            id_generator: UuidIdGenerator::new(),
        })
    }

    fn storage_path(&self) -> PathBuf {
        self.root.join(TODO_STORAGE_DIR).join(TODO_STORAGE_FILE)
    }

    fn load_store(&self) -> Result<TodoStore, ToolError> {
        let path = self.storage_path();
        if !path.exists() {
            return Ok(TodoStore::default());
        }

        let content = fs::read_to_string(&path).map_err(|error| {
            ToolError::new(format!(
                "failed to read todo store {}: {error}",
                path.display()
            ))
        })?;

        serde_json::from_str(&content)
            .map_err(|error| ToolError::new(format!("failed to parse todo store JSON: {error}")))
    }

    fn save_store(&self, store: &TodoStore) -> Result<(), ToolError> {
        let path = self.storage_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                ToolError::new(format!(
                    "failed to create todo storage directory {}: {error}",
                    parent.display()
                ))
            })?;
        }

        let content = serde_json::to_string_pretty(store)
            .map_err(|error| ToolError::new(format!("failed to serialize todo store: {error}")))?;
        fs::write(&path, content).map_err(|error| {
            ToolError::new(format!(
                "failed to write todo store {}: {error}",
                path.display()
            ))
        })
    }
}

impl Tool for TodoTool {
    fn name(&self) -> &str {
        TODO_TOOL_NAME
    }

    fn description(&self) -> &str {
        "Manage a workspace todo list. Input JSON: {\"action\":\"list|add|update|complete|reopen|remove\",...}. Todos are stored under the tool root in .opencompany/todos.json."
    }

    fn parameters_schema(&self) -> Option<Value> {
        Some(tool_schemas::todo())
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        let request: TodoRequest = serde_json::from_str(input)
            .map_err(|error| ToolError::new(format!("invalid todo input JSON: {error}")))?;
        let mut store = self.load_store()?;

        let response = match request {
            TodoRequest::List { status } => {
                let items = store
                    .items
                    .iter()
                    .filter(|item| match status.as_deref() {
                        Some("open") => item.status == TodoStatus::Open,
                        Some("completed") => item.status == TodoStatus::Completed,
                        _ => true,
                    })
                    .cloned()
                    .collect::<Vec<_>>();

                TodoResponse::List {
                    items,
                    total: store.items.len(),
                }
            }
            TodoRequest::Add {
                title,
                details,
                tags,
            } => {
                let title = title.trim();
                if title.is_empty() {
                    return Err(ToolError::new("todo title must not be empty"));
                }

                let now = unix_secs_now();
                let item = TodoItem {
                    id: self
                        .id_generator
                        .generate_id()
                        .map_err(|error| ToolError::new(error.to_string()))?,
                    title: title.to_string(),
                    details: details.filter(|value| !value.trim().is_empty()),
                    status: TodoStatus::Open,
                    tags: tags.unwrap_or_default(),
                    created_at_unix_secs: now,
                    updated_at_unix_secs: now,
                };
                store.items.push(item.clone());
                self.save_store(&store)?;

                TodoResponse::Item { item }
            }
            TodoRequest::Update {
                id,
                title,
                details,
                tags,
            } => {
                let item = store
                    .items
                    .iter_mut()
                    .find(|item| item.id == id)
                    .ok_or_else(|| ToolError::new(format!("todo not found: {id}")))?;

                if let Some(title) = title {
                    let title = title.trim();
                    if title.is_empty() {
                        return Err(ToolError::new("todo title must not be empty"));
                    }
                    item.title = title.to_string();
                }
                if let Some(details) = details {
                    item.details = if details.trim().is_empty() {
                        None
                    } else {
                        Some(details)
                    };
                }
                if let Some(tags) = tags {
                    item.tags = tags;
                }
                item.updated_at_unix_secs = unix_secs_now();
                let item = item.clone();
                self.save_store(&store)?;

                TodoResponse::Item { item }
            }
            TodoRequest::Complete { id } => {
                let item = update_status(&mut store, &id, TodoStatus::Completed)?;
                self.save_store(&store)?;
                TodoResponse::Item { item }
            }
            TodoRequest::Reopen { id } => {
                let item = update_status(&mut store, &id, TodoStatus::Open)?;
                self.save_store(&store)?;
                TodoResponse::Item { item }
            }
            TodoRequest::Remove { id } => {
                let index = store
                    .items
                    .iter()
                    .position(|item| item.id == id)
                    .ok_or_else(|| ToolError::new(format!("todo not found: {id}")))?;
                let item = store.items.remove(index);
                self.save_store(&store)?;
                TodoResponse::Removed {
                    id: item.id,
                    title: item.title,
                }
            }
        };

        serde_json::to_string(&response)
            .map_err(|error| ToolError::new(format!("failed to serialize todo response: {error}")))
    }
}

fn update_status(
    store: &mut TodoStore,
    id: &str,
    status: TodoStatus,
) -> Result<TodoItem, ToolError> {
    let item = store
        .items
        .iter_mut()
        .find(|item| item.id == id)
        .ok_or_else(|| ToolError::new(format!("todo not found: {id}")))?;
    item.status = status;
    item.updated_at_unix_secs = unix_secs_now();
    Ok(item.clone())
}

fn unix_secs_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn absolute_normalized(path: PathBuf) -> Result<PathBuf, ToolError> {
    let absolute = if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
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
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !normalized.pop() {
                    normalized.push(component.as_os_str());
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    normalized
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct TodoStore {
    #[serde(default)]
    items: Vec<TodoItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    Open,
    Completed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodoItem {
    pub id: String,
    pub title: String,
    pub details: Option<String>,
    pub status: TodoStatus,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at_unix_secs: u64,
    pub updated_at_unix_secs: u64,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum TodoRequest {
    List {
        status: Option<String>,
    },
    Add {
        title: String,
        details: Option<String>,
        tags: Option<Vec<String>>,
    },
    Update {
        id: String,
        title: Option<String>,
        details: Option<String>,
        tags: Option<Vec<String>>,
    },
    Complete {
        id: String,
    },
    Reopen {
        id: String,
    },
    Remove {
        id: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum TodoResponse {
    List { items: Vec<TodoItem>, total: usize },
    Item { item: TodoItem },
    Removed { id: String, title: String },
}

#[cfg(test)]
mod tests;
