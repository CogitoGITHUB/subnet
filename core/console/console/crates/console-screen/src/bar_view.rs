use crate::input_state::{InputState, Mode};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{Clear, Paragraph};
use std::sync::atomic::{AtomicBool, Ordering};

fn cut(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

fn pad(text: &str, width: usize) -> String {
    let mut out = cut(text, width);
    let used = out.chars().count();
    out.push_str(&" ".repeat(width - used));
    out
}

fn edge_line(left: &str, right: &str, title: &str, width: usize) -> String {
    let head = cut(&format!("{}─┤ {} ├", left, title), width.saturating_sub(1));
    let fill = width.saturating_sub(head.chars().count() + 1);
    format!("{}{}{}", head, "─".repeat(fill), right)
}

fn rule_line(left: &str, right: &str, width: usize) -> String {
    format!("{}{}{}", left, "─".repeat(width.saturating_sub(2)), right)
}

fn body_line(text: &str, width: usize) -> String {
    let inner = width.saturating_sub(4).max(1);
    format!("│ {} │", pad(text, inner))
}

fn directory_path() -> String {
    std::env::current_dir()
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn directory_name() -> String {
    std::env::current_dir()
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
        })
        .unwrap_or_default()
}

fn bar_rows(state: &InputState, width: usize) -> Vec<String> {
    let mut model = bar_model(state);
    model.count = 1;
    model.bar_rows(crate::keymap::shared(), width)
}

/// The bar model for the current input state.
pub fn bar_model(state: &InputState) -> crate::bar_model::BarModel {
    let mut model = crate::bar_model::BarModel::new();
    model.layer = String::from(state.layer_name());
    model.pending = state.key.pending.clone();
    model.menu_pinned = state.menu_pinned || state.key.pinned;
    model.short = directory_name();
    model.unsaved = !state.text.is_empty();
    model
}

/// Draw a composed bar plan: top and bottom rows, left and right strips.
pub fn draw_bar_plan(frame: &mut Frame, plan: &crate::bar_model::BarPlan, area: Rect) {
    frame.render_widget(crate::bar_model::BarWidget { plan }, area);
}

pub fn flow_rows(state: &InputState, width: usize) -> Vec<String> {
    if width < 24 {
        return Vec::new();
    }
    let by = state
        .infos
        .last()
        .and_then(|info| info.as_ref())
        .map(|info| info.by.clone())
        .unwrap_or_else(|| String::from("user"));
    let title = format!("{}: {}", by, directory_name());
    let mut rows = bar_rows(state, width);
    rows[0] = edge_line("╭", "╮", &title, width);
    let first: Vec<char> = rows[0].chars().collect();
    let middle: String = first[1..first.len() - 1].iter().collect();
    rows[0] = format!("├{}┤", middle);
    rows
}

pub fn start_rows(width: usize) -> Vec<String> {
    let mut rows = tab_rows(width);
    rows.pop();
    rows
}

fn tab_base(width: usize) -> Vec<String> {
    context_rows(width)
}

pub fn bar_lines(state: &InputState, width: usize, height: u16, reserved: u16) -> Vec<String> {
    if width < 24 {
        return Vec::new();
    }
    let available = height.saturating_sub(reserved) as usize;
    let mut bar = bar_rows(state, width);
    if bar.len() + 4 > available {
        return Vec::new();
    }
    let mut tabs = if height >= 16 {
        tab_rows(width)
    } else {
        Vec::new()
    };
    if !tabs.is_empty() && tabs.len() + bar.len() + 4 > available {
        tabs.clear();
    }
    if !tabs.is_empty() {
        tabs.pop();
        let first: Vec<char> = bar[0].chars().collect();
        let middle: String = first[1..first.len() - 1].iter().collect();
        bar[0] = format!("├{}┤", middle);
    }
    tabs.extend(bar);
    let mut top = crate::status_bar::status_lines(width, available.saturating_sub(tabs.len()));
    top.extend(tabs);
    let tabs = top;
    tabs
}

pub fn draw_bar(frame: &mut Frame, lines: &[String], full: Rect, inner_height: u16) {
    if lines.is_empty() {
        return;
    }
    let rect = Rect {
        x: full.x,
        y: full.y + inner_height,
        width: full.width,
        height: lines.len() as u16,
    };
    let plan = crate::bar_model::BarPlan {
        bottom: lines.to_vec(),
        ..Default::default()
    };
    frame.render_widget(crate::bar_model::BarWidget { plan: &plan }, rect);
}

/// The keys menu as an overlay box just above the input box.
pub fn draw_menu(frame: &mut Frame, state: &InputState, area: Rect, input: Rect) {
    let show = state.mode == Mode::Visual
        && (!state.key.pending.is_empty() || state.menu_pinned || state.key.pinned);
    if !show || input.height == 0 || input.y <= area.y {
        return;
    }
    let width = area.width as usize;
    if width < 24 {
        return;
    }
    let mut data = crate::menu_shell::shell_menu(
        crate::keymap::shared(),
        state.layer_name(),
        &state.key.pending,
        width,
    );
    data.pinned = state.menu_pinned || state.key.pinned;
    let lines = crate::menu::menu_text(&data);
    if lines.is_empty() {
        return;
    }
    let room = input.y - area.y;
    let height = (lines.len() as u16).min(room);
    let rect = Rect {
        x: area.x,
        y: input.y - height,
        width: area.width,
        height,
    };
    frame.render_widget(
        crate::menu::MenuWidget {
            data: &data,
            scroll: state.menu_scroll,
        },
        rect,
    );
}

/// The bar's name prompt as an overlay box just above the input box.
pub fn draw_prompt(frame: &mut Frame, bar: &crate::bar_model::BarModel, area: Rect, input: Rect) {
    if bar.prompt.is_none() || input.height == 0 || input.y <= area.y {
        return;
    }
    let rows = bar.bar_rows(crate::keymap::shared(), area.width as usize);
    if rows.is_empty() {
        return;
    }
    let room = (input.y - area.y) as usize;
    let shown = rows.len().min(room);
    if shown == 0 {
        return;
    }
    let rect = Rect {
        x: area.x,
        y: input.y - shown as u16,
        width: area.width,
        height: shown as u16,
    };
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(rows[..shown].join("\n"))
            .style(Style::default().fg(crate::theme::text())),
        rect,
    );
}

static FULL_INPUT: AtomicBool = AtomicBool::new(false);

pub fn toggle_full_input() {
    FULL_INPUT.fetch_xor(true, Ordering::Relaxed);
}

pub fn close_full_input() {
    FULL_INPUT.store(false, Ordering::Relaxed);
}

pub fn open_full_input() {
    FULL_INPUT.store(true, Ordering::Relaxed);
}

pub fn draw_full_input(frame: &mut Frame, state: &InputState, area: Rect) {
    if !FULL_INPUT.load(Ordering::Relaxed) || state.mode == Mode::Search {
        return;
    }
    let width = area.width as usize;
    if width < 8 || area.height < 4 {
        return;
    }
    let inner = width - 3;
    let mut rows: Vec<String> = Vec::new();
    for part in state.text.split(char::from(10u8)) {
        let chars: Vec<char> = part.chars().collect();
        if chars.is_empty() {
            rows.push(String::new());
        }
        for piece in chars.chunks(inner) {
            rows.push(piece.iter().collect());
        }
    }
    let keep = area.height as usize - 2;
    if rows.len() > keep {
        let extra = rows.len() - keep;
        rows.drain(0..extra);
    }
    let last_width = rows.last().map(|row| row.chars().count()).unwrap_or(0);
    let last_row = rows.len().saturating_sub(1) as u16;
    let frame_box = crate::box_frame::BoxFrame {
        title: String::from("full input  esc visual  f closes"),
        rows,
    };
    frame.render_widget(Clear, area);
    let white = Style::default().fg(crate::theme::text());
    frame.render_widget(frame_box.view(white), area);
    let x = (area.x + 2 + last_width as u16).min(area.x + area.width - 2);
    let y = (area.y + 1 + last_row).min(area.y + area.height - 2);
    frame.set_cursor_position((x, y));
}
fn context_box(width: usize) -> Vec<String> {
    let inner = width.saturating_sub(4).max(1);
    let lines = crate::context_bar::rows(inner);
    if lines.is_empty() {
        return Vec::new();
    }
    let mut out = vec![edge_line("╭", "╮", "run context", width)];
    for l in lines {
        out.push(body_line(&l, width));
    }
    out.push(rule_line("╰", "╯", width));
    out
}

fn context_rows(width: usize) -> Vec<String> {
    let git = crate::splash_bar::git_text(width.saturating_sub(4));
    let mut ctx = context_box(width);
    if git.is_empty() {
        return ctx;
    }
    let mut out = vec![edge_line("╭", "╮", "run git", width)];
    for l in git {
        out.push(body_line(&l, width));
    }
    if ctx.is_empty() {
        out.push(rule_line("╰", "╯", width));
        return out;
    }
    ctx.remove(0);
    out.push(edge_line("├", "┤", "run context", width));
    out.extend(ctx);
    out
}

pub fn home_rows(width: usize) -> Vec<String> {
    let lines = crate::splash_bar::home_text(width.saturating_sub(4));
    if lines.is_empty() {
        return Vec::new();
    }
    let mut out = vec![edge_line("╭", "╮", "run home", width)];
    for l in lines {
        out.push(body_line(&l, width));
    }
    out.push(rule_line("╰", "╯", width));
    out
}

fn tab_rows(width: usize) -> Vec<String> {
    let mut out = tab_base(width);
    let home = home_rows(width);
    if home.is_empty() {
        return out;
    }
    out.pop();
    out.push(edge_line("├", "┤", "run home", width));
    out.extend(home.into_iter().skip(1));
    out
}

pub fn draw_splash(frame: &mut Frame, state: &InputState, area: Rect) {
    if !crate::splash_bar::overlay_open() {
        crate::splash_bar::set_offset(0);
        return;
    }
    if state.mode != Mode::Visual {
        crate::splash_bar::close_all();
        return;
    }
    let width = area.width as usize;
    if width < 24 || area.height < 4 {
        return;
    }
    let shown = crate::splash_bar::overlay(width.saturating_sub(4));
    let (name, mut lines) = match shown {
        Some(x) => x,
        None => return,
    };
    if lines.is_empty() {
        lines.push(String::from("nothing to show here"));
    }
    let keep = area.height as usize - 2;
    let max = lines.len().saturating_sub(keep);
    let off = crate::splash_bar::offset().min(max);
    crate::splash_bar::set_offset(off);
    let rows: Vec<String> = lines.into_iter().skip(off).take(keep).collect();
    let frame_box = crate::box_frame::BoxFrame {
        title: format!("{}  up down scroll  j k close", name),
        rows,
    };
    frame.render_widget(Clear, area);
    let white = Style::default().fg(crate::theme::text());
    frame.render_widget(frame_box.view(white), area);
}

static BOX_SCROLL: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static BOX_LAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
static BOX_OPEN: AtomicBool = AtomicBool::new(false);

pub fn scroll_box(delta: isize) {
    BOX_SCROLL.fetch_add(delta, Ordering::Relaxed);
}

pub fn scroll_any(delta: isize) {
    if crate::splash_bar::overlay_open() {
        crate::splash_bar::scroll(delta);
    } else {
        scroll_box(delta);
    }
}

pub fn box_skip(
    state: &InputState,
    start: usize,
    end: usize,
    pad: usize,
    window: usize,
    base: usize,
) -> usize {
    let open = state.expanded.contains(&state.focus);
    let last = BOX_LAST.swap(state.focus, Ordering::Relaxed);
    let was = BOX_OPEN.swap(open, Ordering::Relaxed);
    if last != state.focus || was != open {
        BOX_SCROLL.store(0, Ordering::Relaxed);
    }
    if state.mode != Mode::Visual {
        return base;
    }
    let height = end.saturating_sub(start);
    if height <= window {
        BOX_SCROLL.store(0, Ordering::Relaxed);
        return base;
    }
    let max = (height - window) as isize;
    let cur = BOX_SCROLL.load(Ordering::Relaxed);
    let off = cur.max(0).min(max);
    BOX_SCROLL.store(off, Ordering::Relaxed);
    start + pad + off as usize
}

pub fn close_rule(width: usize) -> String {
    rule_line("╰", "╯", width)
}
