use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
    Frame,
};

use crate::ui::components::frame;
use crate::ui::theme::*;

pub fn render(
    f: &mut Frame,
    area: Rect,
    input_text: &str,
    url_cursor: usize,
    status_msg: &str,
    cursor_visible: bool,
) {
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(6),
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(4),
            Constraint::Length(1),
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

    let desc_text = Line::from(Span::styled(
        "Download any file or folder from GitHub, GitLab, Codeberg and more. No full clones.",
        Style::default()
            .fg(FG_COLOR())
            .add_modifier(Modifier::ITALIC),
    ));
    let desc = Paragraph::new(desc_text)
        .alignment(Alignment::Center)
        .style(Style::default().bg(BG_COLOR()));
    f.render_widget(desc, rows[2]);

    let display_content = if input_text.is_empty() {
        if cursor_visible {
            Line::from(vec![
                Span::styled("_", Style::default().fg(FG_COLOR())),
                Span::styled(
                    " (Press Tab to auto-fill GitHub URL)",
                    Style::default()
                        .fg(BORDER_COLOR())
                        .add_modifier(Modifier::ITALIC),
                ),
            ])
        } else {
            Line::from(vec![
                Span::styled(" ", Style::default().fg(FG_COLOR())),
                Span::styled(
                    " (Press Tab to auto-fill GitHub URL)",
                    Style::default()
                        .fg(BORDER_COLOR())
                        .add_modifier(Modifier::ITALIC),
                ),
            ])
        }
    } else if cursor_visible {
        let mut s = input_text.to_string();
        if url_cursor >= s.chars().count() {
            s.push('_');
        } else {
            let start = s.char_indices().nth(url_cursor).map(|(i, _)| i).unwrap();
            let end = s
                .char_indices()
                .nth(url_cursor + 1)
                .map(|(i, _)| i)
                .unwrap_or(s.len());
            s.replace_range(start..end, "_");
        }
        Line::from(Span::raw(s))
    } else {
        Line::from(Span::raw(input_text.to_string()))
    };

    let input = Paragraph::new(display_content)
        .block(frame::section("Enter URL or Search", ACCENT_COLOR()))
        .style(Style::default().fg(FG_COLOR()));
    f.render_widget(input, rows[3]);

    let instructions = vec![
        Line::from(vec![
            Span::styled(
                "Examples",
                Style::default()
                    .fg(SUCCESS_COLOR())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" (paste any of these):", Style::default().fg(FG_COLOR())),
        ]),
        Line::from(vec![
            Span::styled("  1. ", Style::default().fg(BORDER_COLOR())),
            Span::styled(
                "https://github.com/rust-lang/rust/tree/master/src/tools",
                Style::default().fg(ACCENT_COLOR()),
            ),
        ]),
        Line::from(vec![
            Span::styled("  2. ", Style::default().fg(BORDER_COLOR())),
            Span::styled(
                "https://codeberg.org/user/repo/src/branch/main/folder",
                Style::default().fg(ACCENT_COLOR()),
            ),
        ]),
        Line::from(vec![
            Span::styled("  3. ", Style::default().fg(BORDER_COLOR())),
            Span::styled(
                "https://gitlab.com/user/repo/-/tree/main/folder",
                Style::default().fg(ACCENT_COLOR()),
            ),
        ]),
        Line::from(vec![
            Span::styled(
                "Tip: ",
                Style::default()
                    .fg(WARNING_COLOR())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "GitHub, GitLab, Codeberg, Gitea, Forgejo and self-hosted",
                Style::default()
                    .fg(FG_COLOR())
                    .add_modifier(Modifier::ITALIC),
            ),
        ]),
    ];

    let info = Paragraph::new(instructions)
        .alignment(Alignment::Left)
        .block(frame::section("Examples", BORDER_COLOR()))
        .wrap(Wrap { trim: false });
    f.render_widget(info, rows[5]);

    let controls = vec![Line::from(vec![
        Span::styled(
            "Enter",
            Style::default()
                .fg(SUCCESS_COLOR())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" Start", Style::default().fg(FG_COLOR())),
        Span::styled("  │  ", Style::default().fg(BORDER_COLOR())),
        Span::styled(
            "Esc",
            Style::default()
                .fg(ERROR_COLOR())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" Quit", Style::default().fg(FG_COLOR())),
    ])];
    let controls_widget = Paragraph::new(controls)
        .alignment(Alignment::Center)
        .style(Style::default().bg(BG_COLOR()));
    f.render_widget(controls_widget, rows[6]);

    if !status_msg.is_empty() {
        let status_row = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(0), Constraint::Length(1)])
            .split(area);

        let status = Paragraph::new(format!(" {}", status_msg))
            .style(Style::default().fg(ERROR_COLOR()).bg(BG_COLOR()));
        f.render_widget(status, status_row[1]);
    }
}
