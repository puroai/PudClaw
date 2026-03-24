use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::Mutex;

use chrono::Utc;
use futures::executor::block_on;
use provider::{
    AssistantTurn, ChatCompletionTool, ChatMessage, ChatUsage, LanguageModel, ModelToolCall, Prompt,
    ProviderEvent, Role,
    Tool, ToolError, ToolRegistry, ToolUpdate, Tools,
};
use serde::Deserialize;
use utils::UuidIdGenerator;

use super::{
    library_summary, AgentEvent, AgentEventKind, AgentLifecyclePhase, AgentSession, ContentPart,
    MessageContent, MessageEntry, MessageRole, ModelError, QueryOptions, SessionEntry, SessionId,
    SessionMeta, SessionStats, SessionStorage, SortOrder, StorageError, ToolCallingAgent,
};

struct ScriptedModel {
    turns: RefCell<VecDeque<AssistantTurn>>,
}

impl ScriptedModel {
    fn new_turns(turns: Vec<AssistantTurn>) -> Self {
        Self {
            turns: RefCell::new(VecDeque::from(turns)),
        }
    }
}

impl LanguageModel for ScriptedModel {
    fn generate(&self, _prompt: &Prompt) -> Result<String, ModelError> {
        Err(ModelError::new(
            "ScriptedModel: use chat_with_tools in tests, not generate",
        ))
    }

    fn chat_with_tools(
        &self,
        _messages: Vec<ChatMessage>,
        _tools: Vec<ChatCompletionTool>,
        on_event: &mut dyn FnMut(ProviderEvent),
    ) -> Result<AssistantTurn, ModelError> {
        let turn = self
            .turns
            .borrow_mut()
            .pop_front()
            .ok_or_else(|| ModelError::new("no scripted assistant turn remaining"))?;

        on_event(ProviderEvent::response_started(None::<String>, None::<String>));
        if let Some(text) = turn.content.as_ref() {
            if !text.is_empty() {
                on_event(ProviderEvent::text_delta(text.clone()));
            }
        }
        if let Some(u) = turn.usage {
            on_event(ProviderEvent::usage(
                u.prompt_tokens,
                u.completion_tokens,
                u.total_tokens,
            ));
        }
        on_event(ProviderEvent::response_completed(turn.finish_reason.clone()));
        Ok(turn)
    }
}

struct EchoTool;

impl Tool for EchoTool {
    fn name(&self) -> &str {
        "echo"
    }

    fn description(&self) -> &str {
        "Echo back the tool input."
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        #[derive(Deserialize)]
        struct Loose {
            #[serde(default)]
            message: Option<String>,
            #[serde(default)]
            text: Option<String>,
        }
        if let Ok(loose) = serde_json::from_str::<Loose>(input) {
            if let Some(m) = loose.message.or(loose.text) {
                return Ok(format!("echoed: {m}"));
            }
        }
        if let Ok(serde_json::Value::String(s)) = serde_json::from_str(input) {
            return Ok(format!("echoed: {s}"));
        }
        Ok(format!("echoed: {input}"))
    }
}

struct ProgressTool;

impl Tool for ProgressTool {
    fn name(&self) -> &str {
        "progress"
    }

    fn description(&self) -> &str {
        "Emit progress before completing."
    }

    fn call(&self, input: &str) -> Result<String, ToolError> {
        #[derive(Deserialize)]
        struct Loose {
            #[serde(default)]
            message: Option<String>,
        }
        let payload = serde_json::from_str::<Loose>(input)
            .ok()
            .and_then(|l| l.message)
            .unwrap_or_else(|| input.to_string());
        Ok(format!("done: {payload}"))
    }

    fn call_with_updates(
        &self,
        input: &str,
        on_update: &mut dyn FnMut(ToolUpdate),
    ) -> Result<String, ToolError> {
        on_update(ToolUpdate::new("25%"));
        on_update(ToolUpdate::new("75%"));
        self.call(input)
    }
}

#[derive(Default)]
struct TestSessionStore {
    sessions: Mutex<BTreeMap<String, (SessionMeta, Vec<SessionEntry>)>>,
}

#[async_trait::async_trait]
impl SessionStorage for TestSessionStore {
    async fn create_session(&self, meta: SessionMeta) -> Result<(), StorageError> {
        self.sessions
            .lock()
            .unwrap()
            .insert(meta.session_id.clone(), (meta, Vec::new()));
        Ok(())
    }

    async fn append_entry(
        &self,
        session_id: &str,
        entry: SessionEntry,
    ) -> Result<(), StorageError> {
        let mut sessions = self.sessions.lock().unwrap();
        let (meta, entries) = sessions
            .get_mut(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        entries.push(entry);
        meta.entry_count = entries.len();
        meta.updated_at = Utc::now();
        Ok(())
    }

    async fn append_entries(
        &self,
        session_id: &str,
        entries: Vec<SessionEntry>,
    ) -> Result<(), StorageError> {
        for entry in entries {
            self.append_entry(session_id, entry).await?;
        }
        Ok(())
    }

    async fn get_entries(
        &self,
        session_id: &str,
        _options: QueryOptions,
    ) -> Result<Vec<SessionEntry>, StorageError> {
        Ok(self
            .sessions
            .lock()
            .unwrap()
            .get(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?
            .1
            .clone())
    }

    async fn get_entry(
        &self,
        session_id: &str,
        entry_id: &str,
    ) -> Result<Option<SessionEntry>, StorageError> {
        Ok(self
            .sessions
            .lock()
            .unwrap()
            .get(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?
            .1
            .iter()
            .find(|entry| entry.id() == entry_id)
            .cloned())
    }

    async fn get_meta(&self, session_id: &str) -> Result<SessionMeta, StorageError> {
        self.sessions
            .lock()
            .unwrap()
            .get(session_id)
            .map(|(meta, _)| meta.clone())
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))
    }

    async fn update_meta(&self, session_id: &str, meta: SessionMeta) -> Result<(), StorageError> {
        let mut sessions = self.sessions.lock().unwrap();
        let (_, entries) = sessions
            .remove(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        sessions.insert(meta.session_id.clone(), (meta, entries));
        Ok(())
    }

    async fn delete_session(&self, session_id: &str) -> Result<(), StorageError> {
        self.sessions.lock().unwrap().remove(session_id);
        Ok(())
    }

    async fn list_sessions(
        &self,
        _options: super::ListOptions,
    ) -> Result<Vec<String>, StorageError> {
        Ok(self.sessions.lock().unwrap().keys().cloned().collect())
    }

    async fn find_sessions_with_resource(
        &self,
        _resource_locator: &str,
    ) -> Result<Vec<String>, StorageError> {
        Ok(Vec::new())
    }

    async fn get_stats(&self, session_id: &str) -> Result<SessionStats, StorageError> {
        let sessions = self.sessions.lock().unwrap();
        let (_, entries) = sessions
            .get(session_id)
            .ok_or_else(|| StorageError::NotFound(session_id.to_string()))?;
        Ok(SessionStats {
            total_entries: entries.len(),
            message_count: entries.len(),
            compaction_count: 0,
            total_tokens: 0,
            resource_count: 0,
            first_entry_at: None,
            last_entry_at: None,
        })
    }
}

fn echo_turn(args: &str) -> AssistantTurn {
    AssistantTurn {
        content: None,
        tool_calls: vec![ModelToolCall {
            id: String::from("call-echo-1"),
            name: String::from("echo"),
            arguments: args.to_string(),
        }],
        finish_reason: Some(String::from("tool_calls")),
        model: None,
        usage: None,
    }
}

#[test]
fn library_summary_describes_core_goal() {
    let summary = library_summary();

    assert_eq!(summary.name, "opencompany-core");
    assert!(summary.purpose.contains("tool calling"));
}

#[test]
fn agent_executes_tool_then_returns_final_answer() {
    let model = ScriptedModel::new_turns(vec![
        echo_turn(r#"{"message":"status"}"#),
        AssistantTurn {
            content: Some(String::from("The tool said echoed: status")),
            tool_calls: vec![],
            finish_reason: Some(String::from("stop")),
            model: None,
            usage: None,
        },
    ]);
    let tools = ToolRegistry::new().with_tool(EchoTool);
    let agent = ToolCallingAgent::default();

    let run = agent.run(&model, "What is the status?", &tools).unwrap();

    assert_eq!(run.final_answer, "The tool said echoed: status");
    assert_eq!(run.steps.len(), 1);
    assert_eq!(run.steps[0].tool_calls.len(), 1);
    assert_eq!(run.steps[0].tool_calls[0].name, "echo");
    assert_eq!(
        run.steps[0].tool_calls[0].output,
        "echoed: status"
    );
}

#[test]
fn agent_continues_after_missing_tool_and_lets_model_decide() {
    let model = ScriptedModel::new_turns(vec![
        AssistantTurn {
            content: None,
            tool_calls: vec![ModelToolCall {
                id: String::from("call-1"),
                name: String::from("missing"),
                arguments: String::from("{}"),
            }],
            finish_reason: Some(String::from("tool_calls")),
            model: None,
            usage: None,
        },
        AssistantTurn {
            content: Some(String::from("Cannot call missing tool.")),
            tool_calls: vec![],
            finish_reason: Some(String::from("stop")),
            model: None,
            usage: None,
        },
    ]);
    let agent = ToolCallingAgent::default();

    let tools = ToolRegistry::new();
    let run = agent
        .run(&model, "What is the status?", &tools)
        .unwrap();

    assert_eq!(run.final_answer, "Cannot call missing tool.");
    assert_eq!(run.steps.len(), 1);
    assert_eq!(run.steps[0].tool_calls[0].name, "missing");
    assert!(
        run.steps[0].tool_calls[0]
            .output
            .contains("tool not found")
    );
}

#[test]
fn tool_registry_exposes_registered_tools() {
    let tools = ToolRegistry::new().with_tool(EchoTool);

    assert!(!tools.is_empty());
    assert_eq!(tools.definitions().len(), 1);
    assert_eq!(
        tools.get("echo").unwrap().description(),
        "Echo back the tool input."
    );
}

#[test]
fn agent_run_with_events_emits_lifecycle_and_tool_events() {
    let model = ScriptedModel::new_turns(vec![
        echo_turn(r#"{"message":"status"}"#),
        AssistantTurn {
            content: Some(String::from("complete")),
            tool_calls: vec![],
            finish_reason: Some(String::from("stop")),
            model: None,
            usage: None,
        },
    ]);
    let tools = ToolRegistry::new().with_tool(EchoTool);
    let agent = ToolCallingAgent::default();
    let mut events = Vec::new();

    let run = agent
        .run_with_events(&model, "What is the status?", &tools, &mut |event| {
            events.push(event);
        })
        .unwrap();

    assert_eq!(run.final_answer, "complete");
    assert!(!events.is_empty());
    assert!(matches!(
        events[0].kind,
        AgentEventKind::Lifecycle(ref lifecycle)
            if lifecycle.phase == AgentLifecyclePhase::Started
    ));
    assert!(events
        .iter()
        .any(|event| matches!(event.kind, AgentEventKind::ModelDelta(_))));
    assert!(events
        .iter()
        .any(|event| matches!(event.kind, AgentEventKind::ToolCall(_))));
    assert!(events
        .iter()
        .any(|event| matches!(event.kind, AgentEventKind::ToolCallResult(_))));
    assert!(events.iter().any(|event| matches!(
        event.kind,
        AgentEventKind::Delta(ref payload) if payload.delta == "complete"
    )));
    assert!(matches!(
        events.last().unwrap().kind,
        AgentEventKind::Lifecycle(ref lifecycle)
            if lifecycle.phase == AgentLifecyclePhase::Finished
    ));
}

#[test]
fn agent_run_with_events_emits_tool_progress_updates() {
    let model = ScriptedModel::new_turns(vec![
        AssistantTurn {
            content: None,
            tool_calls: vec![ModelToolCall {
                id: String::from("call-p"),
                name: String::from("progress"),
                arguments: String::from(r#"{"message":"job"}"#),
            }],
            finish_reason: Some(String::from("tool_calls")),
            model: None,
            usage: None,
        },
        AssistantTurn {
            content: Some(String::from("complete")),
            tool_calls: vec![],
            finish_reason: Some(String::from("stop")),
            model: None,
            usage: None,
        },
    ]);
    let tools = ToolRegistry::new().with_tool(ProgressTool);
    let agent = ToolCallingAgent::default();
    let mut events = Vec::new();

    let run = agent
        .run_with_events(&model, "Track the job", &tools, &mut |event| {
            events.push(event);
        })
        .unwrap();

    assert_eq!(run.final_answer, "complete");
    assert!(events.iter().any(|event| matches!(
        event.kind,
        AgentEventKind::ToolCallProgress(ref payload) if payload.output == "25%"
    )));
    assert!(events.iter().any(|event| matches!(
        event.kind,
        AgentEventKind::ToolCallProgress(ref payload) if payload.output == "75%"
    )));
}

#[test]
fn agent_events_include_shared_run_id_and_unique_message_ids() {
    let model = ScriptedModel::new_turns(vec![
        echo_turn(r#"{"message":"status"}"#),
        AssistantTurn {
            content: Some(String::from("complete")),
            tool_calls: vec![],
            finish_reason: Some(String::from("stop")),
            model: None,
            usage: None,
        },
    ]);
    let tools = ToolRegistry::new().with_tool(EchoTool);
    let agent = ToolCallingAgent::default();
    let mut events = Vec::new();

    let run = agent
        .run_with_events(&model, "What is the status?", &tools, &mut |event| {
            events.push(event);
        })
        .unwrap();

    assert_eq!(run.final_answer, "complete");
    assert!(!events.is_empty());

    let run_id = events[0].run_id.clone();
    assert!(run_id.is_some());
    assert!(events.iter().all(|event| event.run_id == run_id));

    let mut message_ids = std::collections::BTreeSet::new();
    for event in &events {
        let message_id = event
            .message_id
            .as_ref()
            .expect("expected every event to have a message_id");
        assert!(message_ids.insert(message_id.clone()));
    }
}

#[test]
fn session_injected_agent_persists_messages_in_core() {
    let store = Arc::new(TestSessionStore::default());
    let session_id = SessionId::new("test-session");
    block_on(store.create_session(SessionMeta {
        session_id: session_id.as_str().to_string(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        entry_count: 0,
        total_tokens: 0,
        parent_session_id: None,
        branch_entry_id: None,
        referenced_resources: Vec::new(),
        extension: None,
    }))
    .unwrap();
    let agent_session = AgentSession::new(
        store.clone(),
        session_id.clone(),
        Arc::new(UuidIdGenerator::new()),
    );
    let agent = ToolCallingAgent::new().with_session(agent_session.clone());
    let model = ScriptedModel::new_turns(vec![
        AssistantTurn {
            content: None,
            tool_calls: vec![ModelToolCall {
                id: String::from("call-echo-1"),
                name: String::from("echo"),
                arguments: String::from(r#"{"message":"status"}"#),
            }],
            finish_reason: Some(String::from("tool_calls")),
            model: None,
            usage: Some(ChatUsage {
                prompt_tokens: 10,
                completion_tokens: 5,
                total_tokens: 15,
            }),
        },
        AssistantTurn {
            content: Some(String::from("The tool said echoed: status")),
            tool_calls: vec![],
            finish_reason: Some(String::from("stop")),
            model: None,
            usage: Some(ChatUsage {
                prompt_tokens: 20,
                completion_tokens: 10,
                total_tokens: 30,
            }),
        },
    ]);
    let tools = ToolRegistry::new().with_tool(EchoTool);

    let run = agent
        .run_message(&model, "What is the status?", &tools)
        .unwrap();

    assert_eq!(run.final_answer, "The tool said echoed: status");

    let entries = block_on(store.get_entries(
        agent_session.session_id().as_str(),
        QueryOptions {
            sort: SortOrder::Ascending,
            ..Default::default()
        },
    ))
    .unwrap();
    assert_eq!(entries.len(), 6);
    assert!(matches!(
        &entries[0],
        SessionEntry::Message(MessageEntry {
            message: MessageContent {
                role: MessageRole::User,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        &entries[1],
        SessionEntry::Message(MessageEntry {
            message: MessageContent { role: MessageRole::Assistant, content, .. },
            ..
        }) if matches!(&content[0], ContentPart::ToolCall { .. })
    ));
    assert!(matches!(
        &entries[2],
        SessionEntry::Stop(stop)
            if stop.stop_type == super::StopType::ToolCall
                && stop.usage.as_ref().map(|usage| usage.total_tokens) == Some(15)
    ));
    assert!(matches!(
        &entries[3],
        SessionEntry::Message(MessageEntry {
            message: MessageContent {
                role: MessageRole::ToolResult,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        &entries[4],
        SessionEntry::Message(MessageEntry {
            message: MessageContent { role: MessageRole::Assistant, content, .. },
            ..
        }) if matches!(&content[0], ContentPart::Text { .. })
    ));
    assert!(matches!(
        &entries[5],
        SessionEntry::Stop(stop)
            if stop.stop_type == super::StopType::Finish
                && stop.usage.as_ref().map(|usage| usage.total_tokens) == Some(30)
    ));
}

#[test]
fn session_load_chat_history_preserves_tool_call_and_tool_result_messages() {
    let store = Arc::new(TestSessionStore::default());
    let session_id = SessionId::new("history-session");
    block_on(store.create_session(SessionMeta {
        session_id: session_id.as_str().to_string(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        entry_count: 0,
        total_tokens: 0,
        parent_session_id: None,
        branch_entry_id: None,
        referenced_resources: Vec::new(),
        extension: None,
    }))
    .unwrap();

    let agent_session = AgentSession::new(
        store,
        session_id,
        Arc::new(UuidIdGenerator::new()),
    );
    let run = agent_session.start_run("hello").unwrap();
    run.append_tool_call(
        String::from(r#"{"message":"status"}"#),
        Some(String::from("call-1")),
        Some(String::from("echo")),
    )
    .unwrap();
    run.append_tool_result(
        String::from("echoed: status"),
        Some(String::from("call-1")),
        Some(String::from("echo")),
        false,
    )
    .unwrap();
    run.append_assistant(String::from("done"), None).unwrap();

    let history = agent_session.load_chat_history().unwrap();

    assert_eq!(history.len(), 4);
    assert_eq!(history[0].role, Role::User);
    assert_eq!(history[1].role, Role::Assistant);
    assert_eq!(history[2].role, Role::Tool);
    assert_eq!(history[3].role, Role::Assistant);
    assert_eq!(history[1].tool_calls.as_ref().map(|v| v.len()), Some(1));
    assert_eq!(history[1].tool_calls.as_ref().unwrap()[0].function.name, "echo");
    assert_eq!(history[2].tool_call_id.as_deref(), Some("call-1"));
    assert_eq!(history[2].content_text().as_deref(), Some("echoed: status"));
}

#[test]
fn prepare_chat_history_writes_compaction_and_replays_summary() {
    let store = Arc::new(TestSessionStore::default());
    let session_id = SessionId::new("compaction-session");
    block_on(store.create_session(SessionMeta {
        session_id: session_id.as_str().to_string(),
        created_at: Utc::now(),
        updated_at: Utc::now(),
        entry_count: 0,
        total_tokens: 0,
        parent_session_id: None,
        branch_entry_id: None,
        referenced_resources: Vec::new(),
        extension: None,
    }))
    .unwrap();

    let agent_session = AgentSession::new(
        store.clone(),
        session_id.clone(),
        Arc::new(UuidIdGenerator::new()),
    );

    let first_run = agent_session
        .start_run("first user message that should be dropped")
        .unwrap();
    first_run
        .append_assistant(
            String::from("first assistant reply that should be dropped"),
            None,
        )
        .unwrap();

    let second_run = agent_session.start_run("latest user context").unwrap();
    second_run
        .append_assistant(String::from("latest assistant context"), None)
        .unwrap();

    let history = agent_session
        .prepare_chat_history("current message", Some(1_050))
        .unwrap();
    let entries = block_on(store.get_entries(
        agent_session.session_id().as_str(),
        QueryOptions {
            sort: SortOrder::Ascending,
            ..Default::default()
        },
    ))
    .unwrap();

    assert!(entries.iter().any(|entry| matches!(entry, SessionEntry::Compaction(_))));
    assert_eq!(history[0].role, Role::System);
    assert!(history[0]
        .content_text()
        .as_deref()
        .unwrap_or_default()
        .contains("first user message"));
    assert_eq!(history[1].content_text().as_deref(), Some("latest user context"));
    assert_eq!(history[2].content_text().as_deref(), Some("latest assistant context"));
}

#[test]
fn agent_event_extension_constructor_keeps_name() {
    let event = AgentEvent::extension("provider.raw", Some("chunk"));

    match event.kind {
        AgentEventKind::Extension(extension) => {
            assert_eq!(extension.name, "provider.raw");
            assert_eq!(extension.data.as_deref(), Some("chunk"));
        }
        other => panic!("unexpected event kind: {other:?}"),
    }
}
