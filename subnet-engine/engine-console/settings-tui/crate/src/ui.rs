//! Drawing the three tabs.

use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Tabs, Wrap};

use crate::app::{App, Tab, OPENCODE_ACTIONS, PROFILES_ACTIONS};
use crate::settings::{self, GROUPS, row};
use crate::style::{ROLES, rgb_of, value_of};

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(app.theme.bg)),
        area,
    );
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area);
    draw_tabs(frame, app, chunks[0]);
    match app.tab {
        Tab::Styles => draw_styles(frame, app, chunks[1]),
        Tab::Settings => draw_settings(frame, app, chunks[1]),
        Tab::Profiles => draw_profiles(frame, app, chunks[1]),
        Tab::Opencode => draw_opencode(frame, app, chunks[1]),
    }
    draw_status(frame, app, chunks[2]);
}

fn dim(app: &App) -> Style {
    Style::default().fg(app.theme.dim).bg(app.theme.bg)
}

fn text(app: &App) -> Style {
    Style::default().fg(app.theme.text).bg(app.theme.bg)
}

fn error(app: &App) -> Style {
    Style::default().fg(app.theme.error).bg(app.theme.bg)
}

fn block<'a>(app: &App, title: &'a str) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(dim(app))
        .title_style(text(app))
        .style(Style::default().bg(app.theme.bg).fg(app.theme.text))
}

fn draw_tabs(frame: &mut Frame, app: &App, area: Rect) {
    let titles =
        ["Styles", "Settings", "Profiles", "OpenCode"].map(|title| Line::from(format!(" {title} ")));
    let selected = match app.tab {
        Tab::Styles => 0,
        Tab::Settings => 1,
        Tab::Profiles => 2,
        Tab::Opencode => 3,
    };
    let tabs = Tabs::new(titles)
        .select(selected)
        .style(dim(app))
        .highlight_style(text(app).add_modifier(Modifier::BOLD | Modifier::UNDERLINED))
        .divider(" ");
    frame.render_widget(tabs, area);
}

fn draw_styles(frame: &mut Frame, app: &App, area: Rect) {
    let (list_area, preview_area) = if area.width >= 80 {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(35), Constraint::Percentage(65)])
            .split(area);
        (chunks[0], chunks[1])
    } else {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
            .split(area);
        (chunks[0], chunks[1])
    };
    draw_theme_list(frame, app, list_area);
    draw_preview(frame, app, preview_area);
}

fn draw_theme_list(frame: &mut Frame, app: &App, area: Rect) {
    let items: Vec<ListItem> = app
        .themes
        .iter()
        .map(|name| {
            let active = app.active.as_deref() == Some(name.as_str());
            let marker = if active { " ●" } else { "" };
            let style = if active { text(app) } else { dim(app) };
            ListItem::new(Line::from(Span::styled(format!(" {name}{marker}"), style)))
        })
        .collect();
    let list = List::new(items)
        .block(block(app, "themes"))
        .highlight_symbol("▸")
        .highlight_style(
            Style::default()
                .fg(app.theme.text)
                .bg(app.theme.bg)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED),
        );
    let mut state = ListState::default();
    if !app.themes.is_empty() {
        state.select(Some(app.style_sel.min(app.themes.len() - 1)));
    }
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_preview(frame: &mut Frame, app: &App, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();
    let selected = app
        .style_dir
        .as_deref()
        .and_then(|dir| app.themes.get(app.style_sel).map(|name| (dir, name)));
    match selected {
        None => lines.push(Line::from(Span::styled("no theme to preview", error(app)))),
        Some((dir, name)) => {
            let file = dir.join(format!("{name}.style"));
            let active = app.active.as_deref() == Some(name.as_str());
            lines.push(Line::from(vec![
                Span::styled(name.clone(), text(app).add_modifier(Modifier::BOLD)),
                Span::styled(if active { "  (active)" } else { "" }, dim(app)),
            ]));
            lines.push(Line::default());
            for role in ROLES {
                let value = value_of(&file, role).unwrap_or_default();
                lines.push(Line::from(Span::styled(
                    role,
                    text(app).add_modifier(Modifier::BOLD),
                )));
                if value.is_empty() || value == "none" {
                    lines.push(Line::from(Span::styled(
                        "  none (terminal default)",
                        dim(app),
                    )));
                    lines.push(Line::default());
                    continue;
                }
                match rgb_of(&value) {
                    None => lines.push(Line::from(Span::styled(
                        format!("  bad value: {value}"),
                        error(app),
                    ))),
                    Some((red, green, blue)) => {
                        let color = Color::Rgb(red, green, blue);
                        lines.push(Line::from(Span::styled(
                            "            ",
                            Style::default().bg(color),
                        )));
                        lines.push(Line::from(Span::styled(format!("  {value}"), dim(app))));
                        lines.push(Line::from(Span::styled(
                            format!("  rgb({red}, {green}, {blue})"),
                            dim(app),
                        )));
                        if role != "bg" {
                            lines.push(Line::from(Span::styled(
                                "  The quick brown fox",
                                Style::default().fg(color),
                            )));
                        }
                    }
                }
                lines.push(Line::default());
            }
        }
    }
    let preview = Paragraph::new(lines)
        .block(block(app, "preview"))
        .wrap(Wrap { trim: false });
    frame.render_widget(preview, area);
}

fn draw_settings(frame: &mut Frame, app: &App, area: Rect) {
    let width = area.width.saturating_sub(1).clamp(44, 78) as usize;
    let (lines, selected_line) = settings_lines(app, width);
    let height = area.height as usize;
    let offset = selected_line
        .saturating_sub(height / 2)
        .min(lines.len().saturating_sub(height));
    let paragraph = Paragraph::new(lines)
        .style(Style::default().bg(app.theme.bg))
        .scroll((offset as u16, 0));
    frame.render_widget(paragraph, area);
}

/// The settings tab's lines and the line of the selected row.
fn settings_lines(app: &App, width: usize) -> (Vec<Line<'static>>, usize) {
    let Some(settings) = app.settings.as_ref() else {
        return (
            vec![Line::from(Span::styled(
                "run from the console folder, settings file not found",
                error(app),
            ))],
            0,
        );
    };
    let selected = app.order.get(app.settings_sel).copied().unwrap_or_default();
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled(
            " RUN settings",
            Style::default()
                .fg(app.theme.text)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  master view", Style::default().fg(app.theme.dim)),
    ]));
    let mut selected_line = 0;
    let desc_width = width.saturating_sub(37);
    for (group, keys) in GROUPS {
        let head = format!("─ {group} ");
        let mut header = String::from("╭");
        header.push_str(&head);
        header.push_str(&"─".repeat(width.saturating_sub(2 + head.chars().count())));
        header.push('╮');
        lines.push(Line::from(Span::styled(
            header,
            Style::default().fg(app.theme.dim),
        )));
        for &key in keys {
            let Some(row) = row(key) else {
                continue;
            };
            let on = key == selected;
            if on {
                selected_line = lines.len();
            }
            let label_style = if on {
                Style::default()
                    .fg(app.theme.text)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.dim)
            };
            let value_style = if on {
                Style::default()
                    .fg(app.theme.text)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.text)
            };
            let marker = if on { "▸ " } else { "  " };
            let label = format!("{marker}{:<11}", row.label);
            let bar = match (row.min, row.max) {
                (Some(min), Some(max)) => settings::bar(settings.num(key), min, max, 10),
                _ => " ".repeat(10),
            };
            let mut value = match (&app.editing, on) {
                (Some(buf), true) => format!("{buf}_"),
                _ => settings.value(key).to_string(),
            };
            value = pad(&value, 9);
            lines.push(Line::from(vec![
                Span::styled("│ ", Style::default().fg(app.theme.dim)),
                Span::styled(label, label_style),
                Span::styled(pad(&bar, 11), label_style),
                Span::styled(value, value_style),
                Span::styled(
                    pad(row.description, desc_width),
                    Style::default().fg(app.theme.dim),
                ),
                Span::styled(" │", Style::default().fg(app.theme.dim)),
            ]));
        }
        let footer = format!("╰{}╯", "─".repeat(width.saturating_sub(2)));
        lines.push(Line::from(Span::styled(
            footer,
            Style::default().fg(app.theme.dim),
        )));
    }
    (lines, selected_line)
}

fn pad(value: &str, width: usize) -> String {
    let mut padded: String = value.chars().take(width).collect();
    let len = padded.chars().count();
    padded.push_str(&" ".repeat(width.saturating_sub(len)));
    padded
}

/// The Profiles tab: what can be asked of the identity server, and what it
/// answered.
fn draw_profiles(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(8)])
        .split(area);
    let items: Vec<ListItem> = PROFILES_ACTIONS
        .iter()
        .enumerate()
        .map(|(index, (action, meaning))| {
            let on = index == app.profiles_sel;
            let style = if on {
                text(app).add_modifier(Modifier::BOLD)
            } else {
                dim(app)
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {:<11}", action), style),
                Span::styled(format!(" {meaning}"), dim(app)),
            ]))
        })
        .collect();
    let list = List::new(items)
        .block(block(app, "profiles and identity"))
        .highlight_symbol("▸")
        .highlight_style(
            Style::default()
                .fg(app.theme.text)
                .bg(app.theme.bg)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED),
        );
    let mut state = ListState::default();
    if !PROFILES_ACTIONS.is_empty() {
        state.select(Some(app.profiles_sel.min(PROFILES_ACTIONS.len() - 1)));
    }
    frame.render_stateful_widget(list, chunks[0], &mut state);

    let status = Paragraph::new(vec![
        Line::from(Span::styled(
            " answer",
            text(app).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(format!(" {}", app.profiles_status), text(app))),
        Line::default(),
        Line::from(Span::styled(
            " One identity server serves every shell; console-server starts it on demand.",
            dim(app),
        )),
    ])
    .block(block(app, "status"))
    .wrap(Wrap { trim: false });
    frame.render_widget(status, chunks[1]);
}

/// The OpenCode tab: the actions on the background server, and what it said.
fn draw_opencode(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(7)])
        .split(area);
    let items: Vec<ListItem> = OPENCODE_ACTIONS
        .iter()
        .enumerate()
        .map(|(index, (action, meaning))| {
            let on = index == app.opencode_sel;
            let style = if on {
                text(app).add_modifier(Modifier::BOLD)
            } else {
                dim(app)
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {:<8}", action), style),
                Span::styled(format!(" {meaning}"), dim(app)),
            ]))
        })
        .collect();
    let list = List::new(items)
        .block(block(app, "opencode server"))
        .highlight_symbol("▸")
        .highlight_style(
            Style::default()
                .fg(app.theme.text)
                .bg(app.theme.bg)
                .add_modifier(Modifier::BOLD | Modifier::REVERSED),
        );
    let mut state = ListState::default();
    if !OPENCODE_ACTIONS.is_empty() {
        state.select(Some(app.opencode_sel.min(OPENCODE_ACTIONS.len() - 1)));
    }
    frame.render_stateful_widget(list, chunks[0], &mut state);

    let status = Paragraph::new(vec![
        Line::from(Span::styled(
            " status",
            text(app).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(format!(" {}", app.opencode_status), text(app))),
        Line::default(),
        Line::from(Span::styled(
            " One server serves every shell, the editor and this TUI.",
            dim(app),
        )),
    ])
    .block(block(app, "status"))
    .wrap(Wrap { trim: false });
    frame.render_widget(status, chunks[1]);
}

fn draw_status(frame: &mut Frame, app: &App, area: Rect) {
    let (help, status) = match app.tab {
        Tab::Styles => (" enter set  ↑↓ move  tab switch  q quit", &app.style_status),
        Tab::Settings => (
            " h t move  n s change  enter type  e hide  tab switch  q quit",
            &app.settings_status,
        ),
        Tab::Profiles => (
            " j k move  enter ask  tab switch  q quit",
            &app.profiles_status,
        ),
        Tab::Opencode => (
            " j k move  enter run  tab switch  q quit",
            &app.opencode_status,
        ),
    };
    let status_style = if status.starts_with("not running")
        || status.starts_with("could not")
        || status.starts_with("no server at")
        || status.starts_with("identity server is not running")
        || status.starts_with("opencode not found")
        || status == "not a number"
        || status.starts_with("no theme")
    {
        error(app)
    } else {
        text(app)
    };
    let line = Line::from(vec![
        Span::styled(help, dim(app)),
        Span::styled(format!("  {status}"), status_style),
    ]);
    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(app.theme.bg)),
        area,
    );
}
