# Agent TUI Client 设计文档

| 项目名称 | Agent TUI Client |
| :--- | :--- |
| **版本** | v1.0.0 |
| **语言** | Rust |
| **类型** | TUI (Text User Interface) CLI 工具 |
| **最后更新** | 2023-10-27 |

---

## 1. 项目概述

### 1.1 背景
为了更方便地调试和监控 AI Agent 的会话状态，需要一个轻量级的终端界面工具。该工具需要支持实时流式对话、监控 Token 用量、查看会话存储数据，并提供底层的 Event Stream 调试窗口。

### 1.2 目标
- 提供基于终端的富交互界面（TUI）。
- 支持通过命令行参数指定 `session_id`。
- 实现左侧对话（含输入）、右侧状态监控、底部调试流的布局。
- 确保网络流式请求不阻塞 UI 渲染。

---

## 2. 技术架构

### 2.1 技术栈选型

| 组件 | 库/工具 | 选型理由 |
| :--- | :--- | :--- |
| **TUI 框架** | `ratatui` | Rust 社区标准，布局灵活，组件丰富，维护活跃 |
| **终端后端** | `crossterm` | 跨平台，支持鼠标/键盘事件，性能优异 |
| **异步运行时** | `tokio` | 处理高并发网络请求和非阻塞 I/O |
| **参数解析** | `clap` | 强大的命令行参数解析，支持帮助文档生成 |
| **通信通道** | `tokio::sync::mpsc` | 在网络线程与 UI 渲染线程之间安全传递事件 |
| **序列化** | `serde` / `serde_json` | 处理 API 请求与响应的数据结构 |

### 2.2 系统架构图

```mermaid
graph TD
    User[用户键盘/鼠标] -->|crossterm 事件 | MainLoop[主渲染循环]
    MainLoop -->|更新状态 | App[App 状态管理]
    App -->|渲染指令 | Ratatui[Ratatui 渲染引擎]
    Ratatui -->|绘制 | Terminal[终端屏幕]
    
    subgraph Async Tasks
    Network[网络请求任务] -->|Stream 数据 | Channel[mpsc 通道]
    Channel -->|UiEvent | MainLoop
    end
    
    MainLoop -->|读取事件 | Channel
```

---

## 3. UI 布局设计

界面采用 **三栏式 + 底部通栏** 的布局结构，通过百分比约束自适应终端大小。

### 3.1 布局示意图

```text
┌─────────────────────────────────────────────────────────────────────────┐
│  [顶部留白或标题栏，可选]                                                 │
├───────────────────────────────┬─────────────────────────────────────────┤
│                               │  ┌─────────────────────────────────────┐│
│                               │  │  Session Info (右侧上方 40%)         ││
│       Chat History            │  │  - Session ID                       ││
│       (左侧上方 80%)          │  │  - Agent Name                       ││
│                               │  │  - Token Usage                      ││
│                               │  └─────────────────────────────────────┘│
│                               │  ┌─────────────────────────────────────┐│
│                               │  │  Storage List (右侧下方 60%)         ││
│                               │  │  [Table] ID | Content | Time        ││
│                               │  │                                     ││
│                               │  │                                     ││
├───────────────────────────────┤  └─────────────────────────────────────┘│
│  Input Box (左侧下方 20%)     │                                         │
│  [_______________________▌]   │                                         │
└───────────────────────────────┴─────────────────────────────────────────┘
┌─────────────────────────────────────────────────────────────────────────┐
│  Debug Event Stream (底部 15%)                                          │
│  [INFO] Connected...                                                    │
│  [STREAM] Token delta: +50                                              │
└─────────────────────────────────────────────────────────────────────────┘
```

### 3.2 布局约束 (Constraints)

1.  **垂直分割 (Vertical)**:
    -   主内容区 (Main): `85%`
    -   调试区 (Debug): `15%`
2.  **主内容区水平分割 (Horizontal)**:
    -   左侧对话区 (Chat): `70%`
    -   右侧信息区 (Info): `30%`
3.  **左侧对话区垂直分割**:
    -   历史记录 (History): `80%`
    -   输入框 (Input): `20%`
4.  **右侧信息区垂直分割**:
    -   会话状态 (Status): `40%`
    -   存储列表 (Storage): `60%`

---

## 4. 模块设计

### 4.1 目录结构

```text
src/
├── main.rs          # 入口，初始化终端，启动 Tokio 运行时
├── app.rs           # 应用状态 (App Struct)，业务逻辑
├── ui.rs            # 渲染逻辑 (Layout, Widgets)
├── event.rs         # 事件定义 (UiEvent, KeyAction)
├── api.rs           # 网络请求，流式处理逻辑
└── utils.rs         # 工具函数 (时间格式化等)
```

### 4.2 核心数据结构

#### 4.2.1 应用状态 (`app.rs`)

```rust
pub struct App {
    // 会话信息
    pub session_id: String,
    pub agent_name: String,
    pub token_usage: u32,
    
    // 对话数据
    pub chat_history: Vec<ChatMessage>,
    pub input_buffer: String,
    pub input_cursor: usize,
    pub input_focused: bool,
    
    // 存储数据
    pub storage_list: Vec<StorageItem>,
    
    // 调试数据
    pub debug_logs: Vec<String>,
    
    // 视图状态
    pub chat_scroll: u16,
    pub debug_scroll: u16,
    
    // 通信
    pub tx: mpsc::Sender<UiEvent>,
    pub should_quit: bool,
}
```

#### 4.2.2 事件定义 (`event.rs`)

```rust
#[derive(Debug, Clone)]
pub enum UiEvent {
    /// 添加一条调试日志
    DebugLog(String),
    /// 更新 Token 用量
    TokenUpdate(u32),
    /// 收到助手回复 (完整或片段)
    AssistantResponse(String),
    /// 刷新存储列表
    StorageRefresh(Vec<StorageItem>),
    /// 错误通知
    Error(String),
}
```

### 4.3 事件循环机制

为了保证 UI 流畅且不阻塞网络请求，采用 **生产者 - 消费者** 模型：

1.  **主线程 (UI Loop)**:
    -   监听键盘输入 (`crossterm::event::poll`)。
    -   定期 (`try_recv`) 从通道拉取网络事件。
    -   调用 `terminal.draw()` 渲染界面。
2.  **后台任务 (Tokio Task)**:
    -   建立 WebSocket 或 SSE 连接。
    -   接收流式数据。
    -   通过 `mpsc::Sender` 将数据封装为 `UiEvent` 发送回主线程。

---

## 5. 功能详细设计

### 5.1 会话管理
- **启动**: 通过 `clap` 强制要求 `--session-id` 参数。
- **初始化**: 启动时自动在 Debug 窗口打印 "Connecting to session..."。
- **退出**: 按下 `q` 键或 `Ctrl+C` 时，发送断开连接信号，恢复终端状态后退出。

### 5.2 对话交互
- **输入**: 
    -   支持字符输入、Backspace 删除。
    -   支持方向键移动光标。
    -   输入框底部显示光标 `▌`。
- **发送**: 
    -   按下 `Enter` 发送消息。
    -   发送后清空输入框，将消息加入 `chat_history`。
    -   自动触发后台 API 请求。
- **显示**:
    -   用户消息：青色 (`Cyan`)，前缀 `👤 You:`。
    -   助手消息：绿色 (`Green`)，前缀 `🤖 Agent:`。
    -   系统消息：黄色 (`Yellow`)，前缀 `⚙️ System:`。

### 5.3 监控与调试
- **Token 用量**: 实时监听 API 响应头或流式元数据，更新右上角数值。
- **存储列表**: 以表格形式展示当前 Session 关联的知识库或记忆片段。
- **Debug Stream**:
    -   显示所有内部事件（连接、发送、接收、错误）。
    -   不同级别日志不同颜色 (INFO=Gray, ERROR=Red, NETWORK=Cyan)。
    -   新日志自动滚动到底部。

---

## 6. 接口设计 (API Integration)

### 6.1 通信协议
建议采用 **Server-Sent Events (SSE)** 或 **WebSocket** 以支持流式输出。

### 6.2 模拟接口定义
在 `api.rs` 中定义 Trait，方便后续替换真实实现。

```rust
pub trait AgentApi {
    async fn send_message(&self, session_id: &str, content: &str) -> Result<MessageStream>;
    async fn get_session_info(&self, session_id: &str) -> Result<SessionInfo>;
    async fn get_storage_list(&self, session_id: &str) -> Result<Vec<StorageItem>>;
}
```

### 6.3 流式数据处理
```rust
// 伪代码示例
while let Some(chunk) = stream.next().await {
    match chunk {
        Data::Text(t) => tx.send(UiEvent::AssistantResponse(t)).await?,
        Data::Usage(u) => tx.send(UiEvent::TokenUpdate(u)).await?,
        Data::Error(e) => tx.send(UiEvent::Error(e)).await?,
    }
}
```

---

## 7. 错误处理与健壮性

1.  **网络断开**: 
    -   捕获 `reqwest` 或 `tokio-tungstenite` 错误。
    -   在 Debug 窗口打印红色错误日志。
    -   不崩溃，允许用户重新输入或退出。
2.  **终端尺寸变化**: 
    -   `ratatui` 会自动处理 `Resize` 事件，重新计算 Layout 约束。
3.  **恐慌恢复 (Panic Recovery)**:
    -   在 `main` 函数外层包裹 `catch_unwind`。
    -   确保即使程序崩溃，也能执行 `disable_raw_mode` 和 `LeaveAlternateScreen`，防止终端卡死。

---

## 8. 开发计划

| 阶段 | 任务 | 预计工时 |
| :--- | :--- | :--- |
| **Phase 1** | 搭建基础框架 (Ratatui + Tokio + Clap) | 4h |
| **Phase 2** | 实现静态布局与输入框逻辑 | 4h |
| **Phase 3** | 集成异步事件通道与模拟数据流 | 6h |
| **Phase 4** | 对接真实 API 与流式解析 | 8h |
| **Phase 5** | 优化 UI 细节 (滚动、颜色、光标) | 4h |
| **Phase 6** | 测试与打包 (Cargo Install) | 2h |

---

## 9. 扩展性考虑

1.  **配置文件**: 未来可支持 `~/.config/agent-tui/config.toml` 存储默认 API 地址、主题颜色。
2.  **鼠标支持**: 目前主要依赖键盘，未来可开启 `crossterm` 鼠标事件，支持点击复制日志。
3.  **主题系统**: 抽象颜色配置，支持 Light/Dark 模式切换。
4.  **输入增强**: 引入 `tui-input` 库以支持更复杂的文本编辑操作（如复制粘贴）。

---

## 10. 附录：启动命令示例

```bash
# 编译
cargo build --release

# 运行
./target/release/agent-tui --session-id "sess_123456789"

# 查看帮助
./target/release/agent-tui --help
```