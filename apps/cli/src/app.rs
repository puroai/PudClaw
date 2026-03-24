use crate::event::{HistoryMessageRole, LogEntry, SessionInfo, StorageItem, UiEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    User,
    Assistant,
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    pub streaming: bool,
}

#[derive(Debug)]
pub struct App {
    pub session_id: String,
    pub agent_name: String,
    pub model_name: String,
    pub token_usage: u32,
    pub chat_history: Vec<ChatMessage>,
    pub input_buffer: String,
    pub input_cursor: usize,
    pub input_focused: bool,
    pub storage_list: Vec<StorageItem>,
    pub debug_logs: Vec<LogEntry>,
    pub chat_scroll: u16,
    pub debug_scroll: u16,
    pub pending_response: bool,
    pub should_quit: bool,
    pub status_message: Option<String>,
}

impl App {
    pub fn new(session_id: impl Into<String>, agent_name: impl Into<String>) -> Self {
        Self {
            session_id: session_id.into(),
            agent_name: agent_name.into(),
            model_name: String::from("unknown"),
            token_usage: 0,
            chat_history: Vec::new(),
            input_buffer: String::new(),
            input_cursor: 0,
            input_focused: true,
            storage_list: Vec::new(),
            debug_logs: Vec::new(),
            chat_scroll: 0,
            debug_scroll: 0,
            pending_response: false,
            should_quit: false,
            status_message: None,
        }
    }

    pub fn insert_char(&mut self, ch: char) {
        self.input_buffer.insert(self.input_cursor, ch);
        self.input_cursor += ch.len_utf8();
    }

    pub fn backspace(&mut self) {
        if self.input_cursor == 0 {
            return;
        }

        if let Some((index, _)) = self.input_buffer[..self.input_cursor].char_indices().last() {
            self.input_buffer.drain(index..self.input_cursor);
            self.input_cursor = index;
        }
    }

    pub fn move_cursor_left(&mut self) {
        if self.input_cursor == 0 {
            return;
        }

        if let Some((index, _)) = self.input_buffer[..self.input_cursor].char_indices().last() {
            self.input_cursor = index;
        }
    }

    pub fn move_cursor_right(&mut self) {
        if self.input_cursor >= self.input_buffer.len() {
            return;
        }

        let mut iter = self.input_buffer[self.input_cursor..].char_indices();
        let _ = iter.next();
        if let Some((next, _)) = iter.next() {
            self.input_cursor += next;
        } else {
            self.input_cursor = self.input_buffer.len();
        }
    }

    pub fn move_cursor_home(&mut self) {
        self.input_cursor = 0;
    }

    pub fn move_cursor_end(&mut self) {
        self.input_cursor = self.input_buffer.len();
    }

    pub fn submit_input(&mut self) -> Option<String> {
        let input = self.input_buffer.trim().to_string();
        if input.is_empty() {
            return None;
        }

        self.input_buffer.clear();
        self.input_cursor = 0;
        Some(input)
    }

    pub fn push_user_message(&mut self, message: impl Into<String>) {
        self.chat_history.push(ChatMessage {
            role: ChatRole::User,
            content: message.into(),
            streaming: false,
        });
        self.chat_scroll = 0;
    }

    pub fn push_system_message(&mut self, message: impl Into<String>) {
        self.chat_history.push(ChatMessage {
            role: ChatRole::System,
            content: message.into(),
            streaming: false,
        });
        self.chat_scroll = 0;
    }

    pub fn quit(&mut self) {
        self.should_quit = true;
    }

    pub fn apply_event(&mut self, event: UiEvent) {
        match event {
            UiEvent::DebugLog(entry) => {
                self.debug_logs.push(entry);
            }
            UiEvent::SessionInfo(SessionInfo {
                session_id,
                agent_name,
                model_name,
                token_usage,
                storage_count: _,
                pending,
            }) => {
                self.session_id = session_id;
                self.agent_name = agent_name;
                self.model_name = model_name;
                if token_usage > 0 || self.token_usage == 0 {
                    self.token_usage = token_usage;
                }
                self.pending_response = pending;
            }
            UiEvent::ChatHistoryLoaded(history) => {
                self.chat_history = history
                    .into_iter()
                    .map(|(role, content)| ChatMessage {
                        role: match role {
                            HistoryMessageRole::User => ChatRole::User,
                            HistoryMessageRole::Assistant => ChatRole::Assistant,
                            HistoryMessageRole::System => ChatRole::System,
                        },
                        content,
                        streaming: false,
                    })
                    .collect();
                self.chat_scroll = 0;
            }
            UiEvent::TokenUsage(total) => {
                self.token_usage = total;
            }
            UiEvent::AssistantResponseDelta(delta) => {
                if let Some(last) = self.chat_history.last_mut() {
                    if last.role == ChatRole::Assistant && last.streaming {
                        last.content.push_str(&delta);
                        self.chat_scroll = 0;
                        return;
                    }
                }

                self.chat_history.push(ChatMessage {
                    role: ChatRole::Assistant,
                    content: delta,
                    streaming: true,
                });
                self.chat_scroll = 0;
            }
            UiEvent::AssistantResponseComplete(answer) => {
                if let Some(last) = self.chat_history.last_mut() {
                    if last.role == ChatRole::Assistant && last.streaming {
                        if last.content.is_empty() {
                            last.content = answer;
                        } else {
                            last.content = answer;
                        }
                        last.streaming = false;
                        self.chat_scroll = 0;
                        return;
                    }
                }

                self.chat_history.push(ChatMessage {
                    role: ChatRole::Assistant,
                    content: answer,
                    streaming: false,
                });
                self.chat_scroll = 0;
            }
            UiEvent::StorageRefresh(items) => {
                self.storage_list = items;
            }
            UiEvent::Busy(busy) => {
                self.pending_response = busy;
            }
            UiEvent::Error(message) => {
                self.status_message = Some(message.clone());
                self.push_system_message(format!("Error: {message}"));
            }
            UiEvent::ResetCompleted => {
                self.chat_history.clear();
                self.chat_scroll = 0;
                self.storage_list.clear();
                self.token_usage = 0;
                self.status_message = Some(String::from("Session reset"));
            }
        }
    }
}

#[cfg(test)]
mod tests;
