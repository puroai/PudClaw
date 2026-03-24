use std::collections::BTreeMap;
use std::fmt::{Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use chrono::{DateTime, Utc};
use futures::executor::block_on;
use provider::{
    ChatAssistantToolCall, ChatAssistantToolFunctionBody, ChatContentPart, ChatImageUrl,
    ChatInputAudio, ChatMessage, ChatMessageContent,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use utils::{IdGenerationError, IdGenerator};

pub type SessionContentPart = ContentPart;
pub type SessionCompaction = CompactionEntry;
pub type ManagerResult<T> = Result<T, ManagerError>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(String);

impl SessionId {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for SessionId {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for SessionId {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct ResourceUri {
    pub protocol_id: String,
    pub locator: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

impl ResourceUri {
    pub fn new(protocol_id: impl Into<String>, locator: impl Into<String>) -> Self {
        Self {
            protocol_id: protocol_id.into(),
            locator: locator.into(),
            mime_type: None,
            size_bytes: None,
            display_name: None,
            metadata: None,
        }
    }

    pub fn with_mime_type(mut self, mime_type: impl Into<String>) -> Self {
        self.mime_type = Some(mime_type.into());
        self
    }

    pub fn with_display_name(mut self, name: impl Into<String>) -> Self {
        self.display_name = Some(name.into());
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageDimensions {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "media_type", rename_all = "lowercase")]
pub enum MediaType {
    Image {
        resource: ResourceUri,
        #[serde(skip_serializing_if = "Option::is_none")]
        dimensions: Option<ImageDimensions>,
        #[serde(skip_serializing_if = "Option::is_none")]
        thumbnail: Option<ResourceUri>,
    },
    Document {
        resource: ResourceUri,
        #[serde(skip_serializing_if = "Option::is_none")]
        preview_text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        page_count: Option<u32>,
    },
    Audio {
        resource: ResourceUri,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_seconds: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        transcript: Option<String>,
    },
    Video {
        resource: ResourceUri,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_seconds: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        thumbnail: Option<ResourceUri>,
        #[serde(skip_serializing_if = "Option::is_none")]
        transcript: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TextFormat {
    Plain,
    Markdown,
    Code { language: Option<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ContentPart {
    Text {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        format: Option<TextFormat>,
    },
    #[serde(rename = "toolCall")]
    ToolCall {
        call_id: String,
        tool_name: String,
        arguments: Value,
    },
    Image {
        media: MediaType,
        #[serde(skip_serializing_if = "Option::is_none")]
        alt_text: Option<String>,
    },
    File {
        media: MediaType,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    Audio {
        media: MediaType,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    Video {
        media: MediaType,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    User,
    Assistant,
    System,
    #[serde(rename = "toolResult")]
    ToolResult,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CostDetails {
    pub input_cost: f64,
    pub output_cost: f64,
    pub total_cost: f64,
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TokenUsage {
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub total_tokens: u32,
    pub cache_read_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
    pub cost: Option<CostDetails>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LlmMetadata {
    pub api: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub usage: Option<TokenUsage>,
    pub stop_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolMetadata {
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub is_error: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MessageContent {
    pub role: MessageRole,
    pub content: Vec<ContentPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
    #[serde(flatten)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub llm_metadata: Option<LlmMetadata>,
    #[serde(flatten)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_metadata: Option<ToolMetadata>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MessageEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub timestamp: DateTime<Utc>,
    pub message: MessageContent,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CompactionDetails {
    #[serde(default)]
    pub read_files: Vec<String>,
    #[serde(default)]
    pub modified_files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CompactionEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub timestamp: DateTime<Utc>,
    pub summary: String,
    pub first_kept_entry_id: String,
    pub tokens_before: u32,
    pub details: CompactionDetails,
    #[serde(default)]
    pub from_hook: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StopType {
    ToolCall,
    Finish,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StopToolRef {
    pub call_id: String,
    pub tool_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StopEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub timestamp: DateTime<Utc>,
    pub run_id: String,
    pub step: usize,
    pub stop_type: StopType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<TokenUsage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<StopToolRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SessionEntry {
    #[serde(rename = "message")]
    Message(MessageEntry),
    #[serde(rename = "stop")]
    Stop(StopEntry),
    #[serde(rename = "compaction")]
    Compaction(CompactionEntry),
}

impl SessionEntry {
    pub fn id(&self) -> &str {
        match self {
            Self::Message(entry) => &entry.id,
            Self::Stop(entry) => &entry.id,
            Self::Compaction(entry) => &entry.id,
        }
    }

    pub fn parent_id(&self) -> Option<&str> {
        match self {
            Self::Message(entry) => entry.parent_id.as_deref(),
            Self::Stop(entry) => entry.parent_id.as_deref(),
            Self::Compaction(entry) => entry.parent_id.as_deref(),
        }
    }

    pub fn timestamp(&self) -> DateTime<Utc> {
        match self {
            Self::Message(entry) => entry.timestamp,
            Self::Stop(entry) => entry.timestamp,
            Self::Compaction(entry) => entry.timestamp,
        }
    }

    pub fn kind(&self) -> SessionEntryKind {
        match self {
            Self::Message(_) => SessionEntryKind::Message,
            Self::Stop(_) => SessionEntryKind::Stop,
            Self::Compaction(_) => SessionEntryKind::Compaction,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionMeta {
    pub session_id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub entry_count: usize,
    pub total_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_entry_id: Option<String>,
    #[serde(default)]
    pub referenced_resources: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    SessionCreated(SessionCreatedEvent),
    EntryAppended(EntryAppendedEvent),
    ResourceAttached(ResourceAttachedEvent),
    SessionCompacted(SessionCompactedEvent),
    SessionDeleted(SessionDeletedEvent),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCreatedEvent {
    pub session_id: String,
    pub is_spawned: bool,
    pub parent_session_id: Option<String>,
    pub branch_entry_id: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryAppendedEvent {
    pub session_id: String,
    pub entry_id: String,
    pub entry_type: EntryType,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryType {
    Message { role: MessageRole },
    Stop,
    Compaction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceAttachedEvent {
    pub session_id: String,
    pub entry_id: String,
    pub resource_uri: ResourceUri,
    pub media_category: MediaCategory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaCategory {
    Image,
    Document,
    Audio,
    Video,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCompactedEvent {
    pub session_id: String,
    pub compaction_id: String,
    pub tokens_before: u32,
    pub summary_length: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionDeletedEvent {
    pub session_id: String,
    pub deleted_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResourceMetadata {
    pub uri: ResourceUri,
    pub mime_type: String,
    pub size_bytes: u64,
    pub created_at: Option<DateTime<Utc>>,
    pub modified_at: Option<DateTime<Utc>>,
    pub checksum: Option<Checksum>,
    pub extension: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checksum {
    Md5(String),
    Sha256(String),
    Custom { algorithm: String, value: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub end: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResourceOptions {
    pub range: Option<ByteRange>,
    pub presign: bool,
    pub presign_duration: Option<Duration>,
    pub extension: Option<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResourceReadResult {
    pub data: Bytes,
    pub metadata: ResourceMetadata,
    pub range: Option<ByteRange>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct UploadOptions {
    pub mime_type: Option<String>,
    pub checksum: Option<Checksum>,
    pub metadata: Option<Value>,
    pub overwrite: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessMode {
    Read,
    Write,
    ReadWrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Put,
    Post,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresignedUrl {
    pub url: String,
    pub method: HttpMethod,
    pub headers: Vec<Header>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CopyOptions {
    pub preserve_metadata: bool,
    pub verify_checksum: bool,
    pub metadata: Option<Value>,
}

#[derive(Debug, Error)]
pub enum ProtocolValidationError {
    #[error("invalid format: {0}")]
    InvalidFormat(String),
    #[error("missing required field: {0}")]
    MissingField(String),
    #[error("security violation: {0}")]
    SecurityViolation(String),
}

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("parse error: {0}")]
    ParseError(String),
    #[error("io error: {0}")]
    IoError(String),
    #[error("access denied: {0}")]
    AccessDenied(String),
    #[error("resource not found: {0}")]
    NotFound(String),
    #[error("protocol error: {0}")]
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedLocator {
    pub data: Value,
    pub original: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtocolCapabilities {
    pub can_read: bool,
    pub can_write: bool,
    pub can_delete: bool,
    pub can_presign: bool,
    pub can_metadata: bool,
    pub can_range_read: bool,
    pub max_read_size: Option<u64>,
}

impl Default for ProtocolCapabilities {
    fn default() -> Self {
        Self {
            can_read: true,
            can_write: false,
            can_delete: false,
            can_presign: false,
            can_metadata: true,
            can_range_read: false,
            max_read_size: None,
        }
    }
}

#[derive(Debug, Error)]
pub enum ResourceError {
    #[error("protocol not found: {0}")]
    ProtocolNotFound(String),
    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    #[error("validation error: {0}")]
    Validation(#[from] ProtocolValidationError),
    #[error("resource not found: {0}")]
    NotFound(String),
    #[error("access denied: {0}")]
    AccessDenied(String),
    #[error("io error: {0}")]
    Io(String),
    #[error("serialization error: {0}")]
    Serialization(String),
    #[error("unknown error: {0}")]
    Unknown(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryOptions {
    pub time_range: Option<TimeRange>,
    pub roles: Option<Vec<MessageRole>>,
    pub entry_types: Option<Vec<EntryType>>,
    pub pagination: Option<Pagination>,
    pub sort: SortOrder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeRange {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pagination {
    pub limit: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Ascending,
    Descending,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListOptions {
    pub pagination: Option<Pagination>,
    pub sort_by: ListSortField,
    pub sort_order: SortOrder,
    pub filter_created_after: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListSortField {
    #[default]
    CreatedAt,
    UpdatedAt,
    EntryCount,
    SessionId,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionStats {
    pub total_entries: usize,
    pub message_count: usize,
    pub compaction_count: usize,
    pub total_tokens: u64,
    pub resource_count: usize,
    pub first_entry_at: Option<DateTime<Utc>>,
    pub last_entry_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("session not found: {0}")]
    NotFound(String),
    #[error("entry not found: {0}")]
    EntryNotFound(String),
    #[error("invalid parent reference: {0}")]
    InvalidParent(String),
    #[error("concurrency conflict")]
    ConcurrentModification,
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(String),
    #[error("validation error: {0}")]
    Validation(String),
    #[error("unknown error: {0}")]
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriptionConfig {
    pub event_types: Option<Vec<EventTypeFilter>>,
    pub session_ids: Option<Vec<String>>,
    pub channel_capacity: usize,
}

impl Default for SubscriptionConfig {
    fn default() -> Self {
        Self {
            event_types: None,
            session_ids: None,
            channel_capacity: 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventTypeFilter {
    SessionCreated,
    EntryAppended,
    ResourceAttached,
    SessionCompacted,
    SessionDeleted,
    All,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EventBusStats {
    pub total_published: u64,
    pub total_delivered: u64,
    pub total_dropped: u64,
    pub active_subscribers: usize,
}

#[derive(Debug, Error)]
pub enum EventError {
    #[error("subscription failed: {0}")]
    SubscriptionFailed(String),
    #[error("channel full, event dropped")]
    ChannelFull,
    #[error("subscriber disconnected")]
    SubscriberDisconnected,
    #[error("unknown error: {0}")]
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagerConfig {
    pub max_tokens_per_session: u64,
    pub auto_compaction_threshold: u64,
    pub default_event_capacity: usize,
    pub track_resource_references: bool,
    pub extension: Option<Value>,
}

impl Default for ManagerConfig {
    fn default() -> Self {
        Self {
            max_tokens_per_session: 100_000,
            auto_compaction_threshold: 80_000,
            default_event_capacity: 1024,
            track_resource_references: true,
            extension: None,
        }
    }
}

#[derive(Debug, Error)]
pub enum ManagerError {
    #[error("storage error: {0}")]
    Storage(#[from] StorageError),
    #[error("resource error: {0}")]
    Resource(#[from] ResourceError),
    #[error("event error: {0}")]
    Event(#[from] EventError),
    #[error("session not found: {0}")]
    SessionNotFound(String),
    #[error("entry not found: {0}")]
    EntryNotFound(String),
    #[error("invalid operation: {0}")]
    InvalidOperation(String),
    #[error("token limit exceeded: {current} > {max}")]
    TokenLimitExceeded { current: u64, max: u64 },
    #[error("unknown error: {0}")]
    Unknown(String),
}

#[async_trait]
pub trait ResourceProtocol: Send + Sync {
    fn protocol_id(&self) -> &str;
    fn validate_locator(&self, locator: &str) -> Result<(), ProtocolValidationError>;
    fn parse_locator(&self, locator: &str) -> Result<ParsedLocator, ProtocolError>;
    fn canonicalize(&self, locator: &str) -> Result<String, ProtocolError>;
    fn capabilities(&self) -> ProtocolCapabilities;
}

#[async_trait]
pub trait ResourceManager: Send + Sync {
    fn register_protocol(
        &mut self,
        protocol: Box<dyn ResourceProtocol>,
    ) -> Option<Box<dyn ResourceProtocol>>;

    fn get_protocol(&self, protocol_id: &str) -> Option<&dyn ResourceProtocol>;

    async fn read(
        &self,
        uri: &ResourceUri,
        options: ResourceOptions,
    ) -> Result<ResourceReadResult, ResourceError>;

    async fn metadata(&self, uri: &ResourceUri) -> Result<ResourceMetadata, ResourceError>;

    async fn upload(
        &self,
        data: Bytes,
        protocol_id: &str,
        locator_hint: &str,
        options: UploadOptions,
    ) -> Result<ResourceUri, ResourceError>;

    async fn delete(&self, uri: &ResourceUri) -> Result<(), ResourceError>;

    async fn presign(
        &self,
        uri: &ResourceUri,
        access: AccessMode,
        duration: Duration,
    ) -> Result<PresignedUrl, ResourceError>;

    async fn copy(
        &self,
        source: &ResourceUri,
        target_protocol_id: &str,
        target_locator_hint: &str,
        options: CopyOptions,
    ) -> Result<ResourceUri, ResourceError>;

    async fn batch_metadata(
        &self,
        uris: &[ResourceUri],
    ) -> Result<Vec<Result<ResourceMetadata, ResourceError>>, ResourceError>;
}

#[async_trait]
pub trait SessionStorage: Send + Sync {
    async fn create_session(&self, meta: SessionMeta) -> Result<(), StorageError>;
    async fn append_entry(&self, session_id: &str, entry: SessionEntry)
        -> Result<(), StorageError>;
    async fn append_entries(
        &self,
        session_id: &str,
        entries: Vec<SessionEntry>,
    ) -> Result<(), StorageError>;
    async fn get_entries(
        &self,
        session_id: &str,
        options: QueryOptions,
    ) -> Result<Vec<SessionEntry>, StorageError>;
    async fn get_entry(
        &self,
        session_id: &str,
        entry_id: &str,
    ) -> Result<Option<SessionEntry>, StorageError>;
    async fn get_meta(&self, session_id: &str) -> Result<SessionMeta, StorageError>;
    async fn update_meta(&self, session_id: &str, meta: SessionMeta) -> Result<(), StorageError>;
    async fn delete_session(&self, session_id: &str) -> Result<(), StorageError>;
    async fn list_sessions(&self, options: ListOptions) -> Result<Vec<String>, StorageError>;
    async fn find_sessions_with_resource(
        &self,
        resource_locator: &str,
    ) -> Result<Vec<String>, StorageError>;
    async fn get_stats(&self, session_id: &str) -> Result<SessionStats, StorageError>;
}

pub trait EventSubscriber: Send + Sync {
    fn poll_event(&mut self) -> Option<SessionEvent>;
    fn has_pending(&self) -> bool;
    fn pending_count(&self) -> usize;
}

#[async_trait]
pub trait EventBus: Send + Sync {
    async fn publish(&self, event: SessionEvent) -> Result<usize, EventError>;
    fn subscribe(&self, config: SubscriptionConfig)
        -> Result<Box<dyn EventSubscriber>, EventError>;
    fn unsubscribe(&self, subscriber: &dyn EventSubscriber) -> Result<(), EventError>;
    fn subscriber_count(&self) -> usize;
    fn stats(&self) -> EventBusStats;
}

#[async_trait]
pub trait SessionManager: Send + Sync {
    async fn create_session(&self, session_id: Option<String>) -> Result<String, ManagerError>;
    async fn spawn_session(
        &self,
        parent_session_id: &str,
        branch_entry_id: &str,
    ) -> Result<String, ManagerError>;
    async fn delete_session(&self, session_id: &str) -> Result<(), ManagerError>;
    async fn add_user_message(
        &self,
        session_id: &str,
        parent_id: Option<String>,
        content: String,
    ) -> Result<String, ManagerError>;
    async fn add_user_message_with_resources(
        &self,
        session_id: &str,
        parent_id: Option<String>,
        content: String,
        resources: Vec<ResourceUri>,
    ) -> Result<String, ManagerError>;
    async fn add_assistant_response(
        &self,
        session_id: &str,
        parent_id: String,
        content: Vec<ContentPart>,
        llm_metadata: LlmMetadata,
    ) -> Result<String, ManagerError>;
    async fn add_tool_result(
        &self,
        session_id: &str,
        parent_id: String,
        tool_call_id: String,
        tool_name: String,
        result: Vec<ContentPart>,
        is_error: bool,
    ) -> Result<String, ManagerError>;
    async fn get_effective_context(
        &self,
        session_id: &str,
    ) -> Result<Vec<SessionEntry>, ManagerError>;
    async fn get_entries_in_range(
        &self,
        session_id: &str,
        options: QueryOptions,
    ) -> Result<Vec<SessionEntry>, ManagerError>;
    async fn compact_session(
        &self,
        session_id: &str,
        summary: String,
        first_kept_entry_id: String,
    ) -> Result<String, ManagerError>;
    async fn check_and_auto_compact(
        &self,
        session_id: &str,
    ) -> Result<Option<String>, ManagerError>;
    fn subscribe_events(
        &self,
        config: Option<SubscriptionConfig>,
    ) -> Result<Box<dyn EventSubscriber>, ManagerError>;
    async fn get_session_meta(&self, session_id: &str) -> Result<SessionMeta, ManagerError>;
    async fn get_session_stats(&self, session_id: &str) -> Result<SessionStats, ManagerError>;
    async fn list_sessions(&self, options: ListOptions) -> Result<Vec<String>, ManagerError>;
    async fn find_sessions_with_resource(
        &self,
        resource_locator: &str,
    ) -> Result<Vec<String>, ManagerError>;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Copy)]
pub enum SessionStatus {
    Active,
    Completed,
    Failed,
    Archived,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Copy)]
pub enum SessionMessageRole {
    User,
    Assistant,
    System,
    ToolCall,
    ToolResult,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Copy)]
pub enum SessionMessageStatus {
    Pending,
    Completed,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SessionMetadata {
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SessionUsageCost {
    pub amount: f64,
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct SessionUsage {
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
    pub total_tokens: Option<u32>,
    pub cost: Option<SessionUsageCost>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionMessage {
    pub id: String,
    pub role: SessionMessageRole,
    pub content: String,
    pub call_id: Option<String>,
    pub name: Option<String>,
    pub status: SessionMessageStatus,
    pub created_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
    pub usage: Option<SessionUsage>,
    pub metadata: SessionMetadata,
}

impl SessionMessage {
    pub fn new(
        id: impl Into<String>,
        role: SessionMessageRole,
        content: impl Into<String>,
    ) -> Self {
        let timestamp = Utc::now();
        Self {
            id: id.into(),
            role,
            content: content.into(),
            call_id: None,
            name: None,
            status: SessionMessageStatus::Completed,
            created_at: timestamp,
            completed_at: Some(timestamp),
            usage: None,
            metadata: SessionMetadata::default(),
        }
    }

    pub fn with_call(mut self, call_id: Option<String>, name: Option<String>) -> Self {
        self.call_id = call_id;
        self.name = name;
        self
    }

    pub fn with_status(mut self, status: SessionMessageStatus) -> Self {
        self.status = status;
        self.completed_at = if status == SessionMessageStatus::Pending {
            None
        } else {
            Some(Utc::now())
        };
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Session {
    pub id: SessionId,
    pub title: Option<String>,
    pub status: SessionStatus,
    #[serde(default)]
    pub messages: Vec<SessionMessage>,
    #[serde(default)]
    pub metadata: SessionMetadata,
}

impl Session {
    pub fn resolved_messages(&self) -> Vec<SessionMessage> {
        let mut messages = self.messages.clone();
        messages.sort_by_key(|message| message.created_at);
        messages
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionPromptOptions {
    pub include_tool_messages: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionQuery {
    pub status: Option<SessionStatus>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionSummary {
    pub id: SessionId,
    pub title: Option<String>,
    pub status: SessionStatus,
    pub message_count: usize,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SessionSnapshot {
    pub session: Session,
    pub entries: Vec<SessionEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEntryKind {
    Message,
    Stop,
    Compaction,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CreateSessionRequest {
    pub session_id: Option<SessionId>,
    pub title: Option<String>,
    pub metadata: SessionMetadata,
}

impl CreateSessionRequest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_session_id(mut self, session_id: impl Into<SessionId>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

impl Default for CreateSessionRequest {
    fn default() -> Self {
        Self {
            session_id: None,
            title: None,
            metadata: SessionMetadata::default(),
        }
    }
}

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("session not found: {0}")]
    NotFound(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("io error: {0}")]
    Io(String),
    #[error("serialization error: {0}")]
    Serialization(String),
    #[error("database error: {0}")]
    Database(String),
    #[error("invalid session state: {0}")]
    InvalidState(String),
    #[error("id generation error: {0}")]
    IdGeneration(#[from] IdGenerationError),
}

impl From<StorageError> for SessionError {
    fn from(value: StorageError) -> Self {
        match value {
            StorageError::NotFound(session_id) => Self::NotFound(session_id),
            other => Self::Storage(other.to_string()),
        }
    }
}

pub trait SessionStore: Send + Sync {
    fn create_session(&self, request: CreateSessionRequest) -> Result<Session, SessionError>;
    fn get_session(&self, session_id: &SessionId) -> Result<Option<Session>, SessionError>;
    fn save_session(&self, session: Session) -> Result<(), SessionError>;
    fn delete_session(&self, session_id: &SessionId) -> Result<(), SessionError>;
    fn list_sessions(&self, query: SessionQuery) -> Result<Vec<SessionSummary>, SessionError>;
}

#[derive(Clone)]
pub struct AgentSession {
    storage: Arc<dyn SessionStorage>,
    session_id: SessionId,
    id_generator: Arc<dyn IdGenerator + Send + Sync>,
}

impl Debug for AgentSession {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentSession")
            .field("session_id", &self.session_id)
            .finish_non_exhaustive()
    }
}

impl AgentSession {
    pub fn new<S>(
        storage: Arc<S>,
        session_id: SessionId,
        id_generator: Arc<dyn IdGenerator + Send + Sync>,
    ) -> Self
    where
        S: SessionStorage + 'static,
    {
        Self {
            storage,
            session_id,
            id_generator,
        }
    }

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    #[allow(deprecated)]
    #[deprecated(note = "use load_chat_history() to preserve tool_calls and tool results")]
    pub fn load_history(&self) -> Result<Vec<SessionDialogueTurn>, SessionError> {
        let entries = block_on(
            self.storage
                .get_entries(self.session_id.as_str(), QueryOptions::default()),
        )?;

        let mut history = Vec::new();
        let mut current_user: Option<String> = None;

        for entry in entries {
            let SessionEntry::Message(message) = entry else {
                continue;
            };

            let Some(text) = plain_text_content(&message.message.content) else {
                continue;
            };

            match message.message.role {
                MessageRole::User => current_user = Some(text),
                MessageRole::Assistant if is_assistant_text_message(&message.message) => {
                    if let Some(user) = current_user.take() {
                        history.push(SessionDialogueTurn {
                            user,
                            assistant: text,
                        });
                    }
                }
                MessageRole::Assistant | MessageRole::System | MessageRole::ToolResult => {}
            }
        }

        Ok(history)
    }

    /// Rebuild prior dialogue as provider-native chat messages, preserving
    /// assistant `tool_calls` and `role: tool` results for future model turns.
    pub fn load_chat_history(&self) -> Result<Vec<ChatMessage>, SessionError> {
        let entries = block_on(
            self.storage
                .get_entries(self.session_id.as_str(), QueryOptions::default()),
        )?;

        Ok(build_chat_history_from_entries(&entries))
    }

    pub fn prepare_chat_history(
        &self,
        latest_input: &str,
        context_window: Option<u32>,
    ) -> Result<Vec<ChatMessage>, SessionError> {
        let entries = block_on(
            self.storage
                .get_entries(self.session_id.as_str(), QueryOptions::default()),
        )?;
        let (previous_compaction, effective_message_entries) = effective_message_entries(&entries);
        let effective_messages = effective_message_entries
            .iter()
            .filter_map(|entry| message_content_to_chat_message(&entry.message))
            .collect::<Vec<_>>();
        let trim_start = trim_start_index(
            &effective_messages,
            available_history_tokens(context_window, latest_input),
        );

        let active_compaction = if trim_start > 0 {
            let dropped_entries = &effective_message_entries[..trim_start];
            let kept_entries = &effective_message_entries[trim_start..];
            if let Some(first_kept_entry) = kept_entries.first() {
                let first_kept_entry_id = first_kept_entry.id.clone();
                let should_write_compaction = previous_compaction
                    .as_ref()
                    .map(|entry| entry.first_kept_entry_id != first_kept_entry_id)
                    .unwrap_or(true);

                if should_write_compaction {
                    let summary = summarize_compaction(previous_compaction.as_ref(), dropped_entries);
                    let compaction_entry = self.append_compaction_entry(
                        summary,
                        first_kept_entry_id,
                        total_message_tokens(dropped_entries),
                        CompactionDetails {
                            read_files: Vec::new(),
                            modified_files: Vec::new(),
                            extension: None,
                        },
                        true,
                    )?;
                    Some(compaction_entry)
                } else {
                    previous_compaction
                }
            } else {
                previous_compaction
            }
        } else {
            previous_compaction
        };

        let trimmed_messages = effective_messages
            .into_iter()
            .skip(trim_start)
            .collect::<Vec<_>>();

        Ok(compaction_summary_message(active_compaction.as_ref())
            .into_iter()
            .chain(trimmed_messages)
            .collect())
    }

    pub fn clear_messages(&self) -> Result<(), SessionError> {
        let mut meta = block_on(self.storage.get_meta(self.session_id.as_str()))?;
        block_on(self.storage.delete_session(self.session_id.as_str()))?;
        meta.entry_count = 0;
        meta.total_tokens = 0;
        meta.updated_at = Utc::now();
        block_on(self.storage.create_session(meta))?;
        Ok(())
    }

    pub fn start_run(&self, user_input: &str) -> Result<AgentSessionRun, SessionError> {
        let run_id = self.id_generator.generate_id()?;
        let parent_id = latest_entry_id(self.storage.as_ref(), self.session_id.as_str())?;
        let user_message_id = self.append_message_entry(
            MessageRole::User,
            Some(user_input.to_string()),
            vec![ContentPart::Text {
                text: user_input.to_string(),
                format: Some(TextFormat::Plain),
            }],
            None,
            parent_id,
        )?;

        Ok(AgentSessionRun {
            storage: self.storage.clone(),
            session_id: self.session_id.clone(),
            run_id,
            id_generator: self.id_generator.clone(),
            last_entry_id: Arc::new(std::sync::Mutex::new(Some(user_message_id))),
        })
    }

    fn append_compaction_entry(
        &self,
        summary: String,
        first_kept_entry_id: String,
        tokens_before: u32,
        details: CompactionDetails,
        from_hook: bool,
    ) -> Result<CompactionEntry, SessionError> {
        let entry = CompactionEntry {
            id: self.id_generator.generate_id()?,
            parent_id: latest_entry_id(self.storage.as_ref(), self.session_id.as_str())?,
            timestamp: Utc::now(),
            summary,
            first_kept_entry_id,
            tokens_before,
            details,
            from_hook,
        };
        block_on(
            self.storage
                .append_entry(self.session_id.as_str(), SessionEntry::Compaction(entry.clone())),
        )?;
        Ok(entry)
    }

    fn append_message_entry(
        &self,
        role: MessageRole,
        text_content: Option<String>,
        content: Vec<ContentPart>,
        tool_metadata: Option<ToolMetadata>,
        parent_id: Option<String>,
    ) -> Result<String, SessionError> {
        let entry_id = self.id_generator.generate_id()?;
        let entry = SessionEntry::Message(MessageEntry {
            id: entry_id.clone(),
            parent_id,
            timestamp: Utc::now(),
            message: MessageContent {
                role,
                content: if content.is_empty() {
                    text_content
                        .map(|text| {
                            vec![ContentPart::Text {
                                text,
                                format: Some(TextFormat::Plain),
                            }]
                        })
                        .unwrap_or_default()
                } else {
                    content
                },
                timestamp: Some(Utc::now().timestamp_millis()),
                llm_metadata: None,
                tool_metadata,
            },
        });
        block_on(self.storage.append_entry(self.session_id.as_str(), entry))?;
        Ok(entry_id)
    }
}

#[derive(Clone)]
pub struct AgentSessionRun {
    storage: Arc<dyn SessionStorage>,
    session_id: SessionId,
    run_id: String,
    id_generator: Arc<dyn IdGenerator + Send + Sync>,
    last_entry_id: Arc<std::sync::Mutex<Option<String>>>,
}

impl Debug for AgentSessionRun {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentSessionRun")
            .field("session_id", &self.session_id)
            .field("run_id", &self.run_id)
            .finish_non_exhaustive()
    }
}

impl AgentSessionRun {
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    pub fn append_stop_tool_call(
        &self,
        step: usize,
        tools: Vec<StopToolRef>,
        usage: Option<TokenUsage>,
        stop_reason: Option<String>,
    ) -> Result<(), SessionError> {
        self.append_stop(StopEntry {
            id: self.id_generator.generate_id()?,
            parent_id: self.last_entry_id.lock().unwrap().clone(),
            timestamp: Utc::now(),
            run_id: self.run_id.clone(),
            step,
            stop_type: StopType::ToolCall,
            stop_reason,
            usage,
            tools,
            error_message: None,
            extension: None,
        })
    }

    pub fn append_stop_finish(
        &self,
        step: usize,
        usage: Option<TokenUsage>,
        stop_reason: Option<String>,
    ) -> Result<(), SessionError> {
        self.append_stop(StopEntry {
            id: self.id_generator.generate_id()?,
            parent_id: self.last_entry_id.lock().unwrap().clone(),
            timestamp: Utc::now(),
            run_id: self.run_id.clone(),
            step,
            stop_type: StopType::Finish,
            stop_reason,
            usage,
            tools: Vec::new(),
            error_message: None,
            extension: None,
        })
    }

    pub fn append_stop_error(
        &self,
        step: usize,
        error_message: String,
        usage: Option<TokenUsage>,
        stop_reason: Option<String>,
    ) -> Result<(), SessionError> {
        self.append_stop(StopEntry {
            id: self.id_generator.generate_id()?,
            parent_id: self.last_entry_id.lock().unwrap().clone(),
            timestamp: Utc::now(),
            run_id: self.run_id.clone(),
            step,
            stop_type: StopType::Error,
            stop_reason,
            usage,
            tools: Vec::new(),
            error_message: Some(error_message),
            extension: None,
        })
    }

    pub fn append_tool_call(
        &self,
        input: String,
        call_id: Option<String>,
        tool_name: Option<String>,
    ) -> Result<(), SessionError> {
        let arguments =
            serde_json::from_str::<Value>(&input).unwrap_or_else(|_| Value::String(input));
        let tool_name = tool_name.unwrap_or_else(|| "unknown".to_string());
        let parent_id = self.last_entry_id.lock().unwrap().clone();
        let entry_id = self.append_entry(SessionEntry::Message(MessageEntry {
            id: self.id_generator.generate_id()?,
            parent_id,
            timestamp: Utc::now(),
            message: MessageContent {
                role: MessageRole::Assistant,
                content: vec![ContentPart::ToolCall {
                    call_id: call_id.clone().unwrap_or_else(|| self.run_id.clone()),
                    tool_name: tool_name.clone(),
                    arguments,
                }],
                timestamp: Some(Utc::now().timestamp_millis()),
                llm_metadata: None,
                tool_metadata: Some(ToolMetadata {
                    tool_call_id: call_id,
                    tool_name: Some(tool_name),
                    is_error: None,
                }),
            },
        }))?;
        *self.last_entry_id.lock().unwrap() = Some(entry_id);
        Ok(())
    }

    pub fn append_tool_result(
        &self,
        output: String,
        call_id: Option<String>,
        tool_name: Option<String>,
        is_error: bool,
    ) -> Result<(), SessionError> {
        let parent_id = self.last_entry_id.lock().unwrap().clone();
        let entry_id = self.append_entry(SessionEntry::Message(MessageEntry {
            id: self.id_generator.generate_id()?,
            parent_id,
            timestamp: Utc::now(),
            message: MessageContent {
                role: MessageRole::ToolResult,
                content: vec![ContentPart::Text {
                    text: output,
                    format: Some(TextFormat::Plain),
                }],
                timestamp: Some(Utc::now().timestamp_millis()),
                llm_metadata: None,
                tool_metadata: Some(ToolMetadata {
                    tool_call_id: call_id,
                    tool_name,
                    is_error: Some(is_error),
                }),
            },
        }))?;
        *self.last_entry_id.lock().unwrap() = Some(entry_id);
        Ok(())
    }

    pub fn append_assistant(
        &self,
        answer: String,
        llm_metadata: Option<LlmMetadata>,
    ) -> Result<(), SessionError> {
        let parent_id = self.last_entry_id.lock().unwrap().clone();
        let entry_id = self.append_entry(SessionEntry::Message(MessageEntry {
            id: self.id_generator.generate_id()?,
            parent_id,
            timestamp: Utc::now(),
            message: MessageContent {
                role: MessageRole::Assistant,
                content: vec![ContentPart::Text {
                    text: answer,
                    format: Some(TextFormat::Plain),
                }],
                timestamp: Some(Utc::now().timestamp_millis()),
                llm_metadata,
                tool_metadata: None,
            },
        }))?;
        *self.last_entry_id.lock().unwrap() = Some(entry_id);
        Ok(())
    }

    pub fn mark_completed(&self) -> Result<(), SessionError> {
        Ok(())
    }

    pub fn mark_failed(&self) -> Result<(), SessionError> {
        Ok(())
    }

    fn append_stop(&self, entry: StopEntry) -> Result<(), SessionError> {
        let entry_id = self.append_entry(SessionEntry::Stop(entry))?;
        *self.last_entry_id.lock().unwrap() = Some(entry_id);
        Ok(())
    }

    fn append_entry(&self, entry: SessionEntry) -> Result<String, SessionError> {
        let entry_id = entry.id().to_string();
        block_on(self.storage.append_entry(self.session_id.as_str(), entry))?;
        Ok(entry_id)
    }
}

#[deprecated(note = "use provider::ChatMessage history reconstructed by AgentSession::load_chat_history")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionDialogueTurn {
    pub user: String,
    pub assistant: String,
}

impl SessionSummary {
    pub fn from_session(session: &Session) -> Self {
        let updated_at = session
            .resolved_messages()
            .last()
            .map(|message| message.completed_at.unwrap_or(message.created_at))
            .unwrap_or_else(Utc::now);

        Self {
            id: session.id.clone(),
            title: session.title.clone(),
            status: session.status.clone(),
            message_count: session.messages.len(),
            updated_at,
        }
    }
}

fn latest_entry_id(
    storage: &dyn SessionStorage,
    session_id: &str,
) -> Result<Option<String>, SessionError> {
    Ok(
        block_on(storage.get_entries(session_id, QueryOptions::default()))?
            .last()
            .map(|entry| entry.id().to_string()),
    )
}

fn build_chat_history_from_entries(entries: &[SessionEntry]) -> Vec<ChatMessage> {
    let (compaction, message_entries) = effective_message_entries(entries);
    compaction_summary_message(compaction.as_ref())
        .into_iter()
        .chain(
            message_entries
                .into_iter()
                .filter_map(|entry| message_content_to_chat_message(&entry.message)),
        )
        .collect()
}

fn effective_message_entries<'a>(
    entries: &'a [SessionEntry],
) -> (Option<CompactionEntry>, Vec<&'a MessageEntry>) {
    let last_compaction = entries.iter().rev().find_map(|entry| match entry {
        SessionEntry::Compaction(entry) => Some(entry.clone()),
        _ => None,
    });

    let Some(compaction) = last_compaction else {
        return (
            None,
            entries
                .iter()
                .filter_map(|entry| match entry {
                    SessionEntry::Message(message) => Some(message),
                    _ => None,
                })
                .collect(),
        );
    };

    let start_index = entries
        .iter()
        .position(|entry| entry.id() == compaction.first_kept_entry_id)
        .unwrap_or(0);
    let filtered = entries[start_index..]
        .iter()
        .filter_map(|entry| match entry {
            SessionEntry::Message(message) => Some(message),
            _ => None,
        })
        .collect::<Vec<_>>();
    (Some(compaction), filtered)
}

fn compaction_summary_message(compaction: Option<&CompactionEntry>) -> Option<ChatMessage> {
    compaction.map(|entry| {
        ChatMessage::system(ChatMessageContent::text(format!(
            "Compaction summary:\n{}",
            entry.summary
        )))
    })
}

fn session_entry_to_chat_message(entry: &SessionEntry) -> Option<ChatMessage> {
    let SessionEntry::Message(message) = entry else {
        return None;
    };

    message_content_to_chat_message(&message.message)
}

fn message_content_to_chat_message(message: &MessageContent) -> Option<ChatMessage> {
    match message.role {
        MessageRole::User => {
            content_parts_to_chat_message_content(&message.content).map(ChatMessage::user)
        }
        MessageRole::System => {
            content_parts_to_chat_message_content(&message.content).map(ChatMessage::system)
        }
        MessageRole::Assistant => {
            let tool_calls = tool_calls_from_content(&message.content);
            let content = content_parts_to_chat_message_content(&message.content);

            if tool_calls.is_empty() {
                content.map(ChatMessage::assistant)
            } else {
                Some(ChatMessage::assistant_tool_use(content, tool_calls))
            }
        }
        MessageRole::ToolResult => {
            let tool_call_id = message.tool_metadata.as_ref()?.tool_call_id.clone()?;
            let content = content_parts_to_chat_message_content(&message.content)?;
            Some(ChatMessage::tool_result(tool_call_id, content))
        }
    }
}

fn content_parts_to_chat_message_content(parts: &[ContentPart]) -> Option<ChatMessageContent> {
    let converted = parts
        .iter()
        .flat_map(content_part_to_chat_parts)
        .collect::<Vec<_>>();

    if converted.is_empty() {
        None
    } else {
        Some(ChatMessageContent::parts(converted))
    }
}

fn content_part_to_chat_parts(part: &ContentPart) -> Vec<ChatContentPart> {
    match part {
        ContentPart::Text { text, .. } => vec![ChatContentPart::text(text.clone())],
        ContentPart::ToolCall { .. } => Vec::new(),
        ContentPart::Image { media, alt_text } => {
            let mut parts = Vec::new();
            if let Some(text) = alt_text.as_ref().filter(|value| !value.trim().is_empty()) {
                parts.push(ChatContentPart::text(text.clone()));
            }
            if let Some(url) = image_url_from_media(media) {
                parts.push(ChatContentPart::ImageUrl {
                    image_url: ChatImageUrl::new(url),
                });
            } else if let Some(summary) = describe_media("image", media, alt_text.as_deref()) {
                parts.push(ChatContentPart::text(summary));
            }
            parts
        }
        ContentPart::File { media, description } => describe_media("file", media, description.as_deref())
            .map(ChatContentPart::text)
            .into_iter()
            .collect(),
        ContentPart::Audio { media, description } => {
            if let Some(input_audio) = audio_from_media(media) {
                let mut parts = Vec::new();
                if let Some(text) = description.as_ref().filter(|value| !value.trim().is_empty()) {
                    parts.push(ChatContentPart::text(text.clone()));
                }
                parts.push(ChatContentPart::InputAudio { input_audio });
                parts
            } else {
                describe_media("audio", media, description.as_deref())
                    .map(ChatContentPart::text)
                    .into_iter()
                    .collect()
            }
        }
        ContentPart::Video { media, description } => describe_media("video", media, description.as_deref())
            .map(ChatContentPart::text)
            .into_iter()
            .collect(),
    }
}

fn tool_calls_from_content(parts: &[ContentPart]) -> Vec<ChatAssistantToolCall> {
    parts.iter()
        .filter_map(|part| match part {
            ContentPart::ToolCall {
                call_id,
                tool_name,
                arguments,
            } => Some(ChatAssistantToolCall {
                id: call_id.clone(),
                call_type: String::from("function"),
                function: ChatAssistantToolFunctionBody {
                    name: tool_name.clone(),
                    arguments: arguments.to_string(),
                },
            }),
            _ => None,
        })
        .collect()
}

fn image_url_from_media(media: &MediaType) -> Option<String> {
    match media {
        MediaType::Image { resource, .. }
            if matches!(resource.protocol_id.as_str(), "http" | "https") =>
        {
            Some(resource.locator.clone())
        }
        _ => None,
    }
}

fn audio_from_media(media: &MediaType) -> Option<ChatInputAudio> {
    match media {
        MediaType::Audio { resource, .. }
            if matches!(resource.protocol_id.as_str(), "base64" | "data") =>
        {
            let format = resource
                .mime_type
                .as_deref()
                .and_then(|mime| mime.rsplit('/').next())
                .unwrap_or("wav");
            Some(ChatInputAudio::new(resource.locator.clone(), format))
        }
        _ => None,
    }
}

fn describe_media(kind: &str, media: &MediaType, description: Option<&str>) -> Option<String> {
    description
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| media_locator(media).map(|locator| format!("{kind}: {locator}")))
}

fn media_locator(media: &MediaType) -> Option<String> {
    match media {
        MediaType::Image { resource, .. }
        | MediaType::Document { resource, .. }
        | MediaType::Audio { resource, .. }
        | MediaType::Video { resource, .. } => Some(resource.locator.clone()),
    }
}

fn plain_text_content(parts: &[ContentPart]) -> Option<String> {
    let text = parts
        .iter()
        .filter_map(|part| match part {
            ContentPart::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");

    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn summarize_compaction(
    previous_compaction: Option<&CompactionEntry>,
    dropped_entries: &[&MessageEntry],
) -> String {
    let mut lines = Vec::new();
    if let Some(previous) = previous_compaction {
        lines.push(previous.summary.trim().to_string());
    }
    for entry in dropped_entries {
        let label = match entry.message.role {
            MessageRole::User => "user",
            MessageRole::Assistant => {
                if tool_calls_from_content(&entry.message.content).is_empty() {
                    "assistant"
                } else {
                    "assistant_tool_call"
                }
            }
            MessageRole::System => "system",
            MessageRole::ToolResult => "tool_result",
        };
        let preview = plain_text_content(&entry.message.content)
            .or_else(|| {
                entry.message.content.iter().find_map(|part| match part {
                    ContentPart::ToolCall {
                        tool_name,
                        arguments,
                        ..
                    } => Some(format!("tool call {tool_name} with args {arguments}")),
                    _ => None,
                })
            })
            .unwrap_or_else(|| String::from("<non-text content>"));
        lines.push(format!("- {label}: {}", truncate_for_summary(&preview, 240)));
    }

    truncate_for_summary(&lines.join("\n"), 2_000)
}

fn truncate_for_summary(text: &str, max_chars: usize) -> String {
    let mut truncated = text.chars().take(max_chars).collect::<String>();
    if text.chars().count() > max_chars {
        truncated.push_str("...");
    }
    truncated
}

fn available_history_tokens(context_window: Option<u32>, latest_input: &str) -> Option<usize> {
    context_window.map(|context_window| {
        let context_window = context_window as usize;
        let latest_input_tokens = estimate_token_count(latest_input);
        context_window.saturating_sub(latest_input_tokens.saturating_add(1_024))
    })
}

fn trim_start_index(history: &[ChatMessage], available_tokens: Option<usize>) -> usize {
    let Some(mut remaining_tokens) = available_tokens else {
        return 0;
    };

    let mut start_index = history.len();
    while start_index > 0 {
        let message = &history[start_index - 1];
        let message_tokens = estimate_chat_message_tokens(message);
        if message_tokens > remaining_tokens {
            break;
        }
        remaining_tokens = remaining_tokens.saturating_sub(message_tokens);
        start_index -= 1;
    }
    start_index
}

fn total_message_tokens(entries: &[&MessageEntry]) -> u32 {
    entries
        .iter()
        .filter_map(|entry| message_content_to_chat_message(&entry.message))
        .map(|message| estimate_chat_message_tokens(&message) as u32)
        .sum()
}

fn estimate_chat_message_tokens(message: &ChatMessage) -> usize {
    let content_tokens = message
        .content_text()
        .map(|text| estimate_token_count(&text))
        .unwrap_or(0);
    let tool_call_tokens = message
        .tool_calls
        .as_ref()
        .map(|calls| {
            calls.iter().fold(0usize, |total, call| {
                total
                    .saturating_add(estimate_token_count(&call.function.name))
                    .saturating_add(estimate_token_count(&call.function.arguments))
            })
        })
        .unwrap_or(0);

    content_tokens
        .saturating_add(tool_call_tokens)
        .saturating_add(
            message
                .tool_call_id
                .as_ref()
                .map(|id| estimate_token_count(id))
                .unwrap_or(0),
        )
}

fn estimate_token_count(text: &str) -> usize {
    let chars = text.chars().count();
    chars.max(1).div_ceil(4)
}

fn is_assistant_text_message(message: &MessageContent) -> bool {
    message
        .content
        .iter()
        .any(|part| matches!(part, ContentPart::Text { .. }))
        && !message
            .content
            .iter()
            .any(|part| matches!(part, ContentPart::ToolCall { .. }))
}
