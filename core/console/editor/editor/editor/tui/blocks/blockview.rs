//! Block view: drawing and caching the block page, hiding spans, pin
//! navigation, view placement and the commands that scroll or edit it.
//!
//! The editor services this layer talks to are kept as small local
//! abstractions: a [`Session`] holds a file, its journal and cursor state, a
//! [`Page`] is a list of [`Block`]s, commands are shared closures in a global
//! table, and hooks are replaceable closures.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;

pub type CmdResult = (bool, String);
pub type Command = Arc<dyn Fn(&mut Session, &[String]) -> CmdResult + Send + Sync>;
pub type Range = (usize, usize);
pub type Ranges = Vec<Range>;

fn command_from<F>(handler: F) -> Command
where
    F: Fn(&mut Session, &[String]) -> CmdResult + Send + Sync + 'static,
{
    Arc::new(handler)
}

fn lock<T>(mutex: &'static Mutex<T>) -> MutexGuard<'static, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decl {
    pub keyword: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub name: String,
    pub start_line: usize,
    pub end_line: usize,
    pub decls: Vec<Decl>,
    pub text: Vec<String>,
}

impl Block {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn start_line(&self) -> usize {
        self.start_line
    }

    pub fn end_line(&self) -> usize {
        self.end_line
    }

    pub fn decls(&self) -> &[Decl] {
        &self.decls
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub blocks: Vec<Block>,
}

impl Page {
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
}

#[derive(Clone, Debug, Default)]
pub struct Journal {
    pub page: Page,
    pub raw: String,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub file: PathBuf,
    pub journal: Journal,
    pub layer: String,
    pub view_top: usize,
    pub point: usize,
}

impl Session {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Session {
            file: file.into(),
            journal: Journal::default(),
            layer: "insert".to_string(),
            view_top: 1,
            point: 0,
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    pub fn layer(&self) -> &str {
        &self.layer
    }

    pub fn set_layer(&mut self, layer: impl Into<String>) {
        self.layer = layer.into();
    }

    pub fn view_top(&self) -> usize {
        self.view_top
    }

    pub fn set_view_top(&mut self, top: usize) {
        self.view_top = top;
    }

    pub fn point(&self) -> usize {
        self.point
    }
}

pub fn page_of(_file: &Path, journal: &Journal) -> Page {
    journal.page.clone()
}

fn wrap_line(line: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![line.to_string()];
    }
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    chars
        .chunks(width)
        .map(|chunk| chunk.iter().collect())
        .collect()
}

pub fn view_of(_file: &Path, journal: &Journal, width: usize, mode: &str) -> String {
    ensure_init();
    let hook = hide_hook();
    let mut out: Vec<String> = Vec::new();
    for block in journal.page.blocks() {
        if hook(block) {
            continue;
        }
        for (index, line) in block.text.iter().enumerate() {
            let mut line = line.clone();
            if mode == "read-pins" && index == 0 && block.name() == "pin" {
                line = format!("* {line}");
            }
            out.extend(wrap_line(&line, width));
        }
    }
    out.join("\n")
}

pub static EDIT_START: Mutex<Option<usize>> = Mutex::new(None);
pub static EDIT_MODE: Mutex<&'static str> = Mutex::new("raw");
pub static EDIT_LO: Mutex<usize> = Mutex::new(0);
pub static TOP_LINE: Mutex<usize> = Mutex::new(1);
pub static READ_MODE: Mutex<bool> = Mutex::new(true);
pub static LIT_RANGE: Mutex<Option<Range>> = Mutex::new(None);
pub static FREE_BLOCK: Mutex<FreeBlock> = Mutex::new(FreeBlock::None);
pub static UNSAVED: Mutex<bool> = Mutex::new(false);
static RUN_SHOWN: Mutex<bool> = Mutex::new(false);

static VIEW_CACHE: Mutex<Option<(String, usize, String, bool)>> = Mutex::new(None);
static LINES_CACHE: Mutex<Option<(String, Vec<String>)>> = Mutex::new(None);
static RANGES_CACHE: Mutex<Vec<(RangesKey, Ranges)>> = Mutex::new(Vec::new());
static SPAN_CACHE: Mutex<Option<(String, Vec<Range>)>> = Mutex::new(None);
static PINS_CACHE: Mutex<Option<(String, usize, String)>> = Mutex::new(None);
static BLOCKVIEW_MULTI_CACHE: Mutex<Option<(Ranges, Vec<Range>)>> = Mutex::new(None);
static HIDE_SPANS: Mutex<Vec<Range>> = Mutex::new(Vec::new());

pub static MULTI_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
pub static EXTRA_CURSORS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
pub static MAIN_ANCHOR: Mutex<bool> = Mutex::new(false);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FreeBlock {
    #[default]
    None,
    All,
    At(usize),
}

pub type HideHook = Arc<dyn Fn(&Block) -> bool + Send + Sync>;
pub type LabelHook = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;
pub type MultiEditHook =
    Arc<dyn Fn(&str, &Command, &mut Session, &[String]) -> CmdResult + Send + Sync>;
pub type MultiLitHook = Arc<dyn Fn(&Page, &Ranges, usize) -> Vec<Range> + Send + Sync>;

pub static HIDE_HOOK: Mutex<Option<HideHook>> = Mutex::new(None);
pub static LABEL_HOOK: Mutex<Option<LabelHook>> = Mutex::new(None);
pub static MULTI_EDIT_HOOK: Mutex<Option<MultiEditHook>> = Mutex::new(None);
pub static MULTI_LIT_HOOK: Mutex<Option<MultiLitHook>> = Mutex::new(None);
pub static EDIT_HOOK: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);
pub static SHADOW_NOTE: Mutex<Option<Arc<dyn Fn(&Path) + Send + Sync>>> = Mutex::new(None);

fn hide_hook() -> HideHook {
    lock(&HIDE_HOOK)
        .clone()
        .unwrap_or_else(|| Arc::new(|_: &Block| false))
}

fn commands() -> MutexGuard<'static, HashMap<String, Command>> {
    static COMMANDS: OnceLock<Mutex<HashMap<String, Command>>> = OnceLock::new();
    lock(COMMANDS.get_or_init(|| Mutex::new(HashMap::new())))
}

fn command(name: &str) -> Option<Command> {
    commands().get(name).cloned()
}

fn kind_filter() -> MutexGuard<'static, String> {
    static KIND_FILTER: OnceLock<Mutex<String>> = OnceLock::new();
    lock(KIND_FILTER.get_or_init(|| Mutex::new(String::from("any"))))
}

fn ensure_init() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        install_default_commands();
        init_hooks();
        register_commands();
    });
}

pub fn init() {
    ensure_init();
}

fn init_hooks() {
    *lock(&HIDE_HOOK) = Some(Arc::new(|block: &Block| {
        *lock(&READ_MODE)
            && matches!(block.name(), "comment" | "answer" | "contract" | "mark")
    }));

    let old = lock(&HIDE_HOOK).clone();
    *lock(&HIDE_HOOK) = Some(Arc::new(move |block: &Block| {
        if old.as_ref().is_some_and(|hook| hook(block)) {
            return true;
        }
        if !*lock(&READ_MODE) {
            return false;
        }
        lock(&HIDE_SPANS)
            .iter()
            .any(|(start, end)| *start <= block.start_line() && block.end_line() <= *end)
    }));

    *lock(&LABEL_HOOK) = Some(Arc::new(|layer: &str| {
        if !*lock(&RUN_SHOWN) || layer != "visual" {
            return None;
        }
        Some(
            if *lock(&READ_MODE) {
                "reading"
            } else {
                "writing"
            }
            .to_string(),
        )
    }));
}

pub fn drawn_lines(session: &mut Session, raw: &str, width: usize) -> Vec<String> {
    let drawn = drawn_view(session, raw, width);
    if let Some((hit, lines)) = lock(&LINES_CACHE).clone() {
        if hit == drawn {
            return lines;
        }
    }
    let lines: Vec<String> = drawn.split('\n').map(str::to_string).collect();
    *lock(&LINES_CACHE) = Some((drawn, lines.clone()));
    lines
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RangesKey {
    lines: Vec<String>,
    blocks: Vec<Block>,
    read_mode: bool,
    hide_spans: Vec<Range>,
}

pub const RANGES_CACHE_LIMIT: usize = 4;

pub fn blockview_ranges(got: &Page, lines: &[String]) -> Ranges {
    let key = RangesKey {
        lines: lines.to_vec(),
        blocks: got.blocks().to_vec(),
        read_mode: *lock(&READ_MODE),
        hide_spans: lock(&HIDE_SPANS).clone(),
    };
    {
        let cache = lock(&RANGES_CACHE);
        if let Some((_, ranges)) = cache.iter().find(|(cached, _)| cached == &key) {
            return ranges.clone();
        }
    }
    let ranges = blockview_ranges_uncached(got, lines);
    let mut cache = lock(&RANGES_CACHE);
    cache.insert(0, (key, ranges.clone()));
    cache.truncate(RANGES_CACHE_LIMIT);
    ranges
}

fn blockview_ranges_uncached(got: &Page, lines: &[String]) -> Ranges {
    let read = *lock(&READ_MODE);
    let hidden = lock(&HIDE_SPANS).clone();
    let mut ranges = Vec::new();
    for block in got.blocks() {
        if read
            && hidden
                .iter()
                .any(|(start, end)| *start <= block.start_line() && block.end_line() <= *end)
        {
            continue;
        }
        let start = block.start_line().min(lines.len());
        let end = block.end_line().min(lines.len());
        if start <= end {
            ranges.push((start, end));
        }
    }
    ranges
}

pub fn pin_hides(lines: &[&str], n: usize) -> bool {
    let words = (n..lines.len().min(n.saturating_add(3)))
        .map(|index| lines[index].split_whitespace().collect::<Vec<_>>())
        .find(|words| {
            words
                .first()
                .is_some_and(|first| *first == "top" || *first == "bottom")
        });
    words.is_some_and(|words| words.iter().any(|word| *word == "hide"))
}

pub fn hide_spans_of(session: &Session, raw: &str) -> Vec<Range> {
    if let Some((hit, spans)) = lock(&SPAN_CACHE).clone() {
        if hit == raw {
            return spans;
        }
    }
    let spans = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let lines: Vec<&str> = raw.split('\n').collect();
        let got = page_of(session.file(), session.journal());
        got.blocks()
            .iter()
            .filter(|block| block.name() == "pin" && pin_hides(&lines, block.start_line()))
            .map(|block| (block.start_line(), block.end_line()))
            .collect::<Vec<_>>()
    }))
    .unwrap_or_default();
    *lock(&SPAN_CACHE) = Some((raw.to_string(), spans.clone()));
    spans
}

struct RestoreHideSpans(Vec<Range>);

impl Drop for RestoreHideSpans {
    fn drop(&mut self) {
        *lock(&HIDE_SPANS) = std::mem::take(&mut self.0);
    }
}

pub fn pins_ranges(got: &Page, lines: &[String]) -> Ranges {
    let saved = lock(&HIDE_SPANS).clone();
    *lock(&HIDE_SPANS) = Vec::new();
    let _restore = RestoreHideSpans(saved);
    blockview_ranges(got, lines)
}

pub fn pins_view(session: &mut Session, raw: &str, width: usize) -> String {
    ensure_init();
    if *lock(&READ_MODE) {
        *lock(&RUN_SHOWN) = true;
        if let Some((hit_raw, hit_width, drawn)) = lock(&PINS_CACHE).clone() {
            if hit_raw == raw && hit_width == width {
                return drawn;
            }
        }
        let drawn = view_of(session.file(), session.journal(), width, "read-pins");
        *lock(&PINS_CACHE) = Some((raw.to_string(), width, drawn.clone()));
        drawn
    } else {
        drawn_view(session, raw, width)
    }
}

pub fn drawn_view(session: &mut Session, raw: &str, width: usize) -> String {
    ensure_init();
    *lock(&RUN_SHOWN) = true;
    let read = *lock(&READ_MODE);
    let spans = if read {
        hide_spans_of(session, raw)
    } else {
        Vec::new()
    };
    *lock(&HIDE_SPANS) = spans;
    if let Some((hit_raw, hit_width, drawn, hit_read)) = lock(&VIEW_CACHE).clone() {
        if hit_raw == raw && hit_width == width && hit_read == read {
            return drawn;
        }
    }
    let drawn = view_of(
        session.file(),
        session.journal(),
        width,
        if read { "read" } else { "write" },
    );
    *lock(&VIEW_CACHE) = Some((raw.to_string(), width, drawn.clone(), read));
    drawn
}

pub fn blockview_run(session: &Session) -> bool {
    session.file().to_string_lossy().ends_with(".run")
}

pub fn blockview_width() -> usize {
    terminal_size().0
}

pub fn terminal_size() -> (usize, usize) {
    let width = std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(80);
    let height = std::env::var("LINES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(24);
    (width, height)
}

pub fn blockview_light(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    out.push_str("\u{1b}[7m");
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == 0x1b && bytes.get(index + 1) == Some(&b'[') {
            let mut cursor = index + 2;
            if bytes.get(cursor) == Some(&b'0') {
                cursor += 1;
            }
            if bytes.get(cursor) == Some(&b'm') {
                out.push_str("\u{1b}[0m\u{1b}[7m");
                index = cursor + 1;
                continue;
            }
        }
        let character = line[index..]
            .chars()
            .next()
            .expect("index is always on a character boundary");
        out.push(character);
        index += character.len_utf8();
    }
    out.push_str("\u{1b}[0m");
    out
}

pub fn blockview_follow(from: usize, to: usize, visible: usize) -> usize {
    let shown = *lock(&TOP_LINE);
    let next = if from < shown {
        from
    } else if to.saturating_add(1) > shown.saturating_add(visible) {
        if to.saturating_sub(from) >= visible {
            from
        } else {
            to.saturating_add(1)
                .saturating_sub(visible)
                .max(1)
        }
    } else {
        shown
    };
    *lock(&TOP_LINE) = next;
    next
}

pub fn blockview_place(from: usize, to: usize, visible: usize) -> usize {
    let free = *lock(&FREE_BLOCK);
    *lock(&LIT_RANGE) = Some((from, to));
    let sticky = match free {
        FreeBlock::All => true,
        FreeBlock::At(line) => line == from,
        FreeBlock::None => false,
    };
    if sticky {
        *lock(&FREE_BLOCK) = FreeBlock::At(from);
        let next = (*lock(&TOP_LINE)).max(1);
        *lock(&TOP_LINE) = next;
        next
    } else {
        *lock(&FREE_BLOCK) = FreeBlock::None;
        blockview_center(from, to, visible)
    }
}

pub fn style_sgr(style: &str) -> &'static str {
    match style {
        "dim" => "\u{1b}[2m",
        "bold" => "\u{1b}[1m",
        "reverse" => "\u{1b}[7m",
        _ => "",
    }
}

pub fn blockview_kind_line(got: &Page, target: &Block, range: Range, i: usize) -> String {
    if range.0 > 0 && i + 1 == range.0 {
        let mut chain = Vec::new();
        let mut current = Some(target.clone());
        while let Some(block) = current {
            chain.push(block.name().to_string());
            current = blockview_parent(got.blocks(), &block);
        }
        chain.reverse();
        format!("{}{}\u{1b}[0m", style_sgr("dim"), chain.join(" > "))
    } else {
        String::new()
    }
}

pub fn blockview_command_view_up(_session: &mut Session, _words: &[String]) -> CmdResult {
    let mut top = lock(&TOP_LINE);
    *top = (*top).saturating_sub(3).max(1);
    drop(top);
    *lock(&FREE_BLOCK) = FreeBlock::All;
    (true, "view up".to_string())
}

pub fn blockview_command_view_down(_session: &mut Session, _words: &[String]) -> CmdResult {
    let mut top = lock(&TOP_LINE);
    *top = top.saturating_add(3);
    drop(top);
    *lock(&FREE_BLOCK) = FreeBlock::All;
    (true, "view down".to_string())
}

pub fn blockview_command_view_page_up(session: &mut Session, _words: &[String]) -> CmdResult {
    if blockview_run(session) {
        let mut top = lock(&TOP_LINE);
        *top = (*top).saturating_sub(12).max(1);
        drop(top);
        *lock(&FREE_BLOCK) = FreeBlock::All;
    } else {
        session.view_top = session.view_top.saturating_sub(12);
    }
    (true, "view page up".to_string())
}

pub fn blockview_command_view_page_down(session: &mut Session, _words: &[String]) -> CmdResult {
    if blockview_run(session) {
        let mut top = lock(&TOP_LINE);
        *top = top.saturating_add(12);
        drop(top);
        *lock(&FREE_BLOCK) = FreeBlock::All;
    } else {
        session.view_top = session.view_top.saturating_add(12);
    }
    (true, "view page down".to_string())
}

pub fn blockview_center(from: usize, to: usize, visible: usize) -> usize {
    let next = if to.saturating_sub(from) >= visible {
        from
    } else {
        (from + to.saturating_sub(from) / 2)
            .saturating_sub(visible / 2)
            .max(1)
    };
    *lock(&TOP_LINE) = next;
    next
}

pub fn blockview_command_leave_write(session: &mut Session, words: &[String]) -> CmdResult {
    if let Some(save) = command("save") {
        save(session, words);
    }
    session.set_layer("visual");
    (true, "saved".to_string())
}

pub fn blockview_near(parts: &[&str]) -> Option<PathBuf> {
    let source = Path::new(file!());
    let base = source.parent()?;
    let mut path = base.to_path_buf();
    for part in parts {
        path.push(part);
    }
    Some(simplify_path(&path))
}

fn simplify_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn blockview_after_write(file: Option<&Path>) {
    let hot_path = blockview_near(&["..", "..", "join", "hot-path.rs"]);
    if let Some(hot_path) = hot_path {
        if hot_path.exists() {
            if let Some(hook) = lock(&EDIT_HOOK).clone() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hook()));
            }
        }
    }

    let shadow = blockview_near(&["..", "float", "shadow.rs"]);
    if let (Some(shadow), Some(file)) = (shadow, file) {
        if shadow.exists() {
            let file = file.to_path_buf();
            thread::spawn(move || {
                if let Some(note) = lock(&SHADOW_NOTE).clone() {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| note(&file)));
                }
            });
        }
    }
}

fn register_commands() {
    {
        let mut commands = commands();
        commands.insert(
            "view-up".to_string(),
            command_from(blockview_command_view_up),
        );
        commands.insert(
            "view-down".to_string(),
            command_from(blockview_command_view_down),
        );
        commands.insert(
            "view-page-up".to_string(),
            command_from(blockview_command_view_page_up),
        );
        commands.insert(
            "view-page-down".to_string(),
            command_from(blockview_command_view_page_down),
        );
        commands.insert("pin-mode".to_string(), command_from(pins::pin_mode));
        commands.insert("pin-add".to_string(), command_from(pins::pin_add));
        commands.insert("pin-delete".to_string(), command_from(pins::pin_delete));
        commands.insert("pin-next".to_string(), command_from(pins::pin_next));
        commands.insert("pin-prev".to_string(), command_from(pins::pin_prev));
        commands.insert("pin-top".to_string(), command_from(pins::pin_top));
        commands.insert(
            "pin-bottom".to_string(),
            command_from(pins::pin_bottom),
        );
        commands.insert("pin-hide".to_string(), command_from(pins::pin_hide));
        commands.insert("pin-keep".to_string(), command_from(pins::pin_keep));
        commands.insert(
            "pin-earlier".to_string(),
            command_from(pins::pin_earlier),
        );
        commands.insert("pin-later".to_string(), command_from(pins::pin_later));
    }

    commands().insert(
        "leave-write".to_string(),
        command_from(|session: &mut Session, words: &[String]| {
            let result = blockview_command_leave_write(session, words);
            *lock(&UNSAVED) = false;
            let file = session.file().to_path_buf();
            blockview_after_write(Some(&file));
            result
        }),
    );

    if let Some(original) = command("save") {
        commands().insert(
            "save".to_string(),
            command_from(move |session: &mut Session, words: &[String]| {
                let result = original(session, words);
                *lock(&UNSAVED) = false;
                let file = session.file().to_path_buf();
                blockview_after_write(Some(&file));
                result
            }),
        );
    }

    for name in [
        "type",
        "delete",
        "move-left",
        "move-right",
        "move-up",
        "move-down",
    ] {
        let Some(original) = command(name) else {
            continue;
        };
        let hook_name = name.to_string();
        let wrapped = command_from(move |session: &mut Session, words: &[String]| {
            let active = {
                let cursors = !lock(&EXTRA_CURSORS).is_empty();
                let anchor = *lock(&MAIN_ANCHOR);
                cursors || anchor
            };
            let same_file = lock(&MULTI_FILE).as_deref() == Some(session.file());
            let hook = lock(&MULTI_EDIT_HOOK).clone();
            if active && same_file {
                if let Some(hook) = hook {
                    return hook(&hook_name, &original, session, words);
                }
            }
            original(session, words)
        });
        commands().insert(name.to_string(), wrapped);
    }

    if let Some(original) = command("visual-mode") {
        commands().insert(
            "visual-mode".to_string(),
            command_from(move |session: &mut Session, words: &[String]| {
                if session.layer == "visual" && multi_live(session) {
                    multi_clear();
                    (true, "cursors cleared".to_string())
                } else {
                    original(session, words)
                }
            }),
        );
    }

    if let Some(original) = command("leave-write") {
        commands().insert(
            "leave-write".to_string(),
            command_from(move |session: &mut Session, words: &[String]| {
                let result = original(session, words);
                multi_drop_selections();
                result
            }),
        );
    }
}

pub fn blockview_todo_state(block: &Block) -> Option<&'static str> {
    let found = block
        .decls()
        .iter()
        .find(|decl| decl.keyword == "todo" || decl.keyword == "todo:");
    let decl = found?;
    let words: Vec<&str> = decl.value.split_whitespace().collect();
    if words.first().is_some_and(|word| *word == "done") {
        Some("done")
    } else {
        Some("open")
    }
}

pub fn blockview_kind_match(block: &Block) -> bool {
    let want = kind_filter();
    match want.as_str() {
        "any" => true,
        "todo" => blockview_todo_state(block).is_some(),
        "todo open" => blockview_todo_state(block) == Some("open"),
        "todo done" => blockview_todo_state(block) == Some("done"),
        other => block.name() == other,
    }
}

pub fn blockview_parent(blocks: &[Block], target: &Block) -> Option<Block> {
    blocks
        .iter()
        .filter(|block| {
            block.start_line() <= target.start_line()
                && block.end_line() >= target.end_line()
                && !(block.start_line() == target.start_line()
                    && block.end_line() == target.end_line())
        })
        .min_by_key(|block| block.end_line().saturating_sub(block.start_line()))
        .cloned()
}

pub fn blockview_multi_lit(session: &Session, got: &Page, ranges: &Ranges) -> Vec<Range> {
    if !multi_live(session) {
        return Vec::new();
    }
    if let Some((cached, lit)) = lock(&BLOCKVIEW_MULTI_CACHE).clone() {
        if cached == *ranges {
            return lit;
        }
    }
    let hook = lock(&MULTI_LIT_HOOK).clone();
    let lit = hook
        .as_ref()
        .map_or_else(Vec::new, |hook| hook(got, ranges, session.point));
    *lock(&BLOCKVIEW_MULTI_CACHE) = Some((ranges.clone(), lit.clone()));
    lit
}

pub fn multi_live(session: &Session) -> bool {
    let active = !lock(&EXTRA_CURSORS).is_empty() || *lock(&MAIN_ANCHOR);
    active && lock(&MULTI_FILE).as_deref() == Some(session.file())
}

pub fn multi_clear() {
    lock(&EXTRA_CURSORS).clear();
    *lock(&MAIN_ANCHOR) = false;
}

pub fn multi_drop_selections() {
    lock(&EXTRA_CURSORS).clear();
    *lock(&MAIN_ANCHOR) = false;
    *lock(&MULTI_FILE) = None;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockViewBox {
    pub kind: String,
    pub start: usize,
    pub end: usize,
    pub target: Option<usize>,
    pub kids: Vec<BlockViewBox>,
    pub text: Vec<String>,
}

impl BlockViewBox {
    pub fn inside(&self, line: usize) -> bool {
        self.start <= line && line <= self.end
    }

    pub fn drawn(&self) -> usize {
        self.end.saturating_sub(self.start) + 1
    }

    pub fn plain(&self) -> String {
        self.text.join("\n")
    }

    pub fn prefix(&self) -> &str {
        &self.kind
    }

    pub fn target(&self) -> Option<usize> {
        self.target
    }

    pub fn kids(&self) -> &[BlockViewBox] {
        &self.kids
    }
}

pub fn blockview_inside(view: &BlockViewBox, line: usize) -> bool {
    view.inside(line)
}

pub fn blockview_drawn(view: &BlockViewBox) -> usize {
    view.drawn()
}

pub fn blockview_plain(view: &BlockViewBox) -> String {
    view.plain()
}

pub fn blockview_prefix(view: &BlockViewBox) -> &str {
    view.prefix()
}

pub fn blockview_target(view: &BlockViewBox) -> Option<usize> {
    view.target()
}

pub fn blockview_kids(view: &BlockViewBox) -> &[BlockViewBox] {
    view.kids()
}

fn install_default_commands() {
    let mut commands = commands();
    commands
        .entry("save".to_string())
        .or_insert_with(|| command_from(default_save));
    commands
        .entry("type".to_string())
        .or_insert_with(|| command_from(default_type));
    commands
        .entry("delete".to_string())
        .or_insert_with(|| command_from(default_delete));
    commands
        .entry("move-left".to_string())
        .or_insert_with(|| command_from(|session: &mut Session, _: &[String]| {
            move_point(session, -1, false)
        }));
    commands
        .entry("move-right".to_string())
        .or_insert_with(|| command_from(|session: &mut Session, _: &[String]| {
            move_point(session, 1, false)
        }));
    commands
        .entry("move-up".to_string())
        .or_insert_with(|| command_from(|session: &mut Session, _: &[String]| {
            move_point(session, -1, true)
        }));
    commands
        .entry("move-down".to_string())
        .or_insert_with(|| command_from(|session: &mut Session, _: &[String]| {
            move_point(session, 1, true)
        }));
    commands
        .entry("visual-mode".to_string())
        .or_insert_with(|| command_from(default_visual_mode));
    commands
        .entry("leave-write".to_string())
        .or_insert_with(|| command_from(default_leave_write));
}

fn default_save(session: &mut Session, _words: &[String]) -> CmdResult {
    let raw = session.journal.raw.clone();
    match std::fs::write(session.file(), raw) {
        Ok(()) => {
            *lock(&UNSAVED) = false;
            (true, "saved".to_string())
        }
        Err(error) => (false, format!("save failed: {error}")),
    }
}

fn default_type(session: &mut Session, words: &[String]) -> CmdResult {
    let text = words.join(" ");
    let at = char_boundary(&session.journal.raw, session.point);
    session.journal.raw.insert_str(at, &text);
    session.point = at + text.len();
    *lock(&UNSAVED) = true;
    (true, "typed".to_string())
}

fn default_delete(session: &mut Session, _words: &[String]) -> CmdResult {
    let at = char_boundary(&session.journal.raw, session.point);
    if at == 0 {
        return (true, "delete".to_string());
    }
    let previous = session.journal.raw[..at]
        .char_indices()
        .last()
        .map(|(index, _)| index)
        .unwrap_or(0);
    session.journal.raw.replace_range(previous..at, "");
    session.point = previous;
    *lock(&UNSAVED) = true;
    (true, "delete".to_string())
}

fn default_visual_mode(session: &mut Session, _words: &[String]) -> CmdResult {
    session.layer = if session.layer == "visual" {
        "insert".to_string()
    } else {
        "visual".to_string()
    };
    (true, format!("{} mode", session.layer))
}

fn default_leave_write(session: &mut Session, _words: &[String]) -> CmdResult {
    session.layer = "visual".to_string();
    (true, "saved".to_string())
}

fn move_point(session: &mut Session, delta: isize, vertical: bool) -> CmdResult {
    let point = {
        let raw = &session.journal.raw;
        let mut point = char_boundary(raw, session.point);
        if vertical {
            let line_start = raw[..point].rfind('\n').map_or(0, |index| index + 1);
            let column = raw[line_start..point].chars().count();
            if delta < 0 {
                if line_start > 0 {
                    let previous_end = line_start - 1;
                    let previous_start = raw[..previous_end]
                        .rfind('\n')
                        .map_or(0, |index| index + 1);
                    let previous_line = &raw[previous_start..previous_end];
                    point = previous_start + byte_index(previous_line, column);
                } else {
                    point = 0;
                }
            } else if let Some(end) = raw[point..].find('\n') {
                let next_start = point + end + 1;
                let next_end = raw[next_start..]
                    .find('\n')
                    .map_or(raw.len(), |index| next_start + index);
                let next_line = &raw[next_start..next_end];
                point = next_start + byte_index(next_line, column);
            }
        } else if delta < 0 {
            point = raw[..point]
                .char_indices()
                .last()
                .map_or(0, |(index, _)| index);
        } else {
            point = raw[point..]
                .chars()
                .next()
                .map_or(point, |character| point + character.len_utf8());
        }
        point
    };
    session.point = point;
    (true, "moved".to_string())
}

fn char_boundary(text: &str, mut index: usize) -> usize {
    index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn byte_index(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map_or(text.len(), |(index, _)| index)
}

pub mod pins {
    use super::{lock, page_of, CmdResult, Session, TOP_LINE};
    use std::sync::{Mutex, MutexGuard, OnceLock};

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Pin {
        pub start: usize,
        pub end: usize,
        pub hidden: bool,
    }

    #[derive(Default)]
    pub struct PinState {
        pub all: Vec<Pin>,
        pub mode: bool,
        pub selected: usize,
    }

    fn state() -> MutexGuard<'static, PinState> {
        static STATE: OnceLock<Mutex<PinState>> = OnceLock::new();
        lock(STATE.get_or_init(|| Mutex::new(PinState::default())))
    }

    fn current_block(session: &Session) -> (usize, usize) {
        let line = *lock(&TOP_LINE);
        let page = page_of(session.file(), session.journal());
        page.blocks()
            .iter()
            .find(|block| block.start_line() <= line && line <= block.end_line())
            .map(|block| (block.start_line(), block.end_line()))
            .unwrap_or((line, line))
    }

    fn selected(state: &PinState) -> Option<usize> {
        if state.all.is_empty() {
            None
        } else {
            Some(state.selected.min(state.all.len() - 1))
        }
    }

    pub fn pin_mode(_session: &mut Session, _words: &[String]) -> CmdResult {
        let line = *lock(&TOP_LINE);
        let mut state = state();
        state.mode = !state.mode;
        if state.mode && !state.all.is_empty() {
            if let Some(index) = state
                .all
                .iter()
                .position(|pin| pin.start <= line && line <= pin.end)
            {
                state.selected = index;
            } else {
                state.selected = state.selected.min(state.all.len() - 1);
            }
        }
        (
            true,
            if state.mode {
                "pin mode".to_string()
            } else {
                "pin mode off".to_string()
            },
        )
    }

    pub fn pin_add(session: &mut Session, _words: &[String]) -> CmdResult {
        let (start, end) = current_block(session);
        let mut state = state();
        state.all.push(Pin {
            start,
            end,
            hidden: false,
        });
        state.selected = state.all.len() - 1;
        (true, format!("pin added {start}-{end}"))
    }

    pub fn pin_delete(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        let Some(index) = selected(&state) else {
            return (true, "no pins".to_string());
        };
        state.all.remove(index);
        state.selected = state.selected.min(state.all.len().saturating_sub(1));
        (true, "pin deleted".to_string())
    }

    pub fn pin_next(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        if state.all.is_empty() {
            return (true, "no pins".to_string());
        }
        state.selected = (state.selected + 1) % state.all.len();
        let pin = state.all[state.selected];
        *lock(&TOP_LINE) = pin.start.max(1);
        (true, "next pin".to_string())
    }

    pub fn pin_prev(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        if state.all.is_empty() {
            return (true, "no pins".to_string());
        }
        state.selected = (state.selected + state.all.len() - 1) % state.all.len();
        let pin = state.all[state.selected];
        *lock(&TOP_LINE) = pin.start.max(1);
        (true, "previous pin".to_string())
    }

    pub fn pin_top(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        if state.all.is_empty() {
            return (true, "no pins".to_string());
        }
        state.selected = 0;
        *lock(&TOP_LINE) = state.all[0].start.max(1);
        (true, "top pin".to_string())
    }

    pub fn pin_bottom(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        if state.all.is_empty() {
            return (true, "no pins".to_string());
        }
        state.selected = state.all.len() - 1;
        *lock(&TOP_LINE) = state.all[state.selected].start.max(1);
        (true, "bottom pin".to_string())
    }

    pub fn pin_hide(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        if let Some(index) = selected(&state) {
            state.all[index].hidden = true;
        }
        (true, "pin hidden".to_string())
    }

    pub fn pin_keep(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        if let Some(index) = selected(&state) {
            state.all[index].hidden = false;
        }
        (true, "pin kept".to_string())
    }

    pub fn pin_earlier(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        if let Some(index) = selected(&state) {
            let pin = &mut state.all[index];
            pin.start = pin.start.saturating_sub(1);
            pin.end = pin.end.saturating_sub(1);
        }
        (true, "pin earlier".to_string())
    }

    pub fn pin_later(_session: &mut Session, _words: &[String]) -> CmdResult {
        let mut state = state();
        if let Some(index) = selected(&state) {
            let pin = &mut state.all[index];
            pin.start = pin.start.saturating_add(1);
            pin.end = pin.end.saturating_add(1);
        }
        (true, "pin later".to_string())
    }
}
