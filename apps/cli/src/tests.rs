use clap::Parser;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{handle_key_event, App, BackendCommand, CliArgs};

#[test]
fn clap_requires_session_id() {
    let result = CliArgs::try_parse_from(["agent-tui"]);

    assert!(result.is_err());
}

#[test]
fn help_command_stays_in_chat() {
    let (tx, _rx) = std::sync::mpsc::channel::<BackendCommand>();
    let mut app = App::new("sess", "agent");
    app.input_buffer = String::from("/help");
    app.input_cursor = app.input_buffer.len();

    handle_key_event(
        &mut app,
        &tx,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    )
    .unwrap();

    assert_eq!(app.chat_history.len(), 1);
}
