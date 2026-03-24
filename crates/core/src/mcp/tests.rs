use std::sync::Arc;

use provider::Tools;
use rmcp::schemars::JsonSchema;
use rmcp::{
    handler::server::{
        router::{prompt::PromptRouter, tool::ToolRouter},
        wrapper::Parameters,
    },
    model::{
        GetPromptRequestParams, GetPromptResult, ListPromptsResult, PaginatedRequestParams,
        PromptMessage, PromptMessageRole,
    },
    prompt, prompt_handler, prompt_router,
    service::RequestContext,
    tool, tool_handler, tool_router, RoleServer, ServerHandler, ServiceExt,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex;

use super::{load_mcp_adapter_bundle, McpConfig};

#[derive(Debug, Clone)]
struct TestServer {
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

impl TestServer {
    fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
        }
    }
}

impl Default for TestServer {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
struct EchoInput {
    text: String,
}

#[tool_router]
impl TestServer {
    #[tool(description = "Echo input text")]
    async fn echo(&self, Parameters(input): Parameters<EchoInput>) -> String {
        format!("echo: {}", input.text)
    }
}

#[prompt_router]
impl TestServer {
    #[prompt(description = "Review the given file")]
    async fn review(&self, Parameters(input): Parameters<EchoInput>) -> GetPromptResult {
        GetPromptResult::new(vec![
            PromptMessage::new_text(PromptMessageRole::User, format!("Review {}", input.text)),
            PromptMessage::new_text(
                PromptMessageRole::Assistant,
                "I will review it.".to_string(),
            ),
        ])
        .with_description("Use this review prompt")
    }
}

#[tool_handler(router = self.tool_router)]
#[prompt_handler(router = self.prompt_router)]
impl ServerHandler for TestServer {}

#[tokio::test]
async fn config_parses_remote_and_command_servers() {
    let config = McpConfig::from_json_str(
        r#"{
          "mcpServers": {
            "remote-api-server": {
              "url": "http://localhost:3000/sse",
              "headers": {
                "Authorization": "Bearer your-token-here"
              }
            },
            "my-custom-http": {
              "command": "node",
              "args": ["/absolute/path/to/server.js"],
              "env": {
                "API_KEY": "sk-xxxxxx"
              }
            }
          }
        }"#,
    )
    .expect("config should parse");

    assert_eq!(config.mcp_servers.len(), 2);
    assert!(config.mcp_servers.contains_key("remote-api-server"));
    assert!(config.mcp_servers.contains_key("my-custom-http"));
}

#[tokio::test]
async fn prompt_rendering_adds_system_description_and_text_messages() {
    let server = TestServer::new();
    let (server_transport, client_transport) = tokio::io::duplex(16 * 1024);

    tokio::spawn(async move {
        let service = server
            .serve(server_transport)
            .await
            .expect("server should start");
        let _ = service.waiting().await;
    });

    let handler = super::McpClientHandler::default();
    let progress = handler.progress.clone();
    let service = handler
        .serve(client_transport)
        .await
        .expect("client should start");
    let peer = service.peer().clone();
    let client = Arc::new(super::McpServerConnection {
        server_name: "test".to_string(),
        peer,
        progress,
        _service: Mutex::new(service),
    });

    let mut registry = super::McpPromptRegistry::default();
    for (descriptor, remote_name) in client.list_prompts().await.expect("list prompts") {
        registry.register(descriptor, client.clone(), remote_name);
    }

    let prompt = registry
        .render("test::review", Some(json!({ "text": "src/main.rs" })))
        .await
        .expect("prompt should render");

    assert_eq!(prompt.messages.len(), 3);
    assert_eq!(
        prompt.messages[0],
        provider::PromptMessage::System(provider::SystemInstruction::new("Use this review prompt"))
    );
    assert_eq!(
        prompt.messages[1]
            .to_chat_message()
            .content_text()
            .as_deref(),
        Some("Review src/main.rs")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn tool_adapter_exposes_qualified_names_and_serialized_results() {
    let server = TestServer::new();
    let (server_transport, client_transport) = tokio::io::duplex(16 * 1024);

    tokio::spawn(async move {
        let service = server
            .serve(server_transport)
            .await
            .expect("server should start");
        let _ = service.waiting().await;
    });

    let handler = super::McpClientHandler::default();
    let progress = handler.progress.clone();
    let service = handler
        .serve(client_transport)
        .await
        .expect("client should start");
    let peer = service.peer().clone();
    let client = Arc::new(super::McpServerConnection {
        server_name: "workspace".to_string(),
        peer,
        progress,
        _service: Mutex::new(service),
    });

    let mut registry = provider::ToolRegistry::new();
    for (descriptor, remote_name) in client.list_tools().await.expect("list tools") {
        registry.register(super::McpToolAdapter::new(
            descriptor,
            remote_name,
            client.clone(),
        ));
    }

    let tool = registry
        .get("workspace::echo")
        .expect("qualified MCP tool should exist");
    let result = tool
        .call(r#"{ "text": "hello" }"#)
        .expect("tool should succeed");

    let result: super::McpToolCallResult =
        serde_json::from_str(&result).expect("tool result should be valid JSON");
    assert_eq!(result, super::McpToolCallResult::text("echo: hello"));
}

#[tokio::test]
async fn bundle_loader_handles_empty_config() {
    let bundle = load_mcp_adapter_bundle(&McpConfig::default())
        .await
        .expect("empty config should load");

    assert!(bundle.tools.is_empty());
    assert!(bundle.prompts.is_empty());
    assert!(bundle.is_empty());
}
