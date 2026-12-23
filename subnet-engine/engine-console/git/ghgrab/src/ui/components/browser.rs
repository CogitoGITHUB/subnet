use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, Paragraph},
    Frame,
};

use crate::github::{GitHubUrl, RepoItem};
use crate::ui::components::frame;
use crate::ui::theme::*;
use std::collections::HashMap;

pub struct BrowserState<'a> {
    pub items: &'a [RepoItem],
    pub current_url: Option<&'a GitHubUrl>,
    pub cursor: usize,
    pub scroll_offset: usize,
    pub status_msg: &'a str,
    pub is_downloading: bool,
    pub icon_mode: crate::ui::IconMode,
    pub folder_sizes: &'a HashMap<String, u64>,
    pub is_searching: bool,
    pub search_query: &'a str,
}

pub fn render(f: &mut Frame, area: Rect, state: &BrowserState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(3),
            if state.is_downloading {
                Constraint::Length(1)
            } else {
                Constraint::Length(0)
            },
            if state.is_searching {
                Constraint::Length(3)
            } else {
                Constraint::Length(0)
            },
            Constraint::Length(1),
        ])
        .split(area);

    let breadcrumb_text = if let Some(url) = state.current_url {
        format!(" {}/{} : {}", url.owner, url.repo, url.path)
    } else {
        " Loading...".to_string()
    };

    let header = Paragraph::new(breadcrumb_text)
        .block(frame::section("Repository", ACCENT_COLOR()))
        .style(Style::default().fg(FG_COLOR()).add_modifier(Modifier::BOLD));
    f.render_widget(header, chunks[0]);

    fn format_size(size: u64) -> String {
        if size < 1024 {
            format!("{} B", size)
        } else if size < 1024 * 1024 {
            format!("{:.1} KB", size as f64 / 1024.0)
        } else if size < 1024 * 1024 * 1024 {
            format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
        } else {
            format!("{:.1} GB", size as f64 / (1024.0 * 1024.0 * 1024.0))
        }
    }

    fn get_file_type(name: &str, is_dir: bool) -> String {
        if is_dir {
            "DIR".to_string()
        } else {
            name.rsplit('.')
                .next()
                .filter(|ext| !ext.is_empty() && ext.len() <= 5)
                .map(|ext| ext.to_uppercase())
                .unwrap_or_else(|| "FILE".to_string())
        }
    }

    let header_line = Line::from(vec![
        Span::styled("    ", Style::default().bg(BORDER_COLOR())),
        Span::styled(
            format!("{:<24}", "Name"),
            Style::default()
                .fg(FG_COLOR())
                .add_modifier(Modifier::BOLD)
                .bg(BORDER_COLOR()),
        ),
        Span::styled(
            format!("{:<6}", "Type"),
            Style::default()
                .fg(FG_COLOR())
                .add_modifier(Modifier::BOLD)
                .bg(BORDER_COLOR()),
        ),
        Span::styled(
            format!("{:>9}", "Size"),
            Style::default()
                .fg(FG_COLOR())
                .add_modifier(Modifier::BOLD)
                .bg(BORDER_COLOR()),
        ),
    ]);
    let header_item = ListItem::new(header_line).style(Style::default().bg(BORDER_COLOR()));

    let mut all_items = vec![header_item];

    let file_items: Vec<ListItem> = state
        .items
        .iter()
        .enumerate()
        .skip(state.scroll_offset)
        .map(|(idx, item)| {
            let is_selected = idx == state.cursor;

            let icon = match state.icon_mode {
                crate::ui::IconMode::Ascii => {
                    if item.is_dir() {
                        "[D] "
                    } else {
                        "[F] "
                    }
                }
                crate::ui::IconMode::Emoji => {
                    if item.is_dir() {
                        "📁 "
                    } else {
                        "📄 "
                    }
                }
                crate::ui::IconMode::NerdFont => {
                    if item.is_dir() {
                        "󰉋 "
                    } else {
                        "󰈔 "
                    }
                }
            };

            let mark = if item.selected {
                Span::styled("[●] ", Style::default().fg(SUCCESS_COLOR()))
            } else {
                Span::styled("[ ] ", Style::default().fg(BORDER_COLOR()))
            };

            let name_style = if is_selected {
                Style::default()
                    .fg(ACCENT_COLOR())
                    .add_modifier(Modifier::BOLD)
                    .bg(HIGHLIGHT_BG())
            } else if item.is_dir() {
                Style::default().fg(FOLDER_COLOR())
            } else {
                Style::default().fg(FG_COLOR())
            };

            let file_type = get_file_type(&item.name, item.is_dir());

            let size_display = if !item.is_dir() {
                item.actual_size()
                    .map(|s| format!("{:>9}", format_size(s)))
                    .unwrap_or_else(|| format!("{:>9}", "-"))
            } else {
                state
                    .folder_sizes
                    .get(&item.path)
                    .map(|s| format!("{:>9}", format_size(*s)))
                    .unwrap_or_else(|| format!("{:>9}", ""))
            };

            let source_name = if state.is_searching {
                &item.path
            } else {
                &item.name
            };

            let source_char_count = source_name.chars().count();
            let display_name = if source_char_count > 24 {
                if let Some(dot_pos) = source_name.rfind('.') {
                    let ext = &source_name[dot_pos..];
                    let name_part_chars = source_name[..dot_pos].chars().count();
                    if name_part_chars > 19 {
                        let truncated: String = source_name.chars().take(19).collect();
                        format!("{}..{}", truncated, ext)
                    } else {
                        source_name.clone()
                    }
                } else {
                    let truncated: String = source_name.chars().take(24).collect();
                    format!("{}..", truncated)
                }
            } else {
                source_name.clone()
            };

            let name_with_icon = format!("{}{}", icon, display_name);
            let name_display = format!("{:<24}", name_with_icon);

            let content = Line::from(vec![
                mark,
                Span::styled(name_display, name_style),
                Span::styled(
                    format!("{:<6}", file_type),
                    Style::default().fg(WARNING_COLOR()),
                ),
                Span::styled(size_display, Style::default().fg(BORDER_COLOR())),
            ]);

            let item = ListItem::new(content);
            if is_selected {
                item.style(Style::default().bg(HIGHLIGHT_BG()))
            } else {
                item
            }
        })
        .collect();

    all_items.extend(file_items);

    let list = List::new(all_items).block(frame::focused(
        &format!("Files ({})", state.items.len()),
        if state.is_downloading {
            WARNING_COLOR()
        } else {
            BORDER_COLOR()
        },
    ));
    f.render_widget(list, chunks[1]);

    if state.is_downloading {
        let status_text = if state.status_msg.is_empty() {
            "Starting download...".to_string()
        } else {
            state.status_msg.to_string()
        };

        let status = Paragraph::new(Line::from(vec![
            Span::styled(
                " ⬇ ",
                Style::default()
                    .fg(BG_COLOR())
                    .bg(SUCCESS_COLOR())
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                status_text,
                Style::default()
                    .fg(WARNING_COLOR())
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        f.render_widget(status, chunks[2]);
    }

    if state.is_searching {
        let search_bar = Paragraph::new(state.search_query.to_string())
            .block(frame::section("Search", SUCCESS_COLOR()));
        f.render_widget(search_bar, chunks[3]);
    }

    let sep = || Span::styled(" │ ", Style::default().fg(BORDER_COLOR()));
    let key =
        |k: &'static str, c| Span::styled(k, Style::default().fg(c).add_modifier(Modifier::BOLD));
    let help_spans = vec![
        key("h← t↓ n↑ s→", ACCENT_COLOR()),
        Span::styled(" Nav", Style::default().fg(BORDER_COLOR())),
        sep(),
        key("Enter", SUCCESS_COLOR()),
        Span::styled(" Open", Style::default().fg(BORDER_COLOR())),
        sep(),
        key("Space", WARNING_COLOR()),
        Span::styled(" Sel", Style::default().fg(BORDER_COLOR())),
        sep(),
        key("d", SUCCESS_COLOR()),
        Span::styled(" Get", Style::default().fg(BORDER_COLOR())),
        sep(),
        key("p", WARNING_COLOR()),
        Span::styled(" View", Style::default().fg(BORDER_COLOR())),
        sep(),
        key("h", ERROR_COLOR()),
        Span::styled(" Back", Style::default().fg(BORDER_COLOR())),
        sep(),
        key("q", ERROR_COLOR()),
        Span::styled(" Quit", Style::default().fg(BORDER_COLOR())),
    ];
    let help = Paragraph::new(Line::from(help_spans))
        .alignment(ratatui::layout::Alignment::Center)
        .style(Style::default().bg(BG_COLOR()));
    f.render_widget(help, chunks[4]);
}
