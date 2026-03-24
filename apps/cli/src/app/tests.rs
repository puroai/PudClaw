use crate::event::{HistoryMessageRole, UiEvent};

use super::{App, ChatRole};

#[test]
fn input_editor_inserts_and_deletes_text() {
    let mut app = App::new("session", "agent");

    app.insert_char('h');
    app.insert_char('i');
    app.move_cursor_left();
    app.backspace();

    assert_eq!(app.input_buffer, "i");
    assert_eq!(app.input_cursor, 0);
}

#[test]
fn assistant_deltas_update_streaming_message() {
    let mut app = App::new("session", "agent");

    app.apply_event(UiEvent::AssistantResponseDelta(String::from("hel")));
    app.apply_event(UiEvent::AssistantResponseDelta(String::from("lo")));
    app.apply_event(UiEvent::AssistantResponseComplete(String::from("hello")));

    assert_eq!(app.chat_history.len(), 1);
    assert_eq!(app.chat_history[0].role, ChatRole::Assistant);
    assert_eq!(app.chat_history[0].content, "hello");
    assert!(!app.chat_history[0].streaming);
}

#[test]
fn chat_history_loaded_replaces_current_messages() {
    let mut app = App::new("session", "agent");
    app.push_user_message("stale");
    app.chat_scroll = 7;

    app.apply_event(UiEvent::ChatHistoryLoaded(vec![(
        HistoryMessageRole::System,
        String::from("loaded"),
    )]));

    assert_eq!(app.chat_history.len(), 1);
    assert_eq!(app.chat_history[0].role, ChatRole::System);
    assert_eq!(app.chat_history[0].content, "loaded");
    assert_eq!(app.chat_scroll, 0);
}

#[test]
fn app_keeps_latest_message_visible_after_new_messages() {
    let mut app = App::new("session", "agent");
    app.chat_scroll = 5;
    app.push_user_message("hello");
    assert_eq!(app.chat_scroll, 0);

    app.chat_scroll = 3;
    app.push_system_message("notice");
    assert_eq!(app.chat_scroll, 0);

    app.chat_scroll = 2;
    app.apply_event(UiEvent::AssistantResponseDelta(String::from("partial")));
    assert_eq!(app.chat_scroll, 0);

    app.chat_scroll = 4;
    app.apply_event(UiEvent::AssistantResponseComplete(String::from("done")));
    assert_eq!(app.chat_scroll, 0);
}

#[test]
fn zero_value_session_info_does_not_clear_live_token_counter() {
    let mut app = App::new("session", "agent");
    app.token_usage = 8;

    app.apply_event(UiEvent::SessionInfo(crate::event::SessionInfo {
        session_id: String::from("session"),
        agent_name: String::from("agent"),
        model_name: String::from("model"),
        token_usage: 0,
        storage_count: 0,
        pending: false,
    }));

    assert_eq!(app.token_usage, 8);
}
