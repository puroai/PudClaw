mod api;
mod app;
mod event;
mod ui;
mod utils;

use std::error::Error;
use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::time::Duration;

use clap::Parser;
use crossterm::event::{
    poll, read, Event as CrosstermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use dotenvy::dotenv;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::api::{bootstrap, RuntimeOptions};
use crate::app::App;
use crate::event::BackendCommand;

#[derive(Debug, Parser, Clone)]
#[command(
    name = "agent-tui",
    about = "OpenCompany terminal UI for session-driven agent conversations"
)]
struct CliArgs {
    #[arg(long, help = "Required session id to open or create")]
    session_id: String,
    #[arg(long, help = "SQLite session storage path")]
    session_db: Option<std::path::PathBuf>,
    #[arg(long, help = "Optional title when a session record is first created")]
    session_title: Option<String>,
    #[arg(long = "config", help = "Load the agent JSON config file")]
    config: Option<std::path::PathBuf>,
    #[arg(long, help = "Override OPENCOMPANY_AI_MODEL")]
    model: Option<String>,
    #[arg(long, help = "Override OPENCOMPANY_AI_BASE_URL")]
    base_url: Option<String>,
    #[arg(long, help = "Override OPENCOMPANY_AI_API_KEY")]
    api_key: Option<String>,
    #[arg(long, help = "Override OPENCOMPANY_AI_PROVIDER")]
    provider_name: Option<String>,
    #[arg(long, help = "Optional system prompt")]
    system_prompt: Option<String>,
    #[arg(
        long,
        help = "Set the workspace root used by file tools; exec uses the host user environment"
    )]
    tool_root: Option<std::path::PathBuf>,
    #[arg(
        long,
        help = "Load MCP servers from a JSON config file and inject their tools"
    )]
    mcp_config: Option<std::path::PathBuf>,
    #[arg(long, help = "Override OPENCOMPANY_AI_TIMEOUT_SECS")]
    timeout_secs: Option<u64>,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let _ = dotenv();
    let args = CliArgs::parse();
    let options = RuntimeOptions::from_env_and_args(
        args.session_id,
        args.session_db,
        args.session_title,
        args.config,
        args.model,
        args.base_url,
        args.api_key,
        args.provider_name,
        args.system_prompt,
        args.tool_root,
        args.mcp_config,
        args.timeout_secs,
    )?;
    let bootstrap = bootstrap(options).await?;

    match panic::catch_unwind(AssertUnwindSafe(|| run_tui(bootstrap))) {
        Ok(result) => result,
        Err(_) => Err(String::from("agent-tui panicked").into()),
    }
}

fn run_tui(bootstrap: api::BackendBootstrap) -> Result<(), Box<dyn Error>> {
    let _guard = TerminalGuard::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    terminal.hide_cursor()?;

    let mut app = App::new(bootstrap.session_id, bootstrap.agent_name);
    let command_tx = bootstrap.command_tx;
    let mut ui_rx = bootstrap.ui_rx;

    command_tx.send(BackendCommand::Initialize)?;

    let result = loop {
        while let Ok(event) = ui_rx.try_recv() {
            app.apply_event(event);
        }

        terminal.draw(|frame| {
            ui::draw(frame, &app);
            if app.input_focused {
                let input_area = ui::input_rect(frame.area());
                let cursor = ui::input_cursor_position(input_area, &app);
                frame.set_cursor_position(cursor);
            }
        })?;

        if app.should_quit {
            break Ok(());
        }

        if poll(Duration::from_millis(50))? {
            match read()? {
                CrosstermEvent::Key(key) if key.kind == KeyEventKind::Press => {
                    handle_key_event(&mut app, &command_tx, key)?
                }
                CrosstermEvent::Resize(_, _) => {}
                _ => {}
            }
        }
    };

    let _ = command_tx.send(BackendCommand::Shutdown);
    terminal.show_cursor()?;
    result
}

fn handle_key_event(
    app: &mut App,
    command_tx: &std::sync::mpsc::Sender<BackendCommand>,
    key: KeyEvent,
) -> Result<(), Box<dyn Error>> {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        app.quit();
        return Ok(());
    }

    match key.code {
        KeyCode::Char('q') if app.input_buffer.is_empty() => app.quit(),
        KeyCode::Esc => app.quit(),
        KeyCode::Enter => {
            if let Some(input) = app.submit_input() {
                match input.as_str() {
                    "/quit" | "/exit" => app.quit(),
                    "/help" => app.push_system_message(
                        "Commands: /help shows help, /reset clears session history, /quit exits.",
                    ),
                    "/reset" => {
                        app.push_system_message("Resetting session...");
                        command_tx.send(BackendCommand::ResetSession)?;
                    }
                    _ => {
                        app.push_user_message(input.clone());
                        command_tx.send(BackendCommand::SendMessage(input))?;
                    }
                }
            }
        }
        KeyCode::Backspace => app.backspace(),
        KeyCode::Left => app.move_cursor_left(),
        KeyCode::Right => app.move_cursor_right(),
        KeyCode::Home => app.move_cursor_home(),
        KeyCode::End => app.move_cursor_end(),
        KeyCode::PageUp => {
            app.chat_scroll = app.chat_scroll.saturating_add(1);
        }
        KeyCode::PageDown => {
            app.chat_scroll = app.chat_scroll.saturating_sub(1);
        }
        KeyCode::Char(ch) if !key.modifiers.contains(KeyModifiers::CONTROL) => app.insert_char(ch),
        _ => {}
    }

    Ok(())
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<Self, Box<dyn Error>> {
        enable_raw_mode()?;
        execute!(io::stdout(), EnterAlternateScreen)?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

#[cfg(test)]
mod tests;
