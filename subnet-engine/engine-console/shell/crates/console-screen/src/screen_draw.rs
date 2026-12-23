use crate::box_frame::BoxFrame;
use crate::history_view::format_age;
use crate::input_state::{InputState, Mode};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::time::{SystemTime, UNIX_EPOCH};

/// The input row is always a box: top edge, one text row, bottom edge.
pub const INPUT_HEIGHT: u16 = 3;

/// Rows and columns the bar owns on the four edges of the screen.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reserve {
    pub top: u16,
    pub bottom: u16,
    pub left: u16,
    pub right: u16,
}

enum Item {
    Card(BoxFrame, Style, bool, String, usize),
    Text(String),
}

fn wrap_box_rows(rows: &[String], limit: usize) -> Vec<String> {
    let size = limit.max(1);
    let mut wrapped: Vec<String> = Vec::new();
    for row in rows {
        let letters: Vec<char> = row.chars().collect();
        if letters.is_empty() {
            wrapped.push(String::new());
            continue;
        }
        for piece in letters.chunks(size) {
            wrapped.push(piece.iter().collect());
        }
    }
    wrapped
}

/// The standalone headless screen: bar at the bottom, boxes above it.
pub fn draw_screen(frame: &mut Frame, state: &InputState) {
    let full = frame.area();
    let bar = standalone_bar(state, full);
    let plan = crate::bar_model::BarPlan {
        bottom: bar.clone(),
        ..Default::default()
    };
    frame.render_widget(crate::bar_model::BarWidget { plan: &plan }, full);
    let _ = draw_content(
        frame,
        state,
        Reserve {
            bottom: bar.len() as u16,
            ..Reserve::default()
        },
    );
}

fn standalone_bar(state: &InputState, full: Rect) -> Vec<String> {
    if state.mode == Mode::Ai {
        return Vec::new();
    }
    let in_flow = !state.pairs.is_empty();
    if !in_flow && state.mode != Mode::Search {
        crate::status_bar::status_lines(full.width as usize, full.height as usize / 3)
    } else if in_flow {
        Vec::new()
    } else {
        crate::bar_view::bar_lines(
            state,
            full.width as usize,
            full.height,
            INPUT_HEIGHT + search_box_height(state, full.height.saturating_sub(INPUT_HEIGHT)),
        )
    }
}

/// Draw the output boxes, the search box and the boxed input row inside the
/// area the bar leaves free. The real terminal cursor is placed in the input
/// box, never written into the rendered text. Returns the box hits and the
/// rect the input box was drawn in.
pub fn draw_content(
    frame: &mut Frame,
    state: &InputState,
    reserve: Reserve,
) -> (Vec<crate::box_actions::BoxHit>, Rect) {
    let full = frame.area();
    let inner = Rect {
        x: full.x + reserve.left,
        y: full.y + reserve.top,
        width: full.width.saturating_sub(reserve.left + reserve.right),
        height: full.height.saturating_sub(reserve.top + reserve.bottom),
    };
    if inner.width < 4 || inner.height < 1 {
        return (Vec::new(), Rect::default());
    }
    if state.mode == Mode::Ai {
        let input = crate::ai::draw(frame, state, inner);
        return (Vec::new(), input);
    }
    let input_height = INPUT_HEIGHT.min(inner.height);
    let search_height = search_box_height(state, inner.height.saturating_sub(input_height));
    let search = Rect {
        height: search_height,
        ..inner
    };
    let below = Rect {
        y: inner.y + search_height,
        height: inner.height.saturating_sub(search_height),
        ..inner
    };
    let output = Rect {
        height: below.height.saturating_sub(input_height),
        ..below
    };
    let (used, hits) = draw_boxes(frame, state, output);
    let input = crate::input_layout::input_rect(below, used, input_height);
    draw_search(frame, state, search);
    draw_input(frame, state, input);
    draw_completions(frame, state, input);
    crate::bar_view::draw_full_input(frame, state, full);
    crate::bar_view::draw_splash(frame, state, full);
    if state.job.is_some() {
        let errored = state
            .pairs
            .last()
            .map(|p| output_failed(&p.output.rows))
            .unwrap_or(false);
        let tone = pulse_color_for(state.tick, errored);
        for cell in frame.buffer_mut().content.iter_mut() {
            if cell.symbol().trim().is_empty() {
                continue;
            }
            let fg = cell.fg;
            if fg == crate::theme::error()
                || fg == crate::theme::text()
                || fg == Color::Reset
                || fg == crate::theme::dim()
            {
                cell.set_fg(tone);
            }
        }
    }
    (hits, input)
}

fn draw_boxes(
    frame: &mut Frame,
    state: &InputState,
    rect: Rect,
) -> (u16, Vec<crate::box_actions::BoxHit>) {
    if rect.height == 0 || rect.width < 4 {
        return (0, Vec::new());
    }
    let width = rect.width as usize;
    let mut hits: Vec<crate::box_actions::BoxHit> = Vec::new();
    if state.pairs.is_empty() {
        let head = crate::bar_view::start_rows(width);
        let shown = head.len().min(rect.height as usize);
        if shown == 0 {
            return (0, hits);
        }
        let head_rect = Rect {
            height: shown as u16,
            ..rect
        };
        frame.render_widget(
            Paragraph::new(head[..shown].join("\n"))
                .style(Style::default().fg(crate::theme::text())),
            head_rect,
        );
        return (shown as u16, hits);
    }
    let flow_bar = crate::bar_view::flow_rows(state, width);
    let mut items: Vec<(Item, usize)> = Vec::new();
    let mut height: usize = 0;
    let mut focus_start: usize = 0;
    let mut focus_end: usize = 0;
    for (pair_index, pair) in state.pairs.iter().enumerate() {
        let boxes = [
            (&pair.command, pair_index * 2),
            (&pair.output, pair_index * 2 + 1),
        ];
        for (current, flat) in boxes {
            let focused = state.mode == Mode::Visual && state.focus == flat;
            let marked = state.marked.contains(&flat);
            let visual = state.mode == Mode::Visual;
            let last = flat / 2 + 1 == state.pairs.len();
            let start_track = if visual {
                focused
            } else {
                last && flat % 2 == 0
            };
            let end_track = if visual { focused } else { last };
            let color = if state.pair_running(pair_index) {
                crate::theme::dim()
            } else if output_failed(&pair.output.rows) {
                crate::theme::error()
            } else if visual && !focused && !marked {
                crate::theme::dim()
            } else {
                crate::theme::text()
            };
            let mut style = Style::default().fg(color);
            if focused {
                style = style.add_modifier(Modifier::BOLD);
            }
            if marked {
                style = style
                    .add_modifier(Modifier::UNDERLINED)
                    .add_modifier(Modifier::BOLD);
            }
            if start_track {
                focus_start = height;
            }
            let running_box = state.job.is_some() && flat + 1 == state.pairs.len() * 2;
            let open = state.expanded.contains(&flat);
            let rows = if current.rows.len() > 4 && !open && !running_box {
                let mut rows: Vec<String> = current.rows.iter().take(4).cloned().collect();
                rows.push(format!("… {} more rows, e expands", current.rows.len() - 4));
                rows
            } else if open {
                wrap_box_rows(&current.rows, width.saturating_sub(4))
            } else {
                current.rows.clone()
            };
            let title = if running_box {
                format!("command running {}", spinner_frame(state.tick))
            } else {
                current.title.clone()
            };
            let card = BoxFrame { title, rows };
            let tall = card.height();
            height += tall;
            let stamp = state
                .infos
                .get(pair_index)
                .and_then(|info| info.as_ref())
                .map(crate::box_stats::stamp)
                .unwrap_or_default();
            let mut parts = Vec::new();
            if focused {
                parts.push(crate::box_actions::label());
            }
            if !stamp.is_empty() {
                parts.push(stamp);
            }
            if focused {
                parts.push(format!(
                    "{} of {} · tab next",
                    flat + 1,
                    state.pairs.len() * 2
                ));
            }
            let label = parts.join(" · ");
            items.push((Item::Card(card, style, focused, label, flat), tall));
            if flat % 2 == 1 && state.info_open.contains(&pair_index) {
                let card = match state.infos.get(pair_index).and_then(|info| info.as_ref()) {
                    Some(info) => crate::box_stats::info_box(
                        pair_index,
                        info,
                        state.pairs[pair_index].output.rows.len(),
                    ),
                    None => BoxFrame {
                        title: format!("info {}", pair_index + 1),
                        rows: vec![String::from("no info")],
                    },
                };
                let tall = card.height();
                height += tall;
                items.push((Item::Card(card, style, false, String::new(), flat), tall));
            }
            if end_track {
                focus_end = height;
            }
        }
    }
    if !flow_bar.is_empty() {
        if let Some((item, tall)) = items.last_mut() {
            if let Item::Card(_, _, _, label, _) = item {
                label.clear();
            }
            *tall -= 1;
            height -= 1;
        }
        for text in flow_bar {
            items.push((Item::Text(text), 1));
            height += 1;
        }
        if state.mode != Mode::Visual {
            focus_end = height;
        }
    }
    let window = rect.height as usize;
    let mut skip = height.saturating_sub(window);
    skip = crate::bar_view::box_skip(state, focus_start, focus_end, 0, window, skip);
    let at_end = state.mode != Mode::Visual || state.focus + 1 == state.pairs.len() * 2;
    if at_end {
        skip = height.saturating_sub(window);
    }
    let mut top = 0;
    for (item, tall) in &items {
        let first = top.max(skip);
        let end = (top + tall).min(skip + window);
        if first < end {
            let item_rect = Rect {
                x: rect.x,
                y: rect.y + (first - skip) as u16,
                width: rect.width,
                height: (end - first) as u16,
            };
            match item {
                Item::Card(card, style, focused, label, flat) => {
                    let mut view = card.view(*style).focused(*focused).skip(first - top);
                    if !label.is_empty() {
                        view = view.label_bottom(label);
                    }
                    frame.render_widget(view, item_rect);
                    let whole = top + tall <= skip + window;
                    hits.push(crate::box_actions::record(
                        *flat,
                        item_rect,
                        *focused && whole,
                    ));
                }
                Item::Text(text) => {
                    let white = Style::default().fg(crate::theme::text());
                    frame.render_widget(Paragraph::new(text.as_str()).style(white), item_rect)
                }
            }
        }
        top += tall;
    }
    (height.min(window) as u16, hits)
}

fn output_failed(rows: &[String]) -> bool {
    let exit_row = rows
        .last()
        .map(|row| row.starts_with("exit "))
        .unwrap_or(false);
    exit_row || rows.iter().any(|row| row.starts_with("Error:"))
}

fn spinner_frame(tick: usize) -> char {
    "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"
        .chars()
        .nth(tick % 10)
        .unwrap_or(char::from(46u8))
}

fn input_title(state: &InputState, title: &str) -> String {
    if state.job.is_some() {
        String::new()
    } else if (state.mode == Mode::Visual) && !state.notice.is_empty() {
        format!("{}  {}", state.notice, title)
    } else {
        String::from(title)
    }
}

/// Draw the boxed input row and put the terminal cursor after its text.
fn draw_input(frame: &mut Frame, state: &InputState, rect: Rect) {
    if rect.height < INPUT_HEIGHT || rect.width < 4 {
        return;
    }
    let capacity = (rect.width as usize).saturating_sub(4).max(1);
    let (row, column) = if state.flashing() {
        crate::input_layout::text_row(&state.notice, capacity, None)
    } else {
        crate::input_layout::text_row(&state.text, capacity, state.cursor)
    };
    let input_box = BoxFrame {
        title: input_title(state, &crate::input_layout::title(state)),
        rows: vec![row],
    };
    let focused = state.mode != Mode::Visual;
    frame.render_widget(
        input_box
            .view(Style::default().fg(crate::theme::text()))
            .focused(focused)
            .label_bottom(&crate::input_layout::bottom(state)),
        rect,
    );
    let x = (rect.x + 2 + column).min(rect.x + rect.width - 2);
    frame.set_cursor_position((x, rect.y + 1));
}

/// The completion box under the input (above it when no room is left
/// below): candidates with the selected one marked, keys on the
/// bottom edge.
fn draw_completions(frame: &mut Frame, state: &InputState, input: Rect) {
    if !state.comp_open || state.comp_items.is_empty() || input.height == 0 {
        return;
    }
    let area = frame.area();
    let wanted = (state.comp_items.len().min(8) + 2) as u16;
    let room_below = (area.y + area.height).saturating_sub(input.y + input.height);
    let room_above = input.y.saturating_sub(area.y);
    let (y, height) = if room_below >= 3 {
        (input.y + input.height, wanted.min(room_below))
    } else if room_above >= 3 {
        let h = wanted.min(room_above);
        (input.y - h, h)
    } else {
        return;
    };
    let shown = (height.saturating_sub(2)) as usize;
    if shown == 0 || height < 3 {
        return;
    }
    let index = state.comp_index.min(state.comp_items.len() - 1);
    let start = if index >= shown { index + 1 - shown } else { 0 };
    let rows: Vec<String> = state
        .comp_items
        .iter()
        .skip(start)
        .take(shown)
        .enumerate()
        .map(|(off, item)| {
            let mark = if start + off == index { "❯ " } else { "  " };
            format!("{mark}{item}")
        })
        .collect();
    let comp = BoxFrame {
        title: String::from("completions"),
        rows,
    };
    frame.render_widget(
        comp.view(Style::default().fg(crate::theme::text()))
            .focused(true)
            .label_bottom("tab next · up/down move · enter accept · esc close"),
        Rect {
            x: input.x,
            y,
            width: input.width,
            height,
        },
    );
}

fn now_milliseconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn search_box_height(state: &InputState, room: u16) -> u16 {
    if state.mode != Mode::Search {
        return 0;
    }
    let wanted = (state.search_matches.len().min(10) + 2) as u16;
    wanted.max(4).min(room.saturating_sub(1))
}

fn search_row(state: &InputState, position: usize, inner: usize) -> Line<'_> {
    let (row_index, positions) = &state.search_matches[position];
    let row = &state.search_rows[*row_index];
    let selected = position == state.search_index;
    let base = if selected {
        Style::default()
            .fg(crate::theme::text())
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(crate::theme::text())
    };
    let light = Style::default()
        .fg(crate::theme::text())
        .add_modifier(Modifier::BOLD)
        .add_modifier(Modifier::UNDERLINED);
    let (mark, mark_color) = match row.exit {
        Some(0) => ("✓", crate::theme::text()),
        Some(_) => ("✗", crate::theme::error()),
        None => (" ", crate::theme::text()),
    };
    let age = match row.when_ms {
        Some(then) => format_age(now_milliseconds(), then),
        None => String::from("now"),
    };
    let directory: String = row.dir.chars().take(14).collect();
    let tail = format!("  {:>8}  {:<14}", age, directory);
    let show_meta = inner >= 50;
    let meta_width = if show_meta {
        1 + tail.chars().count()
    } else {
        0
    };
    let command_width = inner.saturating_sub(meta_width + 5);
    let marker = if selected { "▶ " } else { "  " };
    let command_text = row.command.replace("\n", " ").replace("\t", " ");
    let mut spans: Vec<Span> = vec![Span::styled(marker, base)];
    let mut used = 0;
    for (index, c) in command_text.chars().take(command_width).enumerate() {
        let style = if positions.contains(&index) {
            light
        } else {
            base
        };
        spans.push(Span::styled(c.to_string(), style));
        used += 1;
    }
    spans.push(Span::styled(" ".repeat(command_width - used + 1), base));
    if show_meta {
        spans.push(Span::styled(mark, Style::default().fg(mark_color)));
        spans.push(Span::styled(
            tail,
            Style::default().fg(crate::theme::text()),
        ));
    }
    Line::from(spans)
}

fn draw_search(frame: &mut Frame, state: &InputState, rect: Rect) {
    if state.mode != Mode::Search || rect.height < 3 || rect.width < 4 {
        return;
    }
    let inner = (rect.width as usize).saturating_sub(3);
    let visible = (rect.height - 2) as usize;
    let total = state.search_matches.len();
    let first = if state.search_index >= visible {
        state.search_index + 1 - visible
    } else {
        0
    };
    let end = (first + visible).min(total);
    let shown = if total == 0 {
        0
    } else {
        state.search_index + 1
    };
    let title = format!(
        "history  {} of {}  up older  down newer  enter use  esc close",
        shown, total
    );
    let border = Style::default().fg(crate::theme::text());
    let edges = BoxFrame {
        title,
        rows: vec![String::new(); visible],
    };
    let mut lines: Vec<Line> = Vec::new();
    for _ in 0..visible.saturating_sub(end - first) {
        lines.push(Line::from(""));
    }
    for position in (first..end).rev() {
        lines.push(search_row(state, position, inner));
    }
    frame.render_widget(edges.view(border), rect);
    let body = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(3),
        height: rect.height.saturating_sub(2),
    };
    frame.render_widget(Paragraph::new(lines), body);
}

fn pulse_level(tick: usize) -> u8 {
    let phase = tick % 30;
    let up = if phase < 15 { phase } else { 30 - phase };
    (110 + up * 145 / 15) as u8
}

fn pulse_color(tick: usize) -> Color {
    let stops = [
        crate::theme::rgb("dim"),
        crate::theme::rgb("text"),
        crate::theme::rgb("error"),
    ];
    let phase = tick % 60;
    let seg = phase / 20;
    let t = (phase % 20) as f32 / 20.0;
    let from = stops[seg];
    let to = stops[(seg + 1) % 3];
    let mix = |a: f32, b: f32| (a + (b - a) * t) as u8;
    Color::Rgb(mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2))
}

fn pulse_color_for(tick: usize, red: bool) -> Color {
    if red {
        return pulse_color(tick);
    }
    let phase = tick % 40;
    let up = if phase < 20 { phase } else { 40 - phase };
    let t = up as f32 / 20.0;
    let a = crate::theme::rgb("dim");
    let b = crate::theme::rgb("text");
    let m = |x: f32, y: f32| (x + (y - x) * t) as u8;
    Color::Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}
