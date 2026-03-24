use std::fmt::{Debug, Formatter};
use std::sync::Arc;

use serde_json::json;

use crate::error::AgentError;
use crate::event::{AgentEvent, ProviderEventAdapter};
use crate::prompts::{compose_system_prompt, tool_system_prompt};
use crate::session::{AgentSession, AgentSessionRun, LlmMetadata, StopToolRef, TokenUsage};
use provider::{
    ChatAssistantToolCall, ChatAssistantToolFunctionBody, ChatMessage, ChatMessageContent,
    LanguageModel, ProviderEventKind, Tools,
};
use utils::{IdGenerator, UuidIdGenerator};

const DEFAULT_MAX_STEPS: usize = 8;
const DEFAULT_CONTEXT_WINDOW_RESERVE_TOKENS: usize = 1_024;

/// One model turn that invoked tools (native function calling).
#[derive(Debug, Clone)]
pub struct AgentToolRound {
    pub tool_calls: Vec<RecordedToolCall>,
}

/// A single tool invocation and its execution result within an [`AgentToolRound`].
#[derive(Debug, Clone)]
pub struct RecordedToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub output: String,
    pub is_error: bool,
}

#[derive(Debug, Clone)]
pub struct AgentRun {
    pub question: String,
    pub steps: Vec<AgentToolRound>,
    pub final_answer: String,
}

#[derive(Clone)]
pub struct ToolCallingAgent {
    max_steps: usize,
    context_window: Option<u32>,
    system_prompt: Option<String>,
    session: Option<AgentSession>,
    event_id_generator: Arc<dyn IdGenerator + Send + Sync>,
}

impl Debug for ToolCallingAgent {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolCallingAgent")
            .field("max_steps", &self.max_steps)
            .field("context_window", &self.context_window)
            .field("system_prompt", &self.system_prompt)
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl Default for ToolCallingAgent {
    fn default() -> Self {
        Self {
            max_steps: DEFAULT_MAX_STEPS,
            context_window: None,
            system_prompt: None,
            session: None,
            event_id_generator: Arc::new(UuidIdGenerator::new()),
        }
    }
}

impl ToolCallingAgent {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_max_steps(mut self, max_steps: usize) -> Self {
        self.max_steps = max_steps.max(1);
        self
    }

    pub fn with_context_window(mut self, context_window: u32) -> Self {
        self.context_window = Some(context_window.max(1));
        self
    }

    pub fn with_system_prompt(mut self, system_prompt: impl Into<String>) -> Self {
        let system_prompt = system_prompt.into();
        self.system_prompt = if system_prompt.trim().is_empty() {
            None
        } else {
            Some(system_prompt)
        };
        self
    }

    pub fn with_session(mut self, session: AgentSession) -> Self {
        self.session = Some(session);
        self
    }

    pub fn with_event_id_generator(
        mut self,
        event_id_generator: Arc<dyn IdGenerator + Send + Sync>,
    ) -> Self {
        self.event_id_generator = event_id_generator;
        self
    }

    pub fn run(
        &self,
        model: &dyn LanguageModel,
        question: impl Into<String>,
        tools: &dyn Tools,
    ) -> Result<AgentRun, AgentError> {
        self.run_with_events(model, question, tools, &mut |_| {})
    }

    pub fn run_with_events(
        &self,
        model: &dyn LanguageModel,
        question: impl Into<String>,
        tools: &dyn Tools,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<AgentRun, AgentError> {
        let question = question.into();
        self.execute_run(model, question, tools, &[], on_event, None)
    }

    pub fn run_message(
        &self,
        model: &dyn LanguageModel,
        user_input: impl Into<String>,
        tools: &dyn Tools,
    ) -> Result<AgentRun, AgentError> {
        self.run_message_with_events(model, user_input, tools, &mut |_| {})
    }

    pub fn run_message_with_events(
        &self,
        model: &dyn LanguageModel,
        user_input: impl Into<String>,
        tools: &dyn Tools,
        on_event: &mut dyn FnMut(AgentEvent),
    ) -> Result<AgentRun, AgentError> {
        let user_input = user_input.into();
        let history_messages = if let Some(session) = self.session.as_ref() {
            session.prepare_chat_history(&user_input, self.context_window)?
        } else {
            Vec::new()
        };
        let session_run = self
            .session
            .as_ref()
            .map(|session| session.start_run(&user_input))
            .transpose()?;

        self.execute_run(
            model,
            user_input,
            tools,
            &history_messages,
            on_event,
            session_run.as_ref(),
        )
    }

    fn execute_run(
        &self,
        model: &dyn LanguageModel,
        question: String,
        tools: &dyn Tools,
        history_messages: &[ChatMessage],
        on_event: &mut dyn FnMut(AgentEvent),
        session_run: Option<&AgentSessionRun>,
    ) -> Result<AgentRun, AgentError> {
        let run_id = if let Some(session_run) = session_run {
            session_run.run_id().to_string()
        } else {
            self.event_id_generator.generate_id()?
        };
        let event_emitter = AgentEventEmitter::new(run_id, self.event_id_generator.clone());
        event_emitter.emit(on_event, AgentEvent::started(Some(question.clone())))?;
        let mut last_step_index = 0usize;
        let mut last_usage: Option<TokenUsage> = None;
        let mut last_stop_reason: Option<String> = None;

        let result = (|| {
            let mut steps = Vec::new();
            let mut messages = self.build_initial_messages(&question, history_messages)?;

            for step_index in 0..self.max_steps {
                last_step_index = step_index;
                let openai_tools = tools.openai_completion_tools();
                event_emitter.emit(
                    on_event,
                    AgentEvent::extension(
                        "opencompany.model.request",
                        Some(serialize_chat_turn(&messages, &openai_tools, step_index)),
                    )
                    .with_metadata("step", step_index.to_string()),
                )?;

                let mut adapter = ProviderEventAdapter::new();
                let mut emit_error: Option<AgentError> = None;
                let mut latest_usage: Option<TokenUsage> = None;
                let mut latest_model: Option<String> = None;
                let mut latest_stop_reason: Option<String> = None;

                let turn = model.chat_with_tools(messages.clone(), openai_tools, &mut |event| {
                    match &event.kind {
                        ProviderEventKind::ResponseStarted(payload) => {
                            latest_model = payload.model.clone();
                        }
                        ProviderEventKind::Usage(payload) => {
                            latest_usage = Some(TokenUsage {
                                input_tokens: payload.prompt_tokens,
                                output_tokens: payload.completion_tokens,
                                total_tokens: payload.total_tokens,
                                cache_read_tokens: None,
                                cache_write_tokens: None,
                                cost: None,
                            });
                        }
                        ProviderEventKind::ResponseCompleted(payload) => {
                            latest_stop_reason = payload.finish_reason.clone();
                        }
                        _ => {}
                    }

                    for agent_event in adapter.translate(event) {
                        let agent_event = agent_event.with_metadata("step", step_index.to_string());
                        if let Err(error) = event_emitter.emit(on_event, agent_event) {
                            emit_error.get_or_insert(error);
                            break;
                        }
                    }
                })?;

                if let Some(error) = emit_error {
                    return Err(error);
                }

                if let Some(u) = turn.usage {
                    latest_usage = Some(TokenUsage {
                        input_tokens: u.prompt_tokens,
                        output_tokens: u.completion_tokens,
                        total_tokens: u.total_tokens,
                        cache_read_tokens: None,
                        cache_write_tokens: None,
                        cost: None,
                    });
                }
                if turn.model.is_some() {
                    latest_model = turn.model.clone();
                }
                if turn.finish_reason.is_some() {
                    latest_stop_reason = turn.finish_reason.clone();
                }
                last_usage = latest_usage.clone();
                last_stop_reason = latest_stop_reason.clone();

                if turn.tool_calls.is_empty() {
                    let answer = turn.content.unwrap_or_default();
                    if let Some(session_run) = session_run {
                        session_run.append_assistant(
                            answer.clone(),
                            Some(LlmMetadata {
                                api: None,
                                provider: None,
                                model: latest_model,
                                usage: latest_usage.clone(),
                                stop_reason: latest_stop_reason.clone(),
                            }),
                        )?;
                        session_run.append_stop_finish(
                            step_index,
                            latest_usage.clone(),
                            last_stop_reason.clone(),
                        )?;
                    }
                    event_emitter.emit(on_event, AgentEvent::finished(Some(answer.clone())))?;
                    return Ok(AgentRun {
                        question,
                        steps,
                        final_answer: answer,
                    });
                }

                let api_calls: Vec<ChatAssistantToolCall> = turn
                    .tool_calls
                    .iter()
                    .map(|c| ChatAssistantToolCall {
                        id: c.id.clone(),
                        call_type: String::from("function"),
                        function: ChatAssistantToolFunctionBody {
                            name: c.name.clone(),
                            arguments: c.arguments.clone(),
                        },
                    })
                    .collect();

                messages.push(ChatMessage::assistant_tool_use(
                    turn.content
                        .as_ref()
                        .map(|text| ChatMessageContent::text(text.clone())),
                    api_calls,
                ));

                let mut round = AgentToolRound {
                    tool_calls: Vec::new(),
                };

                for call in &turn.tool_calls {
                    event_emitter.emit(
                        on_event,
                        AgentEvent::tool_call(
                            call.id.clone(),
                            Some(call.name.clone()),
                            Some(call.arguments.clone()),
                        )
                        .with_metadata("step", step_index.to_string())
                        .with_metadata("tool_name", call.name.clone()),
                    )?;

                    if let Some(session_run) = session_run {
                        session_run.append_tool_call(
                            call.arguments.clone(),
                            Some(call.id.clone()),
                            Some(call.name.clone()),
                        )?;
                    }

                    let (output, is_error) = match tools.get(&call.name) {
                        None => {
                            let observation = format!(
                                "Error: tool not found: {} (no such tool is available)",
                                call.name
                            );
                            (observation, true)
                        }
                        Some(tool) => {
                            let mut progress_emit_error: Option<AgentError> = None;
                            let outcome = tool.call_with_updates(&call.arguments, &mut |update| {
                                if let Err(error) = event_emitter.emit(
                                    on_event,
                                    AgentEvent::tool_call_progress(
                                        call.id.clone(),
                                        update.message,
                                    )
                                    .with_metadata("step", step_index.to_string()),
                                ) {
                                    progress_emit_error.get_or_insert(error);
                                }
                            });

                            match outcome {
                                Ok(output) => {
                                    if let Some(error) = progress_emit_error {
                                        return Err(error);
                                    }
                                    (output, false)
                                }
                                Err(error) => {
                                    if let Some(error) = progress_emit_error {
                                        return Err(error);
                                    }
                                    (
                                        format!("Error: tool execution failed: {error}"),
                                        true,
                                    )
                                }
                            }
                        }
                    };

                    if let Some(session_run) = session_run {
                        session_run.append_tool_result(
                            output.clone(),
                            Some(call.id.clone()),
                            Some(call.name.clone()),
                            is_error,
                        )?;
                    }

                    event_emitter.emit(
                        on_event,
                        AgentEvent::tool_call_result(
                            call.id.clone(),
                            output.clone(),
                            is_error,
                        )
                        .with_metadata("tool_name", call.name.clone())
                        .with_metadata("step", step_index.to_string()),
                    )?;

                    round.tool_calls.push(RecordedToolCall {
                        id: call.id.clone(),
                        name: call.name.clone(),
                        arguments: call.arguments.clone(),
                        output: output.clone(),
                        is_error,
                    });

                    messages.push(ChatMessage::tool_result(
                        &call.id,
                        ChatMessageContent::text(output),
                    ));
                }

                if let Some(session_run) = session_run {
                    session_run.append_stop_tool_call(
                        step_index,
                        turn.tool_calls
                            .iter()
                            .map(|call| StopToolRef {
                                call_id: call.id.clone(),
                                tool_name: call.name.clone(),
                            })
                            .collect(),
                        latest_usage.clone(),
                        last_stop_reason.clone(),
                    )?;
                }

                steps.push(round);
            }

            Err(AgentError::MaxStepsExceeded(self.max_steps))
        })();

        if result.is_ok() {
            if let Some(session_run) = session_run {
                session_run.mark_completed()?;
            }
        }

        if let Err(error) = &result {
            if let Some(session_run) = session_run {
                session_run.append_stop_error(
                    last_step_index,
                    error.to_string(),
                    last_usage,
                    last_stop_reason,
                )?;
                session_run.mark_failed()?;
            }
            event_emitter.emit(on_event, AgentEvent::failed(error.to_string()))?;
        }

        result
    }

    fn build_initial_messages(
        &self,
        question: &str,
        history_messages: &[ChatMessage],
    ) -> Result<Vec<ChatMessage>, AgentError> {
        let system_text = compose_system_prompt(
            self.system_prompt.as_deref(),
            Some(tool_system_prompt().as_str()),
        );
        let mut messages = Vec::new();
        if !system_text.trim().is_empty() {
            messages.push(ChatMessage::system(ChatMessageContent::text(system_text)));
        }
        messages.extend(history_messages.iter().cloned());
        messages.push(ChatMessage::user(ChatMessageContent::text(question.to_string())));
        Ok(messages)
    }
}

#[derive(Clone)]
struct AgentEventEmitter {
    run_id: String,
    id_generator: Arc<dyn IdGenerator + Send + Sync>,
}

impl AgentEventEmitter {
    fn new(run_id: String, id_generator: Arc<dyn IdGenerator + Send + Sync>) -> Self {
        Self {
            run_id,
            id_generator,
        }
    }

    fn emit(
        &self,
        on_event: &mut dyn FnMut(AgentEvent),
        event: AgentEvent,
    ) -> Result<(), AgentError> {
        let message_id = self.id_generator.generate_id()?;
        on_event(
            event
                .with_run_id(self.run_id.clone())
                .with_message_id(message_id),
        );
        Ok(())
    }
}

fn build_history_chat_messages(
    history: &[ChatMessage],
    latest_input: &str,
    context_window: Option<u32>,
) -> Vec<ChatMessage> {
    if history.is_empty() {
        return Vec::new();
    }

    let available_history_tokens = available_history_tokens(context_window, latest_input);
    let history = trim_history_to_context_window(history, available_history_tokens);

    history.to_vec()
}

fn available_history_tokens(context_window: Option<u32>, latest_input: &str) -> Option<usize> {
    context_window.map(|context_window| {
        let context_window = context_window as usize;
        let latest_input_tokens = estimate_token_count(latest_input);
        context_window.saturating_sub(
            latest_input_tokens.saturating_add(DEFAULT_CONTEXT_WINDOW_RESERVE_TOKENS),
        )
    })
}

fn trim_history_to_context_window<'a>(
    history: &'a [ChatMessage],
    available_tokens: Option<usize>,
) -> &'a [ChatMessage] {
    let Some(mut remaining_tokens) = available_tokens else {
        return history;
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

    &history[start_index..]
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
        .saturating_add(message.tool_call_id.as_ref().map(|id| estimate_token_count(id)).unwrap_or(0))
}

fn estimate_token_count(text: &str) -> usize {
    let chars = text.chars().count();
    chars.max(1).div_ceil(4)
}

fn serialize_chat_turn(
    messages: &[ChatMessage],
    openai_tools: &[provider::ChatCompletionTool],
    step_index: usize,
) -> String {
    let tool_choice = (!openai_tools.is_empty()).then_some("auto");
    json!({
        "step": step_index,
        "messages": messages,
        "tools": openai_tools,
        "tool_choice": tool_choice,
    })
    .to_string()
}

#[cfg(test)]
mod tests;
