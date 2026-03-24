use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::session::SessionId;

pub type MemoryMetadata = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoryId(String);

impl MemoryId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryKind {
    Fact,
    Preference,
    Constraint,
    Summary,
    Episode,
    Working,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryScope {
    Global,
    Session(SessionId),
    Agent(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryRecord {
    pub id: MemoryId,
    pub kind: MemoryKind,
    pub scope: MemoryScope,
    pub content: String,
    pub metadata: MemoryMetadata,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpsertMemoryRequest {
    pub id: Option<MemoryId>,
    pub kind: MemoryKind,
    pub scope: MemoryScope,
    pub content: String,
    pub metadata: MemoryMetadata,
}

impl UpsertMemoryRequest {
    pub fn new(kind: MemoryKind, scope: MemoryScope, content: impl Into<String>) -> Self {
        Self {
            id: None,
            kind,
            scope,
            content: content.into(),
            metadata: MemoryMetadata::new(),
        }
    }

    pub fn with_id(mut self, id: MemoryId) -> Self {
        self.id = Some(id);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryQuery {
    pub scope: Option<MemoryScope>,
    pub kinds: Vec<MemoryKind>,
    pub text: Option<String>,
    pub limit: Option<usize>,
}

impl MemoryQuery {
    pub fn new() -> Self {
        Self {
            scope: None,
            kinds: Vec::new(),
            text: None,
            limit: None,
        }
    }
}

impl Default for MemoryQuery {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryError {
    message: String,
}

impl MemoryError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for MemoryError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "memory error: {}", self.message)
    }
}

impl Error for MemoryError {}

pub trait MemoryStore {
    fn upsert_memory(&self, request: UpsertMemoryRequest) -> Result<MemoryRecord, MemoryError>;
    fn get_memory(&self, memory_id: &MemoryId) -> Result<Option<MemoryRecord>, MemoryError>;
    fn recall(&self, query: MemoryQuery) -> Result<Vec<MemoryRecord>, MemoryError>;
    fn delete_memory(&self, memory_id: &MemoryId) -> Result<(), MemoryError>;
}
