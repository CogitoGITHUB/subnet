//! Repainting the live editor screen.
//!
//! Rust port of the live paint entry point.  Functions keep the names of the
//! source module in snake case.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// The sibling modules whose helpers this file draws on.
#[allow(dead_code)]
#[path = "../../bridge/document-shared.rs"]
mod document_shared;
#[allow(dead_code)]
#[path = "../../tui/split/split-view.rs"]
mod split_view;
#[allow(dead_code)]
#[path = "../../machine/terminal.rs"]
mod terminal;

// ---------------------------------------------------------------------------
// Shared types
// ---------------------------------------------------------------------------

/// The editor session.
#[derive(Clone, Debug, Default)]
pub struct Session {
    pub file: PathBuf,
    pub journal: Journal,
    pub text: String,
    pub layer: String,
    pub point: Point,
    pub view_top: usize,
    pub multi_raw: bool,
    pub multi_live: bool,
}

/// A rendered page.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub blocks: Vec<Block>,
}

/// One block of a page.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub name: String,
    pub start: usize,
    pub end: usize,
    pub depth: usize,
}

/// A journal handle.
#[derive(Clone, Debug, Default)]
pub struct Journal {
    pub generation: u64,
}

/// The split tree.
#[derive(Clone, Debug, Default)]
pub struct SplitTree {
    pub panes: Vec<SplitPane>,
}

/// One split or pane.
#[derive(Clone, Debug, Default)]
pub struct SplitPane {
    pub id: Id,
    pub file: Option<PathBuf>,
}

/// A bar layout plan.
#[derive(Clone, Debug, Default)]
pub struct BarPlan {
    pub left: usize,
    pub right: usize,
    pub top: usize,
    pub bottom: usize,
    pub text: String,
    pub overlay: String,
    pub line: bool,
}

/// Floating-pane geometry.
#[derive(Clone, Copy, Debug, Default)]
pub struct FloatShare {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

/// A menu.
#[derive(Clone, Debug, Default)]
pub struct Menu {
    pub text: String,
    pub point: Point,
}

/// A pin: the five-element pin value as one record.
#[derive(Clone, Debug, Default)]
pub struct Pin {
    pub key: usize,
    pub side: PinSide,
    pub flag: bool,
    pub label: String,
    pub extra: String,
}

/// Which side of the title box a pin belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PinSide {
    #[default]
    Top,
    Bottom,
}

/// A buffer position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub line: usize,
    pub column: usize,
}

/// A split or pane id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Id(pub usize);

/// One pane rectangle: `(id x y width height)`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rect {
    pub id: Id,
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

// ---------------------------------------------------------------------------
// Box helpers
// ---------------------------------------------------------------------------

fn unbox<T: Copy>(b: &Mutex<T>) -> T {
    *b.lock().unwrap()
}

fn set_box<T>(b: &Mutex<T>, value: T) {
    *b.lock().unwrap() = value;
}

fn with_box<T, R>(b: &Mutex<T>, f: impl FnOnce(&T) -> R) -> R {
    f(&b.lock().unwrap())
}

// ---------------------------------------------------------------------------
// Module state
// ---------------------------------------------------------------------------

/// Cached `(raw, page)` of the last page lookup.
static PAGE_CACHE: Mutex<Option<(String, Option<Page>)>> = Mutex::new(None);

/// Paint lock: one permit gives exclusive repainting.
static PAINT_LOCK: Mutex<()> = Mutex::new(());

/// Keys typed but not yet handled.
pub static PENDING_KEYS: Mutex<Vec<String>> = Mutex::new(Vec::new());

// ---------------------------------------------------------------------------
// Session accessors
// ---------------------------------------------------------------------------

fn session_file(s: &Session) -> &Path {
    &s.file
}

fn session_journal(s: &Session) -> &Journal {
    &s.journal
}

fn session_text(s: &Session) -> &str {
    &s.text
}

fn the_layer(s: &Session) -> &str {
    &s.layer
}

fn the_point(s: &Session) -> Point {
    s.point
}

fn the_view_top(s: &Session) -> usize {
    s.view_top
}

fn multi_raw(s: &Session) -> bool {
    s.multi_raw
}

fn multi_live(s: &Session) -> bool {
    s.multi_live
}

// ---------------------------------------------------------------------------
// Shared boxes and parameters
// ---------------------------------------------------------------------------

static FIRST_START: Mutex<Option<usize>> = Mutex::new(None);
static CUR_START: Mutex<Option<usize>> = Mutex::new(None);
static UNSAVED: Mutex<bool> = Mutex::new(false);
static KIND_FILTER: Mutex<String> = Mutex::new(String::new());
static TITLE_ROWS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static PIN_BOTTOM_ROWS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SPLIT_PANES_ON: Mutex<bool> = Mutex::new(false);
static SPLIT_TREE: Mutex<SplitTree> = Mutex::new(SplitTree { panes: Vec::new() });
static SPLIT_FOCUS: Mutex<Id> = Mutex::new(Id(0));
static FLOAT_VISIBLE: Mutex<bool> = Mutex::new(false);
static FLOAT_ACTIVE: Mutex<usize> = Mutex::new(0);
static FLOAT_SHARE: Mutex<FloatShare> = Mutex::new(FloatShare {
    x: 0,
    y: 0,
    width: 80,
    height: 24,
});
static FLOAT_NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static FLOAT_CURRENT_FILE: Mutex<PathBuf> = Mutex::new(PathBuf::new());
static PINS_NOW: Mutex<Vec<Pin>> = Mutex::new(Vec::new());

fn first_start() -> &'static Mutex<Option<usize>> {
    &FIRST_START
}

fn cur_start() -> &'static Mutex<Option<usize>> {
    &CUR_START
}

fn unsaved() -> &'static Mutex<bool> {
    &UNSAVED
}

fn kind_filter() -> &'static Mutex<String> {
    &KIND_FILTER
}

fn title_rows() -> &'static Mutex<Vec<String>> {
    &TITLE_ROWS
}

fn pin_bottom_rows() -> &'static Mutex<Vec<String>> {
    &PIN_BOTTOM_ROWS
}

fn split_panes_on() -> &'static Mutex<bool> {
    &SPLIT_PANES_ON
}

fn split_tree() -> &'static Mutex<SplitTree> {
    &SPLIT_TREE
}

fn split_focus() -> &'static Mutex<Id> {
    &SPLIT_FOCUS
}

fn float_visible() -> &'static Mutex<bool> {
    &FLOAT_VISIBLE
}

fn float_active() -> &'static Mutex<usize> {
    &FLOAT_ACTIVE
}

fn float_share() -> &'static Mutex<FloatShare> {
    &FLOAT_SHARE
}

/// The `notify-repaint` parameter: a procedure shared through a lock.
type NotifyRepaintFn = Box<dyn Fn() + Send>;
static NOTIFY_REPAINT: Mutex<Option<NotifyRepaintFn>> = Mutex::new(None);

fn notify_repaint() -> Box<dyn Fn()> {
    Box::new(|| {
        if let Some(hook) = NOTIFY_REPAINT.lock().unwrap().as_ref() {
            hook();
        }
    })
}

/// The `multi-text-hook` parameter.
#[allow(clippy::type_complexity)]
type MultiTextHookFn =
    Box<dyn Fn(&str, usize, usize, usize, usize, usize, &str, Point) -> String + Send>;
static MULTI_TEXT_HOOK: Mutex<Option<MultiTextHookFn>> = Mutex::new(None);

/// The `multi-text-hook` parameter as a callable value.
#[allow(clippy::type_complexity)]
fn multi_text_hook() -> Box<dyn Fn(&str, usize, usize, usize, usize, usize, &str, Point) -> String>
{
    Box::new(|raw, top, height, offset, left, width, layer, point| {
        match MULTI_TEXT_HOOK.lock().unwrap().as_ref() {
            Some(hook) => hook(raw, top, height, offset, left, width, layer, point),
            None => String::new(),
        }
    })
}

// ---------------------------------------------------------------------------
// Paths, pins and pages
// ---------------------------------------------------------------------------

fn path_to_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn path_complete_path(p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|dir| dir.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    }
}

fn file_name_from_path(p: &Path) -> Option<&Path> {
    p.file_name().map(Path::new)
}

fn pins_now() -> Vec<Pin> {
    PINS_NOW.lock().unwrap().clone()
}

fn pin_len(_p: &Pin) -> usize {
    // A pin is the five-element value: key, side, flag, label, extra.
    5
}

fn pin_key(p: &Pin) -> usize {
    p.key
}

fn pin_side(p: &Pin) -> &str {
    match p.side {
        PinSide::Top => "top",
        PinSide::Bottom => "bottom",
    }
}

fn pin_flag(p: &Pin) -> bool {
    p.flag
}

fn page_of(file: &Path, journal: &Journal) -> Option<Page> {
    let _ = journal;
    let text = fs::read_to_string(file).ok()?;
    match document_shared::read_page(&text) {
        document_shared::Page::Read { blocks, .. } => Some(Page {
            blocks: blocks
                .into_iter()
                .map(|block| Block {
                    name: block.name,
                    start: block.start.parse().unwrap_or(0),
                    end: block.end.parse().unwrap_or(0),
                    depth: block.depth.parse().unwrap_or(0),
                })
                .collect(),
        }),
        document_shared::Page::Refused { .. } => None,
    }
}

fn page_blocks(page: &Page) -> &[Block] {
    &page.blocks
}

fn block_name(block: &Block) -> &str {
    &block.name
}

fn block_start(block: &Block) -> usize {
    block.start
}

fn block_end(block: &Block) -> usize {
    block.end
}

fn block_depth(block: &Block) -> usize {
    block.depth
}

fn block_at(page: &Page, point: Point) -> Option<&Block> {
    page.blocks
        .iter()
        .find(|b| b.start <= point.line && point.line < b.end)
}

fn blockview_ranges(page: &Page, lines: &[String]) -> HashMap<usize, (usize, usize)> {
    ranges_of(page, lines)
}

fn blockview_plain(line: &str) -> &str {
    line
}

/// The line range of every block, clamped to the drawn lines.
fn ranges_of(page: &Page, lines: &[String]) -> HashMap<usize, (usize, usize)> {
    page.blocks
        .iter()
        .filter_map(|block| {
            let start = block.start.min(lines.len());
            let end = block.end.min(lines.len());
            (start <= end).then_some((block.start, (start, end)))
        })
        .collect()
}

fn drawn_view(session: &Session, raw: &str, width: usize) -> String {
    let name = path_to_string(session_file(session));
    if name.ends_with(".run") {
        view_of(session_file(session), session_journal(session), width)
    } else {
        raw.to_string()
    }
}

fn drawn_lines(session: &Session, raw: &str, width: usize) -> Vec<String> {
    drawn_view(session, raw, width)
        .split('\n')
        .map(str::to_string)
        .collect()
}

fn view_of(file: &Path, journal: &Journal, width: usize) -> String {
    let _ = journal;
    match fs::read_to_string(file) {
        Ok(text) => wrap_text(&text, width),
        Err(_) => String::new(),
    }
}

/// Wraps every line of `text` at `width` columns.
fn wrap_text(text: &str, width: usize) -> String {
    if width == 0 {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let mut column = 0;
        for ch in line.chars() {
            if column == width {
                out.push('\n');
                column = 0;
            }
            out.push(ch);
            column += 1;
        }
    }
    out
}

fn block_overlay(
    session: &Session,
    raw: &str,
    width: usize,
    height: usize,
) -> Option<(String, Point, usize)> {
    let _ = height;
    let lines = drawn_lines(session, raw, width);
    let point = the_point(session);
    let page = page_of(session_file(session), session_journal(session))?;
    let block = block_at(&page, point)?;
    let start = block.start.min(lines.len());
    let end = block.end.min(lines.len());
    let text = lines[start..end].join("\n");
    Some((text, point, start))
}

fn auto_pins(session: &Session, raw: &str, blocks: &[Block]) -> Vec<Pin> {
    let _ = (session, raw);
    blocks
        .iter()
        .filter(|block| block.name == "pin")
        .map(|block| Pin {
            key: block.start,
            side: PinSide::Top,
            flag: false,
            label: block.name.clone(),
            extra: String::new(),
        })
        .collect()
}

fn pins_view(session: &Session, raw: &str, width: usize) -> String {
    drawn_view(session, raw, width)
}

fn pins_ranges(page: &Page, lines: &[String]) -> HashMap<usize, (usize, usize)> {
    ranges_of(page, lines)
}

// ---------------------------------------------------------------------------
// Terminal, splits and bar
// ---------------------------------------------------------------------------

fn terminal_size() -> (usize, usize) {
    let (width, height) = terminal::terminal_size();
    (width as usize, height as usize)
}

fn split_layout_ids(tree: &SplitTree) -> Vec<Id> {
    tree.panes.iter().map(|pane| pane.id).collect()
}

fn split_layout_rects(
    tree: &SplitTree,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
) -> Vec<Rect> {
    let count = tree.panes.len().max(1);
    tree.panes
        .iter()
        .enumerate()
        .map(|(index, pane)| {
            let left = x + width * index / count;
            let right = x + width * (index + 1) / count;
            Rect {
                id: pane.id,
                x: left,
                y,
                width: right - left,
                height,
            }
        })
        .collect()
}

fn split_overlay_draw(
    rects: &[Rect],
    focus: &Id,
    draw: impl Fn(&Id, bool, usize, usize) -> (String, Vec<String>),
    top: usize,
    left: usize,
) -> String {
    let mut out = String::new();
    for rect in rects {
        let focused = rect.id == *focus;
        let (head, lines) = draw(&rect.id, focused, rect.width, rect.height);
        out.push_str(&format!(
            "\x1b[{};{}H{}",
            top + rect.y + 1,
            left + rect.x + 1,
            head
        ));
        for (index, line) in lines.iter().enumerate() {
            out.push_str(&format!(
                "\x1b[{};{}H{}",
                top + rect.y + index + 2,
                left + rect.x + 1,
                line
            ));
        }
    }
    out
}

fn split_state_file_of(id: &Id) -> Option<PathBuf> {
    SPLIT_TREE
        .lock()
        .unwrap()
        .panes
        .iter()
        .find(|pane| pane.id == *id)
        .and_then(|pane| pane.file.clone())
}

fn split_view_lines(file: &Path, width: usize, height: usize) -> Vec<String> {
    split_view::split_view_lines(&path_to_string(file), width, height)
}

fn bar_plan_of(
    session: &Session,
    pending: &[String],
    width: usize,
    height: usize,
    _void: (),
) -> BarPlan {
    let short = file_name_from_path(session_file(session))
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path_to_string(session_file(session)));
    let mode = mode_label(the_layer(session));
    let pending = if pending.is_empty() {
        String::new()
    } else {
        format!(" {}", pending.join(" "))
    };
    let line = height < 14;
    let text = format!("{mode} · {short}{pending}");
    BarPlan {
        left: 0,
        right: width,
        top: if line {
            height.saturating_sub(1)
        } else {
            height.saturating_sub(1)
        },
        bottom: height,
        text,
        overlay: String::new(),
        line,
    }
}

fn bar_plan_left(plan: &BarPlan) -> usize {
    plan.left
}

fn bar_plan_right(plan: &BarPlan) -> usize {
    plan.right
}

fn bar_plan_top(plan: &BarPlan) -> usize {
    plan.top
}

fn bar_plan_bottom(plan: &BarPlan) -> usize {
    plan.bottom
}

fn bar_plan_text(plan: &BarPlan) -> &str {
    &plan.text
}

fn bar_plan_overlay(plan: &BarPlan) -> &str {
    &plan.overlay
}

fn bar_plan_line(plan: &BarPlan) -> bool {
    plan.line
}

fn menu_text(layer: &str, pending: &[String], width: usize) -> String {
    let mut text = layer.to_string();
    for key in pending {
        text.push(' ');
        text.push_str(key);
    }
    text.chars().take(width).collect()
}

fn menu_float(text: &str, _width: usize) -> Menu {
    Menu {
        text: text.to_string(),
        point: Point::default(),
    }
}

fn menu_screen(menu: &Menu, _top: usize, _height: usize) -> (String, Point) {
    (menu.text.clone(), menu.point)
}

// ---------------------------------------------------------------------------
// Gutter, floats and drawing
// ---------------------------------------------------------------------------

fn gutter_refresh_maybe(file: &Path, done: impl Fn()) {
    let _ = file;
    done();
}

fn gutter_apply(session: &Session, text: &str) -> String {
    let _ = session;
    text.to_string()
}

fn float_rect(share: &FloatShare, width: usize, height: usize) -> (usize, usize, usize, usize) {
    (
        share.x.min(width),
        share.y.min(height),
        share.width.min(width),
        share.height.min(height),
    )
}

fn float_names() -> Vec<String> {
    FLOAT_NAMES.lock().unwrap().clone()
}

fn float_tabs_text(active: usize) -> String {
    let names = float_names();
    if names.is_empty() {
        String::new()
    } else {
        format!(" {}/{} ", active + 1, names.len())
    }
}

fn float_current_file() -> PathBuf {
    FLOAT_CURRENT_FILE.lock().unwrap().clone()
}

fn edge_line(left: &str, right: &str, label: &str, extra: &str, width: usize) -> String {
    let inner = width.saturating_sub(2);
    let content = format!(" {label}{extra} ");
    let content: String = content.chars().take(inner).collect();
    let pad = inner.saturating_sub(content.chars().count());
    format!("{left}{content}{}{right}", " ".repeat(pad))
}

fn rule_line(left: &str, right: &str, width: usize) -> String {
    format!("{left}{}{right}", "─".repeat(width.saturating_sub(2)))
}

fn body_line(text: &str, width: usize) -> String {
    let inner = width.saturating_sub(2);
    let text: String = text.chars().take(inner).collect();
    let pad = inner.saturating_sub(text.chars().count());
    format!("│{text}{}│", " ".repeat(pad))
}

fn draw_at(lines: Vec<String>, top: usize, left: usize) -> String {
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        out.push_str(&format!("\x1b[{};{}H{line}", top + i, left + 1));
    }
    out
}

fn point_line(raw: &str, point: Point) -> (usize, usize) {
    let _ = raw;
    (point.line, point.column)
}

fn mode_label(layer: &str) -> &str {
    layer
}

fn notify_overlay(width: usize, height: usize, top: usize) -> String {
    let _ = (width, height, top);
    String::new()
}

/// Keyword arguments of `paint`.
pub struct PaintOptions<'a> {
    pub offset: usize,
    pub left: usize,
    pub full: usize,
    pub overlay: &'a str,
}

#[allow(clippy::too_many_arguments)]
fn paint(
    text: &str,
    point: Point,
    width: usize,
    height: usize,
    top: usize,
    status: &str,
    writing: bool,
    overlay: bool,
    options: PaintOptions<'_>,
) -> String {
    let _ = (point, writing, overlay);
    let mut out = String::new();
    for (i, line) in text.lines().take(height).enumerate() {
        out.push_str(&format!(
            "\x1b[{};{}H{}",
            top + i + options.offset,
            options.left + 1,
            line.chars().take(width).collect::<String>()
        ));
    }
    out.push_str(&format!(
        "\x1b[{};{}H{}",
        top + height + options.offset,
        options.left + 1,
        status.chars().take(options.full).collect::<String>()
    ));
    out.push_str(options.overlay);
    out
}

fn display(text: &str) {
    print!("{text}");
}

fn flush_output() {
    std::io::stdout().flush().expect("flush stdout");
}

// ---------------------------------------------------------------------------
// Ported functions
// ---------------------------------------------------------------------------

pub fn page_view(session: &Session, raw: &str, width: usize) -> String {
    let name = path_to_string(session_file(session));
    if name.ends_with(".run") {
        drawn_view(session, raw, width)
    } else {
        raw.to_string()
    }
}

fn title_box_page(session: &Session, width: usize) -> Vec<String> {
    let name = path_to_string(session_file(session));
    let p = if name.ends_with(".run") && unbox(first_start()).is_some() {
        pins_now().into_iter().next()
    } else {
        None
    };
    let show = match &p {
        Some(pin)
            if !pin_flag(pin)
                && !multi_raw(session)
                && unbox(cur_start()) != unbox(first_start()) =>
        {
            true
        }
        _ => false,
    };
    if show {
        let view = view_of(session_file(session), session_journal(session), width);
        let ls: Vec<String> = view.split('\n').map(str::to_string).collect();
        let end = ls.iter().position(|l| l.contains('╰'));
        match (ls.first(), end) {
            (Some(first), Some(end)) if first.contains("title") => ls[..=end].to_vec(),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    }
}

fn chapter_pin_label(session: &Session, width: usize) -> Option<String> {
    let raw = session_text(session);
    let got = {
        let cached = PAGE_CACHE.lock().unwrap();
        let hit = match cached.as_ref() {
            Some((cached_raw, page)) if cached_raw.as_str() == raw => Some(page.clone()),
            _ => None,
        };
        drop(cached);
        match hit {
            Some(page) => page,
            None => {
                let g = page_of(session_file(session), session_journal(session));
                *PAGE_CACHE.lock().unwrap() = Some((raw.to_string(), g.clone()));
                g
            }
        }
    };
    let got = got?;
    let cs = unbox(cur_start())?;
    let ups: Vec<&Block> = page_blocks(&got)
        .iter()
        .filter(|b| {
            matches!(block_name(b), "chapter" | "appendix")
                && block_start(b) <= cs
                && cs < block_end(b)
        })
        .collect();
    let ch = ups.iter().copied().max_by_key(|b| block_depth(b))?;
    let lines = drawn_lines(session, raw, width);
    let rng = blockview_ranges(&got, &lines)
        .get(&block_start(ch))
        .copied()?;
    if rng.0 >= lines.len() {
        return None;
    }
    // The label between the `┤ ` and ` ├` markers.
    let plain = blockview_plain(&lines[rng.0]);
    plain
        .split_once("┤ ")
        .and_then(|(_, rest)| rest.split_once(" ├"))
        .map(|(label, _)| label.to_string())
}

fn title_box_chapter(session: &Session, width: usize) -> Vec<String> {
    let name = path_to_string(session_file(session));
    let label = if name.ends_with(".run") && !multi_raw(session) {
        chapter_pin_label(session, width)
    } else {
        None
    };
    match label {
        Some(label) => vec![
            edge_line("╭", "╮", &label, "", width),
            rule_line("╰", "╯", width),
        ],
        None => title_box_page(session, width),
    }
}

pub fn repaint(session: &Session, viewport: &Mutex<usize>) {
    let _guard = PAINT_LOCK.lock().unwrap();
    repaint_now(session, viewport);
}

fn repaint_now(session: &Session, viewport: &Mutex<usize>) {
    let (full_width, full_height) = terminal_size();

    let panes = {
        let tree = split_tree().lock().unwrap();
        split_layout_ids(&tree).len() > 1
    };
    set_box(split_panes_on(), panes);
    set_box(
        title_rows(),
        if panes {
            Vec::new()
        } else {
            title_box_of(session, full_width)
        },
    );

    let pending = with_box(&PENDING_KEYS, |keys| keys.clone());
    let plan = bar_plan_of(session, &pending, full_width, full_height, ());

    let gut = path_to_string(session_file(session)).ends_with(".run");
    if gut && !unbox(unsaved()) {
        gutter_refresh_maybe(session_file(session), || (notify_repaint())());
    }

    let region_width = full_width - bar_plan_left(&plan) - bar_plan_right(&plan);
    let region_rows = full_height - bar_plan_top(&plan) - bar_plan_bottom(&plan);

    let rects = {
        let tree = split_tree().lock().unwrap();
        split_layout_rects(&tree, 0, 0, region_width, region_rows)
    };
    let focus = unbox(split_focus());
    let focus_rect = rects
        .iter()
        .copied()
        .find(|r| r.id == focus)
        .unwrap_or(Rect {
            id: focus,
            x: 0,
            y: 0,
            width: region_width,
            height: region_rows,
        });

    let width = if panes {
        focus_rect.width - 2 - if gut { 1 } else { 0 }
    } else {
        region_width - if gut { 1 } else { 0 }
    };
    let height = if panes {
        region_rows - focus_rect.y
    } else {
        region_rows + 1
    };
    let render_height = if panes { focus_rect.height - 1 } else { height };
    let pane_offset_extra = if panes { focus_rect.y + 1 } else { 0 };
    let pane_left_extra = if panes { focus_rect.x + 1 } else { 0 };

    let name = path_to_string(session_file(session));
    let writing = the_layer(session) == "write";
    let raw = session_text(session);

    let overlay = if name.ends_with(".run") && !multi_raw(session) {
        block_overlay(session, raw, width, render_height)
    } else {
        None
    };

    let plain_text = if writing || multi_raw(session) {
        raw.to_string()
    } else {
        page_view(session, raw, width)
    };

    // The menu is never built in the source (`and #f ...`), so it stays empty;
    // the branch is kept to mirror the original flow.
    let menu: Option<Menu> = if false {
        Some(menu_float(
            &menu_text(the_layer(session), &pending, width.min(66)),
            width,
        ))
    } else {
        None
    };

    let text0 = match &overlay {
        Some((head, _, _)) => head.as_str(),
        None => plain_text.as_str(),
    };
    let text = if gut && !writing && !multi_raw(session) {
        gutter_apply(session, text0)
    } else {
        text0.to_string()
    };

    let (row, column) = point_line(raw, the_point(session));

    let plain_top = if writing || multi_raw(session) {
        viewport_top(viewport, row, render_height.saturating_sub(1).max(1))
    } else {
        the_view_top(session) + 1
    };
    let mut top = overlay.as_ref().map(|o| o.2).unwrap_or(plain_top);
    let title_n = with_box(title_rows(), |rows| rows.len());
    top = top.max(if title_n > 0 { title_n + 2 } else { 1 });

    let pane_overlay = if panes {
        split_overlay_draw(
            &rects,
            &focus,
            |id, focused, inner_width, inner_height| {
                let here = path_to_string(&path_complete_path(session_file(session)));
                let file = if focused {
                    here.clone()
                } else {
                    split_state_file_of(id)
                        .map(|p| path_to_string(&p))
                        .unwrap_or_else(|| here.clone())
                };
                let label = match file_name_from_path(Path::new(file.as_str())) {
                    Some(name) => path_to_string(name),
                    None => file.clone(),
                };
                let lines = if focused {
                    Vec::new()
                } else {
                    split_view_lines(Path::new(file.as_str()), inner_width, inner_height)
                };
                (label, lines)
            },
            bar_plan_top(&plan),
            bar_plan_left(&plan),
        )
    } else {
        String::new()
    };

    let float_overlay_text = if unbox(float_visible()) {
        let (fx, fy, fw, fh) = {
            let share = float_share().lock().unwrap();
            float_rect(&share, region_width, region_rows)
        };
        let file = path_to_string(&path_complete_path(&float_current_file()));
        let lines = split_view_lines(
            Path::new(file.as_str()),
            fw.saturating_sub(4).max(1),
            fh.saturating_sub(2),
        );
        let active = unbox(float_active());
        let names = float_names();
        let mut out = vec![edge_line(
            "╭",
            "╮",
            names.get(active).map(String::as_str).unwrap_or(""),
            &float_tabs_text(active),
            fw,
        )];
        for i in 0..fh.saturating_sub(2) {
            out.push(body_line(
                lines.get(i).map(String::as_str).unwrap_or(""),
                fw,
            ));
        }
        out.push(rule_line("╰", "╯", fw));
        draw_at(
            out,
            bar_plan_top(&plan) + fy + 1,
            bar_plan_left(&plan) + fx + 1,
        )
    } else {
        String::new()
    };

    let screen = menu.as_ref().map(|m| menu_screen(m, top, height));
    let text_shown = match &screen {
        Some((head, _)) => head.clone(),
        None => text.clone(),
    };

    let where_text = if name.ends_with(".run") {
        match page_of(session_file(session), session_journal(session)) {
            Some(got) => {
                let label = match block_at(&got, the_point(session)) {
                    Some(block) => block_name(block),
                    None => "-",
                };
                format!("  {label}  {} blocks", page_blocks(&got).len())
            }
            None => String::new(),
        }
    } else {
        String::new()
    };

    let status = if bar_plan_line(&plan) {
        let fname = file_name_from_path(session_file(session))
            .map(path_to_string)
            .unwrap_or_else(|| "#f".to_string());
        format!(
            "{}  {}  {}:{}{}",
            fname,
            format!(
                "{} [{}]{}",
                mode_label(the_layer(session)),
                with_box(kind_filter(), |k| k.clone()),
                if unbox(unsaved()) {
                    "  unsaved: SPC s"
                } else {
                    ""
                }
            ),
            row,
            column,
            where_text
        )
    } else {
        bar_plan_text(&plan).to_string()
    };

    let point = match (&screen, &overlay) {
        (Some((_, point)), _) => *point,
        (None, Some(overlay)) => overlay.1,
        (None, None) => the_point(session),
    };

    let overlay_mode = menu.is_some()
        || overlay.is_some()
        || (!writing && !multi_raw(session) && name.ends_with(".run"));

    let multi_shown = menu.is_none()
        && overlay.is_none()
        && (writing || !name.ends_with(".run") || multi_raw(session));

    let overlay_text = format!(
        "{}{}{}{}{}",
        bar_plan_overlay(&plan),
        pane_overlay,
        float_overlay_text,
        live_multi_overlay(
            session,
            raw,
            top,
            if panes { render_height } else { height },
            bar_plan_top(&plan) + pane_offset_extra,
            bar_plan_left(&plan) + pane_left_extra,
            width,
            multi_shown,
        ),
        notify_overlay(width, height, 1 + bar_plan_top(&plan))
    );

    let painted = paint(
        &text_shown,
        point,
        width,
        height,
        top,
        &status,
        writing,
        overlay_mode,
        PaintOptions {
            offset: bar_plan_top(&plan) + pane_offset_extra,
            left: bar_plan_left(&plan) + pane_left_extra,
            full: full_width,
            overlay: &overlay_text,
        },
    );
    display(&painted);
    flush_output();
}

pub fn viewport_top(viewport: &Mutex<usize>, row: usize, visible: usize) -> usize {
    let shown = unbox(viewport);
    let next = if row < shown {
        row
    } else if row >= shown + visible {
        (row - visible.saturating_sub(1)).max(1)
    } else {
        shown
    };
    set_box(viewport, next);
    next
}

#[allow(clippy::too_many_arguments)]
pub fn live_multi_overlay(
    session: &Session,
    raw: &str,
    top: usize,
    height: usize,
    offset: usize,
    left: usize,
    width: usize,
    shown: bool,
) -> String {
    if shown && multi_live(session) {
        (multi_text_hook())(
            raw,
            top,
            height.saturating_sub(1).max(1),
            offset,
            left,
            width,
            the_layer(session),
            the_point(session),
        )
    } else {
        String::new()
    }
}

fn pin_rows(session: &Session, width: usize) -> (Vec<String>, Vec<String>) {
    let raw = session_text(session);
    let got = {
        let cached = PAGE_CACHE.lock().unwrap();
        let hit = match cached.as_ref() {
            Some((cached_raw, page)) if cached_raw.as_str() == raw => Some(page.clone()),
            _ => None,
        };
        drop(cached);
        match hit {
            Some(page) => page,
            None => {
                let g = page_of(session_file(session), session_journal(session));
                *PAGE_CACHE.lock().unwrap() = Some((raw.to_string(), g.clone()));
                g
            }
        }
    };
    match got {
        Some(got) => {
            let ps: Vec<Pin> = auto_pins(session, raw, page_blocks(&got))
                .into_iter()
                .filter(|p| pin_len(p) == 5)
                .collect();
            let lines: Vec<String> = pins_view(session, raw, width)
                .split('\n')
                .map(str::to_string)
                .collect();
            let rngs = pins_ranges(&got, &lines);
            let rows = |side: &str| -> Vec<String> {
                let mut out = Vec::new();
                for p in &ps {
                    if pin_side(p) != side {
                        continue;
                    }
                    if let Some((start, end)) = rngs.get(&pin_key(p)).copied() {
                        for i in start..=end {
                            if i < lines.len() {
                                out.push(lines[i].clone());
                            }
                        }
                    }
                }
                out
            };
            (rows("top"), rows("bottom"))
        }
        None => (Vec::new(), Vec::new()),
    }
}

fn title_box_of(session: &Session, width: usize) -> Vec<String> {
    let name = path_to_string(session_file(session));
    let (tp, bt) = if name.ends_with(".run") && !multi_raw(session) {
        pin_rows(session, width)
    } else {
        (Vec::new(), Vec::new())
    };
    set_box(pin_bottom_rows(), bt);
    let mut rows = tp;
    rows.extend(title_box_chapter(session, width));
    rows
}
