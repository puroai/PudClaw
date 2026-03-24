# Agent Session 管理工具设计文档

| 文档版本 | 日期 | 作者 | 状态 |
| :--- | :--- | :--- | :--- |
| v3.0 | 2024-05-20 | System Architect | 已批准 |

## 1. 概述 (Overview)

### 1.1 设计原则
本设计遵循 **依赖倒置原则 (Dependency Inversion Principle)** 和 **接口隔离原则 (Interface Segregation Principle)**：
- **高层模块**（会话管理业务逻辑）不依赖**低层模块**（资源存储、协议解析），二者都依赖**抽象接口**
- **抽象**不依赖**细节**，**细节**依赖**抽象**
- 技术文档仅定义 **DTO（数据传输对象）** 和 **接口契约**，不涉及具体实现逻辑

### 1.2 核心抽象层级

```mermaid
graph TD
    subgraph "Application Layer (业务层)"
    SM[SessionManager]
    end
    
    subgraph "Domain Interfaces (领域接口)"
    SI[SessionStorage Trait]
    RI[ResourceManager Trait]
    PI[ResourceProtocol Trait]
    EI[EventBus Trait]
    end
    
    subgraph "DTOs (数据对象)"
    SE[SessionEntry]
    MC[MessageContent]
    CP[ContentPart]
    RU[ResourceUri]
    MT[MediaType]
    end
    
    subgraph "Infrastructure (实现层 - 外部)"
    Impl1[FileProtocol Impl]
    Impl2[OssProtocol Impl]
    Impl3[JsonlStorage Impl]
    Impl4[TokioEventBus Impl]
    end
    
    SM -->|depends on| SI
    SM -->|depends on| RI
    SM -->|depends on| EI
    SI -->|uses| SE
    RI -->|uses| RU
    RI -->|depends on| PI
    PI -.->|implemented by| Impl1
    PI -.->|implemented by| Impl2
    SI -.->|implemented by| Impl3
    EI -.->|implemented by| Impl4
    
    style SM fill:#f9f,stroke:#333
    style SI fill:#bbf,stroke:#333
    style RI fill:#bbf,stroke:#333
    style PI fill:#bbf,stroke:#333
    style SE fill:#dfd,stroke:#333
    style RU fill:#dfd,stroke:#333
```

---

## 2. 数据对象定义 (DTOs)

### 2.1 资源标识对象 (ResourceUri DTO)

```rust
use serde::{Deserialize, Serialize};
use chrono::{DateTime, Utc};

/// 资源 URI 数据传输对象
/// 仅包含数据，不包含协议解析或访问逻辑
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct ResourceUri {
    /// 协议标识符 (如 "file", "oss", "https", "data")
    pub protocol_id: String,
    
    /// 协议特定的资源定位字符串
    /// 格式由具体协议实现定义，此处仅透传
    pub locator: String,
    
    /// 可选：MIME 类型提示
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    
    /// 可选：资源大小（字节）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    
    /// 可选：人类可读的资源名称
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    
    /// 可选：资源元数据扩展字段
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

impl ResourceUri {
    /// 构造方法：仅组装数据，不执行任何协议相关操作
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
    
    /// 设置 MIME 类型（链式调用）
    pub fn with_mime_type(mut self, mime_type: impl Into<String>) -> Self {
        self.mime_type = Some(mime_type.into());
        self
    }
    
    /// 设置显示名称（链式调用）
    pub fn with_display_name(mut self, name: impl Into<String>) -> Self {
        self.display_name = Some(name.into());
        self
    }
}
```

### 2.2 媒体类型枚举 (MediaType DTO)

```rust
/// 媒体内容类型定义（纯数据）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "media_type", rename_all = "lowercase")]
pub enum MediaType {
    /// 图片类型
    Image {
        resource: ResourceUri,
        #[serde(skip_serializing_if = "Option::is_none")]
        dimensions: Option<ImageDimensions>,
        #[serde(skip_serializing_if = "Option::is_none")]
        thumbnail: Option<ResourceUri>,
    },
    
    /// 文档/文件类型
    Document {
        resource: ResourceUri,
        #[serde(skip_serializing_if = "Option::is_none")]
        preview_text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        page_count: Option<u32>,
    },
    
    /// 音频类型
    Audio {
        resource: ResourceUri,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_seconds: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        transcript: Option<String>,
    },
    
    /// 视频类型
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

/// 图片尺寸 DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageDimensions {
    pub width: u32,
    pub height: u32,
}
```

### 2.3 内容片段 (ContentPart DTO)

```rust
/// 消息内容片段：支持多模态
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ContentPart {
    /// 文本内容
    Text {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        format: Option<TextFormat>,
    },
    
    /// 工具调用指令
    #[serde(rename = "toolCall")]
    ToolCall {
        call_id: String,
        tool_name: String,
        arguments: serde_json::Value,
    },
    
    /// 图片内容
    Image {
        media: MediaType,
        #[serde(skip_serializing_if = "Option::is_none")]
        alt_text: Option<String>,
    },
    
    /// 文件内容
    File {
        media: MediaType,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    
    /// 音频内容
    Audio {
        media: MediaType,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    
    /// 视频内容
    Video {
        media: MediaType,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
}

/// 文本格式枚举
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextFormat {
    Plain,
    Markdown,
    Code { language: Option<String> },
}
```

### 2.4 消息内容 (MessageContent DTO)

```rust
/// 消息角色枚举
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    User,
    Assistant,
    System,
    #[serde(rename = "toolResult")]
    ToolResult,
}

/// 消息内容负载
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageContent {
    pub role: MessageRole,
    pub content: Vec<ContentPart>,
    
    /// 可选：消息级时间戳
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
    
    /// 可选：LLM 提供商信息（仅 assistant 消息）
    #[serde(flatten)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub llm_metadata: Option<LlmMetadata>,
    
    /// 可选：工具调用相关字段（仅 toolResult 消息）
    #[serde(flatten)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_metadata: Option<ToolMetadata>,
}

/// LLM 元数据 DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMetadata {
    pub api: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub usage: Option<TokenUsage>,
    pub stop_reason: Option<String>,
}

/// Token 使用统计 DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub total_tokens: u32,
    pub cache_read_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
    pub cost: Option<CostDetails>,
}

/// 成本详情 DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostDetails {
    pub input_cost: f64,
    pub output_cost: f64,
    pub total_cost: f64,
    pub currency: Option<String>,
}

/// 工具元数据 DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolMetadata {
    pub tool_call_id: Option<String>,
    pub tool_name: Option<String>,
    pub is_error: Option<bool>,
}
```

### 2.5 会话条目 (SessionEntry DTO)

```rust
/// 会话条目：顶层多态类型
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum SessionEntry {
    #[serde(rename = "message")]
    Message(MessageEntry),
    
    #[serde(rename = "compaction")]
    Compaction(CompactionEntry),
}

/// 消息条目数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageEntry {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub timestamp: DateTime<Utc>,
    pub message: MessageContent,
}

/// 压缩条目数据
#[derive(Debug, Clone, Serialize, Deserialize)]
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

/// 压缩详情 DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactionDetails {
    #[serde(default)]
    pub read_files: Vec<String>,
    #[serde(default)]
    pub modified_files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<serde_json::Value>,
}
```

### 2.6 会话元数据 (SessionMeta DTO)

```rust
/// 会话元数据
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionMeta {
    pub session_id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub entry_count: usize,
    pub total_tokens: u64,
    
    /// 树形会话支持：父会话引用
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    
    /// 树形会话支持：分支点条目 ID
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_entry_id: Option<String>,
    
    /// 会话引用的资源 URI 列表（用于资源生命周期管理）
    #[serde(default)]
    pub referenced_resources: Vec<String>,
    
    /// 扩展字段
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<serde_json::Value>,
}
```

### 2.7 事件对象 (Event DTOs)

```rust
/// 会话事件枚举（用于事件总线）
#[derive(Debug, Clone)]
pub enum SessionEvent {
    SessionCreated(SessionCreatedEvent),
    EntryAppended(EntryAppendedEvent),
    ResourceAttached(ResourceAttachedEvent),
    SessionCompacted(SessionCompactedEvent),
    SessionDeleted(SessionDeletedEvent),
}

/// 会话创建事件
#[derive(Debug, Clone)]
pub struct SessionCreatedEvent {
    pub session_id: String,
    pub is_spawned: bool,
    pub parent_session_id: Option<String>,
    pub branch_entry_id: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// 条目追加事件
#[derive(Debug, Clone)]
pub struct EntryAppendedEvent {
    pub session_id: String,
    pub entry_id: String,
    pub entry_type: EntryType,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub enum EntryType {
    Message { role: MessageRole },
    Compaction,
}

/// 资源关联事件
#[derive(Debug, Clone)]
pub struct ResourceAttachedEvent {
    pub session_id: String,
    pub entry_id: String,
    pub resource_uri: ResourceUri,
    pub media_category: MediaCategory,
}

#[derive(Debug, Clone)]
pub enum MediaCategory {
    Image,
    Document,
    Audio,
    Video,
    Other,
}

/// 会话压缩事件
#[derive(Debug, Clone)]
pub struct SessionCompactedEvent {
    pub session_id: String,
    pub compaction_id: String,
    pub tokens_before: u32,
    pub summary_length: usize,
}

/// 会话删除事件
#[derive(Debug, Clone)]
pub struct SessionDeletedEvent {
    pub session_id: String,
    pub deleted_at: DateTime<Utc>,
}
```

---

## 3. 接口契约定义 (Interface Contracts)

### 3.1 资源协议接口 (ResourceProtocol Trait)

```rust
use async_trait::async_trait;
use bytes::Bytes;

/// 资源协议抽象接口
/// 定义协议级别的行为契约，不涉及具体实现
#[async_trait]
pub trait ResourceProtocol: Send + Sync {
    /// 协议标识符，用于路由到具体实现
    fn protocol_id(&self) -> &str;
    
    /// 验证 locator 格式是否符合协议规范
    /// 返回错误描述（如有）
    fn validate_locator(&self, locator: &str) -> Result<(), ProtocolValidationError>;
    
    /// 解析 locator 为协议内部表示（不执行网络/文件操作）
    fn parse_locator(&self, locator: &str) -> Result<ParsedLocator, ProtocolError>;
    
    /// 生成资源的规范标识符（用于去重、缓存键等）
    fn canonicalize(&self, locator: &str) -> Result<String, ProtocolError>;
    
    /// 获取协议能力声明
    fn capabilities(&self) -> ProtocolCapabilities;
}

/// 协议验证错误
#[derive(Debug, thiserror::Error)]
pub enum ProtocolValidationError {
    #[error("Invalid format: {0}")]
    InvalidFormat(String),
    #[error("Missing required field: {0}")]
    MissingField(String),
    #[error("Security violation: {0}")]
    SecurityViolation(String),
}

/// 协议操作错误
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("Parse error: {0}")]
    ParseError(String),
    #[error("IO error: {0}")]
    IoError(String),
    #[error("Access denied: {0}")]
    AccessDenied(String),
    #[error("Resource not found: {0}")]
    NotFound(String),
    #[error("Protocol error: {0}")]
    Unknown(String),
}

/// 解析后的定位器（协议内部表示）
#[derive(Debug, Clone)]
pub struct ParsedLocator {
    /// 协议特定的结构化数据
    pub data: serde_json::Value,
    /// 原始 locator 字符串
    pub original: String,
}

/// 协议能力声明
#[derive(Debug, Clone, Copy)]
pub struct ProtocolCapabilities {
    /// 是否支持读取
    pub can_read: bool,
    /// 是否支持写入
    pub can_write: bool,
    /// 是否支持删除
    pub can_delete: bool,
    /// 是否支持预签名/临时访问
    pub can_presign: bool,
    /// 是否支持元数据查询
    pub can_metadata: bool,
    /// 是否支持范围读取
    pub can_range_read: bool,
    /// 最大单次读取大小（字节），None 表示无限制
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
```

### 3.2 资源管理器接口 (ResourceManager Trait)

```rust
/// 资源元数据 DTO
#[derive(Debug, Clone)]
pub struct ResourceMetadata {
    pub uri: ResourceUri,
    pub mime_type: String,
    pub size_bytes: u64,
    pub created_at: Option<DateTime<Utc>>,
    pub modified_at: Option<DateTime<Utc>>,
    pub checksum: Option<Checksum>,
    pub extension: Option<serde_json::Value>,
}

/// 校验和类型
#[derive(Debug, Clone)]
pub enum Checksum {
    Md5(String),
    Sha256(String),
    Custom { algorithm: String, value: String },
}

/// 资源访问选项
#[derive(Debug, Clone, Default)]
pub struct ResourceOptions {
    /// 读取范围（用于大文件分片）
    pub range: Option<ByteRange>,
    /// 是否需要预签名 URL
    pub presign: bool,
    /// 预签名有效期
    pub presign_duration: Option<std::time::Duration>,
    /// 扩展选项
    pub extension: Option<serde_json::Value>,
}

/// 字节范围
#[derive(Debug, Clone, Copy)]
pub struct ByteRange {
    pub start: u64,
    pub end: Option<u64>, // None 表示到文件末尾
}

/// 资源管理器抽象接口
#[async_trait]
pub trait ResourceManager: Send + Sync {
    /// 注册协议实现
    /// 返回之前注册的协议（如有）
    fn register_protocol(
        &mut self, 
        protocol: Box<dyn ResourceProtocol>
    ) -> Option<Box<dyn ResourceProtocol>>;
    
    /// 根据 protocol_id 获取协议实现
    fn get_protocol(&self, protocol_id: &str) -> Option<&dyn ResourceProtocol>;
    
    /// 读取资源内容
    async fn read(
        &self, 
        uri: &ResourceUri, 
        options: ResourceOptions
    ) -> Result<ResourceReadResult, ResourceError>;
    
    /// 获取资源元数据
    async fn metadata(&self, uri: &ResourceUri) -> Result<ResourceMetadata, ResourceError>;
    
    /// 上传资源（返回新资源的 URI）
    async fn upload(
        &self,
        data: Bytes,
        protocol_id: &str,
        locator_hint: &str,
        options: UploadOptions
    ) -> Result<ResourceUri, ResourceError>;
    
    /// 删除资源
    async fn delete(&self, uri: &ResourceUri) -> Result<(), ResourceError>;
    
    /// 生成预签名访问 URL
    async fn presign(
        &self, 
        uri: &ResourceUri, 
        access: AccessMode,
        duration: std::time::Duration
    ) -> Result<PresignedUrl, ResourceError>;
    
    /// 复制资源到目标协议
    async fn copy(
        &self,
        source: &ResourceUri,
        target_protocol_id: &str,
        target_locator_hint: &str,
        options: CopyOptions
    ) -> Result<ResourceUri, ResourceError>;
    
    /// 批量获取资源元数据
    async fn batch_metadata(
        &self, 
        uris: &[ResourceUri]
    ) -> Result<Vec<Result<ResourceMetadata, ResourceError>>, ResourceError>;
}

/// 资源读取结果
#[derive(Debug)]
pub struct ResourceReadResult {
    pub data: Bytes,
    pub metadata: ResourceMetadata,
    pub range: Option<ByteRange>,
}

/// 上传选项
#[derive(Debug, Clone, Default)]
pub struct UploadOptions {
    pub mime_type: Option<String>,
    pub checksum: Option<Checksum>,
    pub metadata: Option<serde_json::Value>,
    pub overwrite: bool,
}

/// 访问模式
#[derive(Debug, Clone, Copy)]
pub enum AccessMode {
    Read,
    Write,
    ReadWrite,
}

/// 预签名 URL 结果
#[derive(Debug, Clone)]
pub struct PresignedUrl {
    pub url: String,
    pub method: HttpMethod,
    pub headers: Vec<Header>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy)]
pub enum HttpMethod {
    Get,
    Put,
    Post,
    Delete,
}

#[derive(Debug, Clone)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// 复制选项
#[derive(Debug, Clone, Default)]
pub struct CopyOptions {
    pub preserve_metadata: bool,
    pub verify_checksum: bool,
    pub metadata: Option<serde_json::Value>,
}

/// 资源操作错误
#[derive(Debug, thiserror::Error)]
pub enum ResourceError {
    #[error("Protocol not found: {0}")]
    ProtocolNotFound(String),
    
    #[error("Protocol error: {0}")]
    Protocol(#[from] ProtocolError),
    
    #[error("Validation error: {0}")]
    Validation(#[from] ProtocolValidationError),
    
    #[error("Resource not found: {0}")]
    NotFound(String),
    
    #[error("Access denied: {0}")]
    AccessDenied(String),
    
    #[error("IO error: {0}")]
    Io(String),
    
    #[error("Serialization error: {0}")]
    Serialization(String),
    
    #[error("Unknown error: {0}")]
    Unknown(String),
}
```

### 3.3 会话存储接口 (SessionStorage Trait)

```rust
/// 存储查询选项
#[derive(Debug, Clone, Default)]
pub struct QueryOptions {
    /// 按时间范围过滤
    pub time_range: Option<TimeRange>,
    /// 按角色过滤
    pub roles: Option<Vec<MessageRole>>,
    /// 按条目类型过滤
    pub entry_types: Option<Vec<EntryType>>,
    /// 分页参数
    pub pagination: Option<Pagination>,
    /// 排序方式
    pub sort: SortOrder,
}

#[derive(Debug, Clone)]
pub struct TimeRange {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct Pagination {
    pub limit: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, Copy)]
pub enum SortOrder {
    Ascending,
    Descending,
}

/// 会话存储抽象接口
#[async_trait]
pub trait SessionStorage: Send + Sync {
    /// 创建新会话（仅写入元数据）
    async fn create_session(&self, meta: SessionMeta) -> Result<(), StorageError>;
    
    /// 追加单个条目
    async fn append_entry(
        &self, 
        session_id: &str, 
        entry: SessionEntry
    ) -> Result<(), StorageError>;
    
    /// 批量追加条目（事务性）
    async fn append_entries(
        &self, 
        session_id: &str, 
        entries: Vec<SessionEntry>
    ) -> Result<(), StorageError>;
    
    /// 获取会话所有条目
    async fn get_entries(
        &self, 
        session_id: &str, 
        options: QueryOptions
    ) -> Result<Vec<SessionEntry>, StorageError>;
    
    /// 获取单个条目
    async fn get_entry(
        &self, 
        session_id: &str, 
        entry_id: &str
    ) -> Result<Option<SessionEntry>, StorageError>;
    
    /// 获取会话元数据
    async fn get_meta(&self, session_id: &str) -> Result<SessionMeta, StorageError>;
    
    /// 更新会话元数据
    async fn update_meta(
        &self, 
        session_id: &str, 
        meta: SessionMeta
    ) -> Result<(), StorageError>;
    
    /// 删除会话及其所有条目
    async fn delete_session(&self, session_id: &str) -> Result<(), StorageError>;
    
    /// 列出所有会话 ID
    async fn list_sessions(&self, options: ListOptions) -> Result<Vec<String>, StorageError>;
    
    /// 查找引用特定资源的会话
    async fn find_sessions_with_resource(
        &self, 
        resource_locator: &str
    ) -> Result<Vec<String>, StorageError>;
    
    /// 获取会话统计信息
    async fn get_stats(&self, session_id: &str) -> Result<SessionStats, StorageError>;
}

/// 列表查询选项
#[derive(Debug, Clone, Default)]
pub struct ListOptions {
    pub pagination: Option<Pagination>,
    pub sort_by: ListSortField,
    pub sort_order: SortOrder,
    pub filter_created_after: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy)]
pub enum ListSortField {
    CreatedAt,
    UpdatedAt,
    EntryCount,
    SessionId,
}

/// 会话统计信息
#[derive(Debug, Clone)]
pub struct SessionStats {
    pub total_entries: usize,
    pub message_count: usize,
    pub compaction_count: usize,
    pub total_tokens: u64,
    pub resource_count: usize,
    pub first_entry_at: Option<DateTime<Utc>>,
    pub last_entry_at: Option<DateTime<Utc>>,
}

/// 存储操作错误
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("Session not found: {0}")]
    NotFound(String),
    
    #[error("Entry not found: {0}")]
    EntryNotFound(String),
    
    #[error("Invalid parent reference: {0}")]
    InvalidParent(String),
    
    #[error("Concurrency conflict")]
    ConcurrentModification,
    
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    
    #[error("IO error: {0}")]
    Io(String),
    
    #[error("Validation error: {0}")]
    Validation(String),
    
    #[error("Unknown error: {0}")]
    Unknown(String),
}
```

### 3.4 事件总线接口 (EventBus Trait)

```rust
/// 事件订阅配置
#[derive(Debug, Clone)]
pub struct SubscriptionConfig {
    /// 订阅的事件类型过滤
    pub event_types: Option<Vec<EventTypeFilter>>,
    /// 订阅的会话 ID 过滤（None 表示所有会话）
    pub session_ids: Option<Vec<String>>,
    /// 频道容量（用于背压控制）
    pub channel_capacity: usize,
}

#[derive(Debug, Clone)]
pub enum EventTypeFilter {
    SessionCreated,
    EntryAppended,
    ResourceAttached,
    SessionCompacted,
    SessionDeleted,
    All,
}

/// 事件订阅者
pub trait EventSubscriber: Send + Sync {
    /// 接收事件（非阻塞，返回 Option 表示频道关闭）
    fn poll_event(&mut self) -> Option<SessionEvent>;
    
    /// 检查是否有待处理事件
    fn has_pending(&self) -> bool;
    
    /// 获取未读事件数量
    fn pending_count(&self) -> usize;
}

/// 事件总线抽象接口
#[async_trait]
pub trait EventBus: Send + Sync {
    /// 发布事件到所有匹配的订阅者
    async fn publish(&self, event: SessionEvent) -> Result<usize, EventError>;
    
    /// 订阅事件流
    fn subscribe(&self, config: SubscriptionConfig) 
        -> Result<Box<dyn EventSubscriber>, EventError>;
    
    /// 取消订阅
    fn unsubscribe(&self, subscriber: &dyn EventSubscriber) -> Result<(), EventError>;
    
    /// 获取活跃订阅者数量
    fn subscriber_count(&self) -> usize;
    
    /// 获取事件发布统计
    fn stats(&self) -> EventBusStats;
}

/// 事件总线统计
#[derive(Debug, Clone)]
pub struct EventBusStats {
    pub total_published: u64,
    pub total_delivered: u64,
    pub total_dropped: u64,
    pub active_subscribers: usize,
}

/// 事件总线错误
#[derive(Debug, thiserror::Error)]
pub enum EventError {
    #[error("Subscription failed: {0}")]
    SubscriptionFailed(String),
    
    #[error("Channel full, event dropped")]
    ChannelFull,
    
    #[error("Subscriber disconnected")]
    SubscriberDisconnected,
    
    #[error("Unknown error: {0}")]
    Unknown(String),
}
```

### 3.5 会话管理器接口 (SessionManager Trait)

```rust
/// 管理器配置
#[derive(Debug, Clone)]
pub struct ManagerConfig {
    /// 单会话最大 Token 数
    pub max_tokens_per_session: u64,
    /// 自动压缩阈值
    pub auto_compaction_threshold: u64,
    /// 事件频道默认容量
    pub default_event_capacity: usize,
    /// 是否启用资源引用追踪
    pub track_resource_references: bool,
    /// 扩展配置
    pub extension: Option<serde_json::Value>,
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

/// 会话管理器抽象接口
#[async_trait]
pub trait SessionManager: Send + Sync {
    // ========== 会话生命周期 ==========
    
    /// 创建新根会话
    async fn create_session(&self, session_id: Option<String>) 
        -> Result<String, ManagerError>;
    
    /// 从现有会话分支出新会话
    async fn spawn_session(
        &self, 
        parent_session_id: &str, 
        branch_entry_id: &str
    ) -> Result<String, ManagerError>;
    
    /// 删除会话
    async fn delete_session(&self, session_id: &str) 
        -> Result<(), ManagerError>;
    
    // ========== 消息操作 ==========
    
    /// 添加用户消息（纯文本）
    async fn add_user_message(
        &self,
        session_id: &str,
        parent_id: Option<String>,
        content: String,
    ) -> Result<String, ManagerError>;
    
    /// 添加用户消息（带资源）
    async fn add_user_message_with_resources(
        &self,
        session_id: &str,
        parent_id: Option<String>,
        content: String,
        resources: Vec<ResourceUri>,
    ) -> Result<String, ManagerError>;
    
    /// 添加助手响应
    async fn add_assistant_response(
        &self,
        session_id: &str,
        parent_id: String,
        content: Vec<ContentPart>,
        llm_metadata: LlmMetadata,
    ) -> Result<String, ManagerError>;
    
    /// 添加工具执行结果
    async fn add_tool_result(
        &self,
        session_id: &str,
        parent_id: String,
        tool_call_id: String,
        tool_name: String,
        result: Vec<ContentPart>,
        is_error: bool,
    ) -> Result<String, ManagerError>;
    
    // ========== 上下文管理 ==========
    
    /// 获取有效上下文（含压缩摘要处理）
    async fn get_effective_context(
        &self, 
        session_id: &str
    ) -> Result<Vec<SessionEntry>, ManagerError>;
    
    /// 获取指定范围内的条目
    async fn get_entries_in_range(
        &self,
        session_id: &str,
        options: QueryOptions,
    ) -> Result<Vec<SessionEntry>, ManagerError>;
    
    // ========== 压缩管理 ==========
    
    /// 手动触发会话压缩
    async fn compact_session(
        &self,
        session_id: &str,
        summary: String,
        first_kept_entry_id: String,
    ) -> Result<String, ManagerError>;
    
    /// 检查并自动压缩（如需要）
    async fn check_and_auto_compact(
        &self,
        session_id: &str,
    ) -> Result<Option<String>, ManagerError>;
    
    // ========== 事件订阅 ==========
    
    /// 订阅会话事件
    fn subscribe_events(
        &self,
        config: Option<SubscriptionConfig>,
    ) -> Result<Box<dyn EventSubscriber>, ManagerError>;
    
    // ========== 查询与统计 ==========
    
    /// 获取会话元数据
    async fn get_session_meta(&self, session_id: &str) 
        -> Result<SessionMeta, ManagerError>;
    
    /// 获取会话统计
    async fn get_session_stats(&self, session_id: &str) 
        -> Result<SessionStats, ManagerError>;
    
    /// 列出会话
    async fn list_sessions(&self, options: ListOptions) 
        -> Result<Vec<String>, ManagerError>;
    
    /// 查找包含特定资源的会话
    async fn find_sessions_with_resource(
        &self,
        resource_locator: &str,
    ) -> Result<Vec<String>, ManagerError>;
}

/// 管理器操作错误
#[derive(Debug, thiserror::Error)]
pub enum ManagerError {
    #[error("Storage error: {0}")]
    Storage(#[from] StorageError),
    
    #[error("Resource error: {0}")]
    Resource(#[from] ResourceError),
    
    #[error("Event error: {0}")]
    Event(#[from] EventError),
    
    #[error("Session not found: {0}")]
    SessionNotFound(String),
    
    #[error("Entry not found: {0}")]
    EntryNotFound(String),
    
    #[error("Invalid operation: {0}")]
    InvalidOperation(String),
    
    #[error("Token limit exceeded: {current} > {max}")]
    TokenLimitExceeded { current: u64, max: u64 },
    
    #[error("Unknown error: {0}")]
    Unknown(String),
}

/// 操作结果类型别名
pub type ManagerResult<T> = Result<T, ManagerError>;
```

---

## 4. 核心业务流程 (Business Workflows)

### 4.1 多模态消息添加流程

```mermaid
sequenceDiagram
    participant Client
    participant Manager as SessionManager (Interface)
    participant Storage as SessionStorage (Interface)
    participant Resources as ResourceManager (Interface)
    participant Events as EventBus (Interface)
    
    Client->>Manager: add_user_message_with_resources(session_id, text, [ResourceUri])
    
    loop For each ResourceUri
        Manager->>Resources: metadata(uri)
        Resources-->>Manager: ResourceMetadata
        
        Manager->>Manager: Create ContentPart based on mime_type
        Manager->>Events: Publish ResourceAttachedEvent
    end
    
    Manager->>Manager: Build MessageContent with [Text + Resource Parts]
    Manager->>Manager: Create MessageEntry DTO
    
    Manager->>Storage: append_entry(session_id, MessageEntry)
    Storage-->>Manager: Ok
    
    Manager->>Events: Publish EntryAppendedEvent
    Manager-->>Client: Ok(entry_id)
```

### 4.2 会话分支 (Spawn) 流程

```mermaid
flowchart TD
    A[spawn_session parent_id, branch_id] --> B[Storage.get_meta parent_id]
    B --> C[Storage.get_entry parent_id, branch_id]
    C --> D[Storage.get_entries parent_id]
    
    D --> E[Filter entries: timestamp <= branch.timestamp]
    E --> F[Calculate tokens_accumulated]
    
    F --> G[Create new SessionMeta DTO]
    G --> H[Set parent_session_id, branch_entry_id]
    H --> I[Set referenced_resources from parent]
    
    I --> J[Storage.create_session new_meta]
    J --> K[Storage.append_entries new_id, filtered_entries]
    
    K --> L[Events.publish SessionCreatedEvent]
    L --> M[Return new_session_id]
```

### 4.3 有效上下文重建流程

```mermaid
flowchart LR
    A[get_effective_context session_id] --> B[Storage.get_entries session_id]
    
    B --> C{Find last CompactionEntry?}
    
    C -->|No| D[Return all MessageEntry]
    
    C -->|Yes| E[Extract summary + first_kept_entry_id]
    E --> F[Create System Message with summary]
    F --> G[Filter entries: id >= first_kept_entry_id]
    G --> H[Return [SystemMsg] + filtered_messages]
```

### 4.4 事件订阅与背压处理

```mermaid
sequenceDiagram
    participant Subscriber
    participant EventBus
    participant Manager
    
    Subscriber->>EventBus: subscribe(config)
    EventBus-->>Subscriber: EventSubscriber handle
    
    loop Event Processing
        EventBus->>Subscriber: publish SessionEvent
        
        alt Channel has capacity
            Subscriber->>Subscriber: Buffer event
            Subscriber->>Subscriber: Process event
        else Channel full
            EventBus->>EventBus: Drop event + increment stats
            Subscriber->>Subscriber: Detect lag via pending_count
            Subscriber->>Manager: Full sync: get_entries()
        end
    end
```

---

## 5. 依赖关系图 (Dependency Graph)

```mermaid
graph LR
    subgraph "Application"
    App[Agent Application]
    end
    
    subgraph "Domain Layer (This Module)"
    SM[SessionManager Trait]
    DTOs[DTOs: SessionEntry, ResourceUri, ...]
    Interfaces[Interfaces: Storage, Resource, Event]
    end
    
    subgraph "Infrastructure (External Implementations)"
    FileProto[FileProtocol Impl]
    OssProto[OssProtocol Impl]
    JsonlStore[JsonlStorage Impl]
    TokioBus[Tokio EventBus Impl]
    end
    
    App -->|depends on| SM
    SM -->|uses| DTOs
    SM -->|depends on| Interfaces
    
    Interfaces -.->|implemented by| FileProto
    Interfaces -.->|implemented by| OssProto
    Interfaces -.->|implemented by| JsonlStore
    Interfaces -.->|implemented by| TokioBus
    
    style SM fill:#f9f,stroke:#333
    style Interfaces fill:#bbf,stroke:#333
    style DTOs fill:#dfd,stroke:#333
    style FileProto fill:#eee,stroke:#999,stroke-dasharray:5
    style OssProto fill:#eee,stroke:#999,stroke-dasharray:5
```

---

## 6. 扩展点设计 (Extension Points)

### 6.1 协议扩展

新增协议只需实现 `ResourceProtocol` 接口并注册：

```rust
// 示例：自定义 S3 协议实现（外部模块）
pub struct S3Protocol {
    // 内部实现细节，对上层透明
}

#[async_trait]
impl ResourceProtocol for S3Protocol {
    fn protocol_id(&self) -> &str { "s3" }
    
    fn validate_locator(&self, locator: &str) -> Result<(), ProtocolValidationError> {
        // S3 特定的验证逻辑
        // ...
    }
    
    // 其他方法实现...
}

// 注册使用（外部代码）
resource_manager.register_protocol(Box::new(S3Protocol::new(config)));
```

### 6.2 存储扩展

支持多种存储后端：

```rust
// 示例：PostgreSQL 存储实现（外部模块）
pub struct PostgresStorage {
    pool: PgPool,
}

#[async_trait]
impl SessionStorage for PostgresStorage {
    async fn create_session(&self, meta: SessionMeta) -> Result<(), StorageError> {
        // SQL 实现
        // ...
    }
    // 其他方法...
}
```

### 6.3 事件总线扩展

支持不同事件分发策略：

```rust
// 示例：Redis Pub/Sub 事件总线（外部模块）
pub struct RedisEventBus {
    client: redis::Client,
}

#[async_trait]
impl EventBus for RedisEventBus {
    async fn publish(&self, event: SessionEvent) -> Result<usize, EventError> {
        // Redis 发布逻辑
        // ...
    }
    // 其他方法...
}
```

---

## 7. 错误处理策略 (Error Handling)

### 7.1 错误分类

| 错误类型 | 触发场景 | 建议处理 |
|---------|---------|---------|
| `ManagerError::SessionNotFound` | 操作不存在的会话 | 创建新会话或提示用户 |
| `ManagerError::EntryNotFound` | 分支点/父引用无效 | 验证 entry_id 或回退到线性历史 |
| `ManagerError::TokenLimitExceeded` | 上下文超限 | 触发压缩或建议用户新建会话 |
| `ResourceError::ProtocolNotFound` | 未知协议 ID | 返回支持的协议列表 |
| `ResourceError::AccessDenied` | 权限不足 | 提示用户或尝试预签名访问 |
| `StorageError::ConcurrentModification` | 并发写入冲突 | 重试或返回冲突提示 |
| `EventError::ChannelFull` | 订阅者处理慢 | 降级为轮询或全量同步 |

### 7.2 错误传播原则

```
基础设施错误 (Io/Serialization) 
  → 转换为领域错误 (StorageError/ResourceError) 
  → 转换为业务错误 (ManagerError) 
  → 返回给调用方
```

所有接口方法返回 `Result<T, SpecificError>`，避免使用 `panic!` 或 `unwrap()`。

---

## 8. 配置与初始化 (Configuration)

### 8.1 配置对象 (纯数据)

```rust
/// 系统配置 DTO（不包含加载逻辑）
#[derive(Debug, Clone, Deserialize)]
pub struct SystemConfig {
    pub manager: ManagerConfig,
    pub storage: StorageConfig,
    pub resources: ResourceConfig,
    pub events: EventConfig,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StorageConfig {
    pub implementation: String, // "jsonl", "postgres", etc.
    pub connection: serde_json::Value, // 实现特定的连接配置
}

#[derive(Debug, Clone, Deserialize)]
pub struct ResourceConfig {
    pub protocols: Vec<ProtocolConfig>,
    pub default_protocol: String,
    pub max_upload_size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProtocolConfig {
    pub protocol_id: String,
    pub implementation: String, // "file", "oss", "s3", etc.
    pub config: serde_json::Value, // 协议特定的配置
}

#[derive(Debug, Clone, Deserialize)]
pub struct EventConfig {
    pub implementation: String,
    pub default_channel_capacity: usize,
    pub enable_metrics: bool,
}
```

### 8.2 初始化流程（外部实现负责）

```rust
// 伪代码：外部应用负责组装
async fn initialize_system(config: SystemConfig) -> Result<impl SessionManager, Box<dyn Error>> {
    // 1. 创建存储实现
    let storage: Box<dyn SessionStorage> = match config.storage.implementation.as_str() {
        "jsonl" => Box::new(JsonlStorage::new(config.storage.connection).await?),
        "postgres" => Box::new(PostgresStorage::new(config.storage.connection).await?),
        _ => return Err("Unknown storage implementation".into()),
    };
    
    // 2. 创建资源管理器并注册协议
    let mut resource_manager = ResourceManagerImpl::new();
    for proto_config in config.resources.protocols {
        let protocol: Box<dyn ResourceProtocol> = match proto_config.implementation.as_str() {
            "file" => Box::new(FileProtocol::new(proto_config.config)),
            "oss" => Box::new(OssProtocol::new(proto_config.config)),
            _ => return Err("Unknown protocol implementation".into()),
        };
        resource_manager.register_protocol(protocol);
    }
    
    // 3. 创建事件总线
    let event_bus: Box<dyn EventBus> = match config.events.implementation.as_str() {
        "tokio" => Box::new(TokioEventBus::new(config.events.default_channel_capacity)),
        "redis" => Box::new(RedisEventBus::new(config.events.connection).await?),
        _ => return Err("Unknown event bus implementation".into()),
    };
    
    // 4. 创建会话管理器
    let manager = SessionManagerImpl::new(
        storage,
        resource_manager,
        event_bus,
        config.manager,
    );
    
    Ok(manager)
}
```

---

## 9. 测试契约 (Testing Contracts)

### 9.1 接口 Mock 定义

```rust
// 测试工具：接口 Mock 生成（使用 mockall 或类似框架）

#[cfg(test)]
use mockall::{automock, predicate::*};

#[automock]
#[async_trait]
impl SessionStorage for MockSessionStorage {
    // 自动生成 mock 方法
}

#[automock]
#[async_trait]
impl ResourceManager for MockResourceManager {
    // 自动生成 mock 方法
}

#[automock]
#[async_trait]
impl EventBus for MockEventBus {
    // 自动生成 mock 方法
}
```

### 9.2 测试用例示例

```rust
#[cfg(test)]
mod session_manager_tests {
    use super::*;
    
    #[tokio::test]
    async fn test_spawn_preserves_resource_references() {
        // Arrange
        let mut mock_storage = MockSessionStorage::new();
        let mut mock_resources = MockResourceManager::new();
        let mock_events = MockEventBus::new();
        
        // 设置期望：获取父会话元数据
        mock_storage.expect_get_meta()
            .with(eq("parent_123"))
            .returning(|_| Ok(SessionMeta {
                session_id: "parent_123".into(),
                referenced_resources: vec!["file:///img.jpg".into()],
                ..Default::default()
            }));
        
        // 设置期望：获取分支点条目
        mock_storage.expect_get_entry()
            .returning(|_, _| Ok(Some(SessionEntry::Message(MessageEntry {
                id: "entry_456".into(),
                timestamp: chrono::Utc::now(),
                message: MessageContent {
                    role: MessageRole::User,
                    content: vec![],
                    ..Default::default()
                },
            }))));
        
        // 设置期望：获取历史条目
        mock_storage.expect_get_entries()
            .returning(|_, _| Ok(vec![])); // 简化
        
        // 设置期望：创建新会话
        mock_storage.expect_create_session()
            .withf(|meta| {
                meta.parent_session_id == Some("parent_123".into()) &&
                meta.referenced_resources.contains(&"file:///img.jpg".into())
            })
            .returning(|_| Ok(()));
        
        let manager = SessionManagerImpl::new(
            Box::new(mock_storage),
            Box::new(mock_resources),
            Box::new(mock_events),
            ManagerConfig::default(),
        );
        
        // Act
        let result = manager.spawn_session("parent_123", "entry_456").await;
        
        // Assert
        assert!(result.is_ok());
        // 其他断言...
    }
}
```

---

## 10. 版本兼容性 (Versioning)

### 10.1 DTO 版本策略

```rust
/// 所有 DTO 支持版本化
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Versioned<T> {
    /// 格式版本（语义化版本）
    pub version: String,
    /// 实际数据
    pub data: T,
}

// 示例：带版本的会话条目
pub type VersionedSessionEntry = Versioned<SessionEntry>;

/// 反序列化时根据版本选择解析策略
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Versioned<T> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // 实现版本路由逻辑
        // ...
    }
}
```

### 10.2 接口演进原则

1. **添加方法**：在 Trait 中添加新方法时，提供默认实现（`async fn new_method(...) -> Result<...> { unimplemented!() }`）
2. **修改方法签名**：创建新 Trait（`SessionStorageV2`），通过泛型或动态分发支持多版本
3. **废弃方法**：标记 `#[deprecated]`，保留至少一个大版本周期

---

## 11. 依赖清单 (Dependencies)

```toml
[dependencies]
# Core
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
async-trait = "0.1"
bytes = "1.5"
chrono = { version = "0.4", features = ["serde"] }

# Error handling
thiserror = "1.0"

# Optional: for testing
mockall = { version = "0.12", optional = true }

[features]
default = []
testing = ["mockall"]
```

---

## 12. 附录：接口实现检查清单 (Implementation Checklist)

### 12.1 ResourceProtocol 实现检查

- [ ] `protocol_id()` 返回唯一标识符
- [ ] `validate_locator()` 拒绝非法格式（路径遍历、注入等）
- [ ] `parse_locator()` 不执行副作用（纯解析）
- [ ] `capabilities()` 准确声明支持的操作
- [ ] 所有方法线程安全 (`Send + Sync`)

### 12.2 ResourceManager 实现检查

- [ ] `register_protocol()` 支持运行时扩展
- [ ] `read()` 尊重 `ResourceOptions::range`
- [ ] `presign()` 生成的 URL 有合理过期时间
- [ ] 错误类型准确映射（协议错误 → 资源错误）
- [ ] 支持批量操作优化

### 12.3 SessionStorage 实现检查

- [ ] `append_entries()` 保证原子性（全成功或全失败）
- [ ] `get_entries()` 支持高效分页和过滤
- [ ] 并发写入时有冲突检测机制
- [ ] 元数据更新与条目写入一致性
- [ ] 支持资源引用索引加速查询

### 12.4 EventBus 实现检查

- [ ] `publish()` 非阻塞，快速返回
- [ ] 背压处理：频道满时丢弃或降级
- [ ] 订阅者断开时自动清理资源
- [ ] 支持事件类型和会话 ID 过滤
- [ ] 提供可观测性指标（发布量、丢弃量等）

---

**文档结束**

> 本设计文档严格遵循接口抽象原则，所有业务逻辑仅依赖接口契约和 DTO，具体实现由外部模块提供。这确保了系统的可扩展性、可测试性和模块解耦。