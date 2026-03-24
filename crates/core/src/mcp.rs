use std::collections::{BTreeMap, HashMap};
use std::fmt::{Display, Formatter};
use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt;
use http::{HeaderName, HeaderValue};
use provider::{
    AssistantInstruction, Prompt, PromptMessage, SystemInstruction, Tool, ToolError, ToolRegistry,
    ToolUpdate, Tools, UserInstruction,
};
use rmcp::{
    handler::client::progress::ProgressDispatcher,
    model::{
        CallToolRequestParams, CallToolResult, ClientRequest, Content, GetPromptRequestParams,
        GetPromptResult, JsonObject, ProgressNotificationParam, Prompt as McpPrompt,
        PromptArgument as RmcpPromptArgument, PromptMessageContent, PromptMessageRole,
        Request as McpRequest, ServerResult, Tool as McpSdkTool,
    },
    service::{PeerRequestOptions, RunningService, ServiceError},
    transport::{
        streamable_http_client::StreamableHttpClientTransportConfig, StreamableHttpClientTransport,
        TokioChildProcess,
    },
    ClientHandler, Peer, RoleClient, ServiceExt,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Command;
use tokio::sync::Mutex;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct McpConfig {
    #[serde(rename = "mcpServers", default)]
    pub mcp_servers: BTreeMap<String, McpServerConfig>,
}

impl McpConfig {
    pub fn from_json_str(input: &str) -> Result<Self, McpClientError> {
        serde_json::from_str(input)
            .map_err(|error| McpClientError::new(format!("invalid MCP config JSON: {error}")))
    }

    pub fn is_empty(&self) -> bool {
        self.mcp_servers.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum McpServerConfig {
    Remote(McpRemoteServerConfig),
    Command(McpCommandServerConfig),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpRemoteServerConfig {
    pub url: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpCommandServerConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub cwd: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpToolDescriptor {
    pub qualified_name: String,
    pub server_name: String,
    pub name: String,
    pub description: String,
    pub input_schema: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpToolContent {
    Text { text: String },
    Json { value: Value },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpToolCallResult {
    #[serde(default)]
    pub content: Vec<McpToolContent>,
    pub structured_content: Option<Value>,
    #[serde(default)]
    pub is_error: bool,
}

impl McpToolCallResult {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![McpToolContent::Text { text: text.into() }],
            structured_content: None,
            is_error: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpToolUpdate {
    pub message: String,
    pub data: Option<Value>,
}

impl McpToolUpdate {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPromptDescriptor {
    pub qualified_name: String,
    pub server_name: String,
    pub name: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub arguments: Vec<McpPromptArgument>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpPromptArgument {
    pub name: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpClientError {
    message: String,
}

impl McpClientError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for McpClientError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "mcp client error: {}", self.message)
    }
}

impl std::error::Error for McpClientError {}

#[derive(Default)]
pub struct McpPromptRegistry {
    descriptors: Vec<McpPromptDescriptor>,
    prompts: HashMap<String, McpPromptHandle>,
}

impl McpPromptRegistry {
    pub fn definitions(&self) -> &[McpPromptDescriptor] {
        &self.descriptors
    }

    pub fn is_empty(&self) -> bool {
        self.descriptors.is_empty()
    }

    pub async fn render(
        &self,
        qualified_name: &str,
        arguments: Option<Value>,
    ) -> Result<Prompt, McpClientError> {
        let handle = self
            .prompts
            .get(qualified_name)
            .ok_or_else(|| McpClientError::new(format!("unknown MCP prompt: {qualified_name}")))?;

        handle.render(arguments).await
    }

    fn register(
        &mut self,
        descriptor: McpPromptDescriptor,
        client: Arc<McpServerConnection>,
        prompt_name: String,
    ) {
        self.prompts.insert(
            descriptor.qualified_name.clone(),
            McpPromptHandle {
                _descriptor: descriptor.clone(),
                prompt_name,
                client,
            },
        );
        self.descriptors.push(descriptor);
    }
}

pub struct McpAdapterBundle {
    pub tools: ToolRegistry,
    pub prompts: McpPromptRegistry,
}

impl McpAdapterBundle {
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty() && self.prompts.is_empty()
    }
}

#[derive(Clone)]
pub struct McpToolAdapter {
    descriptor: McpToolDescriptor,
    remote_name: String,
    client: Arc<McpServerConnection>,
}

impl McpToolAdapter {
    fn new(
        descriptor: McpToolDescriptor,
        remote_name: String,
        client: Arc<McpServerConnection>,
    ) -> Self {
        Self {
            descriptor,
            remote_name,
            client,
        }
    }
}

impl Tool for McpToolAdapter {
    fn name(&self) -> &str {
        &self.descriptor.qualified_name
    }

    fn description(&self) -> &str {
        &self.descriptor.description
    }

    fn parameters_schema(&self) -> Option<Value> {
        self.descriptor.input_schema.clone()
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        self.call_with_updates(input, &mut |_| {})
    }

    fn call_with_updates(
        &self,
        input: &str,
        on_update: &mut dyn FnMut(ToolUpdate),
    ) -> Result<String, ToolError> {
        let arguments = parse_json_object(
            input,
            "invalid MCP tool input JSON",
            "MCP tool input must be a JSON object",
        )
        .map_err(|error| ToolError::new(error.to_string()))?;

        let result = run_async_blocking(self.client.call_tool_with_updates(
            &self.remote_name,
            arguments,
            &mut |update| on_update(ToolUpdate::new(format_tool_update(update))),
        ))
        .map_err(|error| ToolError::new(error.to_string()))?;

        serde_json::to_string(&result).map_err(|error| {
            ToolError::new(format!("failed to serialize MCP tool result: {error}"))
        })
    }
}

pub async fn load_mcp_adapter_bundle(
    config: &McpConfig,
) -> Result<McpAdapterBundle, McpClientError> {
    let mut tools = ToolRegistry::new();
    let mut prompts = McpPromptRegistry::default();

    for (server_name, server_config) in &config.mcp_servers {
        let client =
            Arc::new(McpServerConnection::connect(server_name.clone(), server_config).await?);

        for (descriptor, remote_name) in client.list_tools().await? {
            tools.register(McpToolAdapter::new(descriptor, remote_name, client.clone()));
        }

        for (descriptor, remote_name) in client.list_prompts().await? {
            prompts.register(descriptor, client.clone(), remote_name);
        }
    }

    Ok(McpAdapterBundle { tools, prompts })
}

pub async fn load_provider_tools(config: &McpConfig) -> Result<ToolRegistry, McpClientError> {
    Ok(load_mcp_adapter_bundle(config).await?.tools)
}

#[derive(Debug, Clone, Default)]
struct McpClientHandler {
    progress: ProgressDispatcher,
}

impl ClientHandler for McpClientHandler {
    async fn on_progress(
        &self,
        params: ProgressNotificationParam,
        _context: rmcp::service::NotificationContext<RoleClient>,
    ) {
        self.progress.handle_notification(params).await;
    }
}

struct McpServerConnection {
    server_name: String,
    peer: Peer<RoleClient>,
    progress: ProgressDispatcher,
    _service: Mutex<RunningService<RoleClient, McpClientHandler>>,
}

impl McpServerConnection {
    async fn connect(
        server_name: String,
        config: &McpServerConfig,
    ) -> Result<Self, McpClientError> {
        let handler = McpClientHandler::default();
        let progress = handler.progress.clone();

        let service: RunningService<RoleClient, McpClientHandler> = match config {
            McpServerConfig::Remote(remote) => {
                let transport = build_remote_transport(remote)?;
                handler
                    .serve(transport)
                    .await
                    .map_err(map_client_initialize_error)?
            }
            McpServerConfig::Command(command) => {
                let transport = build_command_transport(command)?;
                handler
                    .serve(transport)
                    .await
                    .map_err(map_client_initialize_error)?
            }
        };

        let peer = service.peer().clone();

        Ok(Self {
            server_name,
            peer,
            progress,
            _service: Mutex::new(service),
        })
    }

    async fn list_tools(&self) -> Result<Vec<(McpToolDescriptor, String)>, McpClientError> {
        let tools = self
            .peer
            .list_all_tools()
            .await
            .map_err(map_service_error)?;

        tools
            .into_iter()
            .map(|tool| self.map_tool_descriptor(tool))
            .collect()
    }

    async fn list_prompts(&self) -> Result<Vec<(McpPromptDescriptor, String)>, McpClientError> {
        let prompts = self
            .peer
            .list_all_prompts()
            .await
            .map_err(map_service_error)?;

        Ok(prompts
            .into_iter()
            .map(|prompt| self.map_prompt_descriptor(prompt))
            .collect())
    }

    async fn call_tool_with_updates(
        &self,
        name: &str,
        arguments: JsonObject,
        on_update: &mut dyn FnMut(McpToolUpdate),
    ) -> Result<McpToolCallResult, McpClientError> {
        let request = ClientRequest::CallToolRequest(McpRequest::new(
            CallToolRequestParams::new(name.to_string()).with_arguments(arguments),
        ));
        let handle = self
            .peer
            .send_cancellable_request(request, PeerRequestOptions::no_options())
            .await
            .map_err(map_service_error)?;
        let mut updates = self.progress.subscribe(handle.progress_token.clone()).await;
        let mut response = Box::pin(handle.await_response());

        loop {
            tokio::select! {
                maybe_update = updates.next() => {
                    if let Some(progress) = maybe_update {
                        on_update(progress_notification_to_update(progress));
                    }
                }
                result = &mut response => {
                    drop(updates);
                    let result = result.map_err(map_service_error)?;
                    let call_tool_result = match result {
                        ServerResult::CallToolResult(payload) => payload,
                        other => {
                            return Err(McpClientError::new(format!(
                                "expected CallToolResult from server {}, received {other:?}",
                                self.server_name
                            )));
                        }
                    };

                    return adapt_call_tool_result(call_tool_result);
                }
            }
        }
    }

    async fn render_prompt(
        &self,
        prompt_name: &str,
        arguments: Option<Value>,
    ) -> Result<Prompt, McpClientError> {
        let request = match arguments {
            Some(arguments) => GetPromptRequestParams::new(prompt_name).with_arguments(
                json_value_to_object(arguments, "MCP prompt arguments must be a JSON object")?,
            ),
            None => GetPromptRequestParams::new(prompt_name),
        };

        let result = self
            .peer
            .get_prompt(request)
            .await
            .map_err(map_service_error)?;

        adapt_prompt_result(result)
    }

    fn map_tool_descriptor(
        &self,
        tool: McpSdkTool,
    ) -> Result<(McpToolDescriptor, String), McpClientError> {
        let name = tool.name.to_string();
        let description = tool
            .description
            .map(|value| value.into_owned())
            .unwrap_or_else(|| format!("MCP tool {name} from {}", self.server_name));
        let input_schema = Some(serde_json::to_value(tool.input_schema.as_ref()).map_err(
            |error| {
                McpClientError::new(format!(
                    "failed to serialize MCP tool schema for {}::{}: {error}",
                    self.server_name, name
                ))
            },
        )?);
        let descriptor = McpToolDescriptor {
            qualified_name: qualify_name(&self.server_name, &name),
            server_name: self.server_name.clone(),
            name: name.clone(),
            description,
            input_schema,
        };

        Ok((descriptor, name))
    }

    fn map_prompt_descriptor(&self, prompt: McpPrompt) -> (McpPromptDescriptor, String) {
        let name = prompt.name.clone();
        let descriptor = McpPromptDescriptor {
            qualified_name: qualify_name(&self.server_name, &name),
            server_name: self.server_name.clone(),
            name: name.clone(),
            title: prompt.title.clone(),
            description: prompt.description.clone(),
            arguments: prompt
                .arguments
                .unwrap_or_default()
                .into_iter()
                .map(map_prompt_argument)
                .collect(),
        };

        (descriptor, name)
    }
}

#[derive(Clone)]
struct McpPromptHandle {
    _descriptor: McpPromptDescriptor,
    prompt_name: String,
    client: Arc<McpServerConnection>,
}

impl McpPromptHandle {
    async fn render(&self, arguments: Option<Value>) -> Result<Prompt, McpClientError> {
        self.client
            .render_prompt(&self.prompt_name, arguments)
            .await
    }
}

fn qualify_name(server_name: &str, name: &str) -> String {
    format!("{server_name}::{name}")
}

fn build_remote_transport(
    config: &McpRemoteServerConfig,
) -> Result<StreamableHttpClientTransport<rmcp_reqwest::Client>, McpClientError> {
    let mut headers = HashMap::new();
    for (name, value) in &config.headers {
        let header_name = HeaderName::try_from(name.as_str()).map_err(|error| {
            McpClientError::new(format!("invalid MCP header name `{name}`: {error}"))
        })?;
        let header_value = HeaderValue::try_from(value.as_str()).map_err(|error| {
            McpClientError::new(format!("invalid MCP header value for `{name}`: {error}"))
        })?;
        headers.insert(header_name, header_value);
    }

    let transport_config =
        StreamableHttpClientTransportConfig::with_uri(config.url.clone()).custom_headers(headers);

    Ok(StreamableHttpClientTransport::from_config(transport_config))
}

fn build_command_transport(
    config: &McpCommandServerConfig,
) -> Result<TokioChildProcess, McpClientError> {
    let mut command = Command::new(&config.command);
    command.args(&config.args);

    for (name, value) in &config.env {
        command.env(name, value);
    }

    if let Some(cwd) = &config.cwd {
        command.current_dir(cwd);
    }

    TokioChildProcess::new(command)
        .map_err(|error| McpClientError::new(format!("failed to spawn MCP server: {error}")))
}

fn parse_json_object(
    input: &str,
    parse_error_prefix: &str,
    type_error_message: &str,
) -> Result<JsonObject, McpClientError> {
    let value: Value = serde_json::from_str(input)
        .map_err(|error| McpClientError::new(format!("{parse_error_prefix}: {error}")))?;
    json_value_to_object(value, type_error_message)
}

fn json_value_to_object(
    value: Value,
    type_error_message: &str,
) -> Result<JsonObject, McpClientError> {
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(McpClientError::new(type_error_message)),
    }
}

fn run_async_blocking<F, T>(future: F) -> Result<T, McpClientError>
where
    F: std::future::Future<Output = Result<T, McpClientError>>,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => match handle.runtime_flavor() {
            tokio::runtime::RuntimeFlavor::CurrentThread => Err(McpClientError::new(
                "cannot synchronously call MCP tools inside a current-thread Tokio runtime",
            )),
            _ => tokio::task::block_in_place(|| handle.block_on(future)),
        },
        Err(_) => {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| {
                    McpClientError::new(format!(
                        "failed to create Tokio runtime for MCP call: {error}"
                    ))
                })?;

            runtime.block_on(future)
        }
    }
}

fn map_client_initialize_error(error: rmcp::service::ClientInitializeError) -> McpClientError {
    McpClientError::new(format!("failed to initialize MCP client: {error}"))
}

fn map_service_error(error: ServiceError) -> McpClientError {
    McpClientError::new(format!("MCP request failed: {error}"))
}

fn progress_notification_to_update(progress: ProgressNotificationParam) -> McpToolUpdate {
    let message = match (&progress.message, progress.total) {
        (Some(message), Some(total)) => {
            format!("{message} ({:.0}/{total:.0})", progress.progress)
        }
        (Some(message), None) => message.clone(),
        (None, Some(total)) => format!("progress {:.0}/{total:.0}", progress.progress),
        (None, None) => format!("progress {:.0}", progress.progress),
    };

    McpToolUpdate::new(message).with_data(json!({
        "progress": progress.progress,
        "total": progress.total,
    }))
}

fn format_tool_update(update: McpToolUpdate) -> String {
    match update.data {
        Some(data) => format!(
            "{} {}",
            update.message,
            serde_json::to_string(&data).unwrap_or_else(|_| "<invalid-json>".to_string())
        ),
        None => update.message,
    }
}

fn adapt_call_tool_result(result: CallToolResult) -> Result<McpToolCallResult, McpClientError> {
    let content = result
        .content
        .into_iter()
        .map(adapt_tool_content)
        .collect::<Result<Vec<_>, _>>()?;

    Ok(McpToolCallResult {
        content,
        structured_content: result.structured_content,
        is_error: result.is_error.unwrap_or(false),
    })
}

fn adapt_tool_content(content: Content) -> Result<McpToolContent, McpClientError> {
    match content.raw {
        rmcp::model::RawContent::Text(text) => Ok(McpToolContent::Text { text: text.text }),
        other => serde_json::to_value(other)
            .map(|value| McpToolContent::Json { value })
            .map_err(|error| {
                McpClientError::new(format!("failed to serialize MCP tool content: {error}"))
            }),
    }
}

fn adapt_prompt_result(result: GetPromptResult) -> Result<Prompt, McpClientError> {
    let mut messages = Vec::new();

    if let Some(description) = result.description {
        if !description.trim().is_empty() {
            messages.push(PromptMessage::System(SystemInstruction::new(description)));
        }
    }

    for message in result.messages {
        messages.push(adapt_prompt_message(message)?);
    }

    Ok(Prompt::new(messages))
}

fn adapt_prompt_message(
    message: rmcp::model::PromptMessage,
) -> Result<PromptMessage, McpClientError> {
    let content = prompt_message_content_to_text(message.content)?;

    Ok(match message.role {
        PromptMessageRole::User => PromptMessage::User(UserInstruction::new(content)),
        PromptMessageRole::Assistant => {
            PromptMessage::Assistant(AssistantInstruction::new(content))
        }
    })
}

fn prompt_message_content_to_text(content: PromptMessageContent) -> Result<String, McpClientError> {
    match content {
        PromptMessageContent::Text { text } => Ok(text),
        other => serde_json::to_string(&other)
            .map(|value| format!("[mcp_non_text_content] {value}"))
            .map_err(|error| {
                McpClientError::new(format!("failed to serialize MCP prompt content: {error}"))
            }),
    }
}

fn map_prompt_argument(argument: RmcpPromptArgument) -> McpPromptArgument {
    McpPromptArgument {
        name: argument.name,
        title: argument.title,
        description: argument.description,
        required: argument.required.unwrap_or(false),
    }
}

#[cfg(test)]
mod tests;
