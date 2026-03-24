use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table, Wrap};
use ratatui::Frame;

use crate::app::{App, ChatRole};
use crate::event::LogLevel;

pub fn draw(frame: &mut Frame<'_>, app: &App) {
    let input_area = input_rect(frame.area());
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(85), Constraint::Percentage(15)])
        .split(frame.area());

    let main = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(outer[0]);

    let chat = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(80), Constraint::Percentage(20)])
        .split(main[0]);

    let info = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(main[1]);

    draw_chat_history(frame, chat[0], app);
    draw_input(frame, input_area, app);
    draw_status(frame, info[0], app);
    draw_storage(frame, info[1], app);
    draw_debug(frame, outer[1], app);
}

pub fn input_rect(area: Rect) -> Rect {
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(85), Constraint::Percentage(15)])
        .split(area);

    let main = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(outer[0]);

    let chat = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(80), Constraint::Percentage(20)])
        .split(main[0]);

    let info = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(40), Constraint::Percentage(60)])
        .split(main[1]);

    let _ = info;
    chat[1]
}

pub fn input_cursor_position(area: Rect, app: &App) -> (u16, u16) {
    let x = area
        .x
        .saturating_add(1)
        .saturating_add(app.input_buffer[..app.input_cursor].chars().count() as u16);
    let y = area.y.saturating_add(1);
    (x.min(area.right().saturating_sub(2)), y)
}

fn draw_chat_history(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let lines = app
        .chat_history
        .iter()
        .flat_map(|message| {
            let prefix = match message.role {
                ChatRole::User => Span::styled("You: ", Style::default().fg(Color::Cyan)),
                ChatRole::Assistant => Span::styled("Agent: ", Style::default().fg(Color::Green)),
                ChatRole::System => Span::styled("System: ", Style::default().fg(Color::Yellow)),
            };

            let body_style = if message.streaming {
                Style::default().add_modifier(Modifier::ITALIC)
            } else {
                Style::default()
            };

            vec![
                Line::from(vec![
                    prefix,
                    Span::styled(message.content.clone(), body_style),
                ]),
                Line::default(),
            ]
        })
        .collect::<Vec<_>>();

    let visible_height = area.height.saturating_sub(2) as usize;
    let scroll = lines.len().saturating_sub(visible_height) as u16;
    let paragraph = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title("Chat History"))
        .wrap(Wrap { trim: false })
        .scroll((scroll.saturating_sub(app.chat_scroll), 0));

    frame.render_widget(paragraph, area);
}

fn draw_input(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let footer = if app.pending_response {
        "Enter to send | waiting for agent..."
    } else {
        "Enter to send | /reset /help /quit"
    };

    let paragraph = Paragraph::new(app.input_buffer.as_str())
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Input")
                .title_bottom(footer),
        )
        .wrap(Wrap { trim: false });

    frame.render_widget(paragraph, area);
}

fn draw_status(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let lines = vec![
        Line::from(vec![
            Span::styled(
                "Session ID: ",
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw(app.session_id.as_str()),
        ]),
        Line::from(vec![
            Span::styled(
                "Agent Name: ",
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw(app.agent_name.as_str()),
        ]),
        Line::from(vec![
            Span::styled("Model: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(app.model_name.as_str()),
        ]),
        Line::from(vec![
            Span::styled(
                "Token Usage: ",
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw(app.token_usage.to_string()),
        ]),
        Line::from(vec![
            Span::styled("Status: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(if app.pending_response { "Busy" } else { "Idle" }),
        ]),
        Line::from(vec![
            Span::styled("Messages: ", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(app.chat_history.len().to_string()),
        ]),
        Line::from(vec![
            Span::styled(
                "Storage Rows: ",
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::raw(app.storage_list.len().to_string()),
        ]),
    ];

    let paragraph = Paragraph::new(lines)
        .block(Block::default().borders(Borders::ALL).title("Session Info"))
        .wrap(Wrap { trim: true });
    frame.render_widget(paragraph, area);
}

fn draw_storage(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let rows = app
        .storage_list
        .iter()
        .map(|item| {
            Row::new(vec![
                Cell::from(item.id.clone()),
                Cell::from(item.content.clone()),
                Cell::from(
                    item.token_count
                        .map(|count| count.to_string())
                        .unwrap_or_else(|| "-".to_string()),
                ),
                Cell::from(item.timestamp.clone()),
            ])
        })
        .collect::<Vec<_>>();

    let table = Table::new(
        rows,
        [
            Constraint::Length(12),
            Constraint::Percentage(48),
            Constraint::Length(8),
            Constraint::Length(10),
        ],
    )
    .header(
        Row::new(vec!["ID", "Content", "Tokens", "Time"])
            .style(Style::default().add_modifier(Modifier::BOLD)),
    )
    .block(Block::default().borders(Borders::ALL).title("Storage List"));

    frame.render_widget(table, area);
}

fn draw_debug(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let lines = app
        .debug_logs
        .iter()
        .flat_map(|entry| {
            let color = match entry.level {
                LogLevel::Info => Color::Gray,
                LogLevel::Error => Color::Red,
                LogLevel::Network => Color::Cyan,
            };

            vec![Line::from(vec![
                Span::styled(
                    format!("[{}] ", entry.timestamp),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(entry.message.clone(), Style::default().fg(color)),
            ])]
        })
        .collect::<Vec<_>>();

    let visible_height = area.height.saturating_sub(2) as usize;
    let scroll = lines.len().saturating_sub(visible_height) as u16;
    let paragraph = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Debug Event Stream"),
        )
        .wrap(Wrap { trim: false })
        .scroll((scroll.saturating_sub(app.debug_scroll), 0));

    frame.render_widget(paragraph, area);
}
