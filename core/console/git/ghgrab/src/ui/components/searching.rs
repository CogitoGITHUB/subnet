use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

use crate::ui::theme::*;

pub fn render(f: &mut Frame, area: Rect, frame_count: u64, status_msg: &str) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(6),
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(area);

    let header_lines = vec![
        Line::from(Span::styled(
            "  ██████╗ ██╗  ██╗ ██████╗ ██████╗  █████╗ ██████╗ ",
            Style::default()
                .fg(ACCENT_COLOR())
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            " ██╔════╝ ██║  ██║██╔════╝ ██╔══██╗██╔══██╗██╔══██╗",
            Style::default()
                .fg(ACCENT_COLOR())
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            " ██║  ███╗███████║██║  ███╗██████╔╝███████║██████╔╝",
            Style::default()
                .fg(ACCENT_COLOR())
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            " ██║   ██║██╔══██║██║   ██║██╔══██╗██╔══██║██╔══██╗",
            Style::default()
                .fg(ACCENT_COLOR())
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            " ╚██████╔╝██║  ██║╚██████╔╝██║  ██║██║  ██║██████╔╝",
            Style::default()
                .fg(ACCENT_COLOR())
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "  ╚═════╝ ╚═╝  ╚═╝ ╚═════╝ ╚═╝  ╚═╝╚═╝  ╚═╝╚═════╝ ",
            Style::default()
                .fg(ACCENT_COLOR())
                .add_modifier(Modifier::BOLD),
        )),
    ];
    let header = Paragraph::new(header_lines)
        .alignment(Alignment::Center)
        .style(Style::default().bg(BG_COLOR()));
    f.render_widget(header, rows[1]);

    let msg = if status_msg.is_empty() {
        "Searching Repository..."
    } else {
        status_msg
    };
    let status = Paragraph::new(Span::styled(
        msg,
        Style::default()
            .fg(FG_COLOR())
            .add_modifier(Modifier::ITALIC),
    ))
    .alignment(Alignment::Center)
    .style(Style::default().bg(BG_COLOR()));
    f.render_widget(status, rows[2]);

    let spinner_frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let frame_idx = (frame_count / 2) as usize % spinner_frames.len();
    let spinner = Paragraph::new(Span::styled(
        spinner_frames[frame_idx],
        Style::default()
            .fg(ACCENT_COLOR())
            .add_modifier(Modifier::BOLD),
    ))
    .alignment(Alignment::Center)
    .style(Style::default().bg(BG_COLOR()));
    f.render_widget(spinner, rows[3]);
}
