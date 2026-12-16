//! Rust translation of `bar-lines-server-shared.rkt`.
//!
//! The line-protocol server behind the bar: it reads tab-separated requests
//! from stdin, renders the bar rows and writes them back to stdout.
//!
//! The Racket file imports several sibling modules; their files are included
//! here whole, and [`shared`] keeps the bindings this server calls.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

// The Racket file's sibling modules, kept whole. Each is a top-level module
// here, so `#[path]` resolves straight from this file's directory.
#[allow(dead_code)]
#[path = "bar-git-shared.rs"]
mod bar_git_shared;
#[allow(dead_code)]
#[path = "bar-menu-shared.rs"]
mod bar_menu_shared;
#[allow(dead_code)]
#[path = "bar-rows-shared.rs"]
mod bar_rows_shared;
#[allow(dead_code)]
#[path = "bar-state-shared.rs"]
mod bar_state_shared;
#[allow(dead_code)]
#[path = "../float/box-shared.rs"]
mod box_shared;
#[allow(dead_code)]
#[path = "../tabs/tabs-folders-shared.rs"]
mod tabs_folders_shared;
#[allow(dead_code)]
#[path = "../tabs/tabs-shared.rs"]
mod tabs_shared;

// The module path `tabs-shared.rs` uses for the box helpers.
mod tui {
    pub mod float {
        pub(crate) use crate::box_shared;
    }
}

/// The bindings this file imports from its siblings.
mod shared {
    use std::path::Path;
    use std::process::Command;
    use std::sync::Mutex;

    use super::box_shared;
    use super::tabs_shared;
    use super::{bar_git_shared, bar_menu_shared, bar_state_shared};

    /// The git row the refresh thread publishes (`git-info` in
    /// `bar-git-shared.rkt`); empty until the first answer.
    static GIT_INFO: Mutex<String> = Mutex::new(String::new());

    /// When git was last refreshed (`git-stamp` in `bar-git-shared.rkt`).
    static GIT_STAMP: Mutex<u64> = Mutex::new(0);

    /// From `bar-state-shared.rkt`: the bar's order of cells.
    pub fn bar_order() -> Vec<String> {
        ["mode", "keys", "time", "save", "date"]
            .iter()
            .map(|name| name.to_string())
            .collect()
    }

    /// From `bar-rows-shared.rkt`.
    pub fn bar_rows(
        layer: &str,
        short: &str,
        pending: Option<Vec<String>>,
        git_info: &str,
        width: Option<usize>,
        names: &[String],
    ) -> Vec<String> {
        let width = width.unwrap_or(80);
        if bar_state_shared::name_prompt() {
            return vec![
                box_shared::edge_line("╭", "╮", "name", "", width),
                box_shared::body_line("name for the new name: ▏", width),
                box_shared::body_line("return creates   escape cancels", width),
                box_shared::rule_line("╰", "╯", width),
            ];
        }
        bar_rows_plain(
            layer,
            short,
            pending.as_deref().unwrap_or(&[]),
            git_info,
            width,
            names,
        )
    }

    fn bar_rows_plain(
        layer: &str,
        short: &str,
        pending: &[String],
        git_info: &str,
        width: usize,
        names: &[String],
    ) -> Vec<String> {
        let has = |name: &str| names.iter().any(|cell| cell == name);
        let title = if has("mode") {
            format!(
                "{} [{}] · {}",
                bar_menu_shared::mode_label(layer),
                bar_menu_shared::kind_filter(),
                short
            )
        } else {
            "bar".to_string()
        };
        let shown = !pending.is_empty()
            || bar_state_shared::menu_pinned()
            || (layer != "visual" && layer != "write");

        let mut middle: Vec<String> = Vec::new();
        if has("keys") && shown {
            let text = bar_menu_shared::menu_text(layer, pending, width.saturating_sub(4).max(20));
            for row in text.split('\n') {
                middle.push(box_shared::body_line(row, width));
            }
        } else {
            middle.push(git_row(git_info, width));
        }
        // The unsaved flag lives in the live bar session; the server has no
        // session, so its default (nothing unsaved) is what it sees.
        if has("save") && unsaved() {
            middle.push(box_shared::edge_line("├", "┤", "save", "", width));
            middle.push(box_shared::body_line("unsaved  SPC s saves", width));
        }

        if names.is_empty() {
            return Vec::new();
        }
        let mut rows = vec![center_edge("╭", "╮", &title, width)];
        rows.extend(middle);
        rows.push(box_shared::rule_line("╰", "╯", width));
        rows
    }

    fn unsaved() -> bool {
        false
    }

    fn git_row(git_info: &str, width: usize) -> String {
        box_shared::body_line(&git_text(git_info), width)
    }

    fn center_edge(left: &str, right: &str, text: &str, width: usize) -> String {
        super::bar_rows_shared::center_edge(left, right, text, width as i64)
    }

    /// From `bar-state-shared.rkt`.
    pub fn bar_count() -> usize {
        bar_state_shared::bar_count().max(0) as usize
    }

    /// From `tabs-shared.rkt`: whether the tabs are joined into the bar.
    pub fn tab_joined() -> bool {
        *tabs_shared::TAB_JOINED.lock().expect("tab joined lock")
    }

    /// The git row last read.
    pub fn git_info() -> String {
        GIT_INFO.lock().expect("git info lock").clone()
    }

    pub fn set_git_info(row: String) {
        *GIT_INFO.lock().expect("git info lock") = row;
    }

    pub fn git_stamp() -> u64 {
        *GIT_STAMP.lock().expect("git stamp lock")
    }

    pub fn set_git_stamp(seconds: u64) {
        *GIT_STAMP.lock().expect("git stamp lock") = seconds;
    }

    /// From `tabs-shared.rkt`: the git text shown next to the tabs.
    pub fn set_tab_git_text(text: String) {
        *tabs_shared::TAB_GIT_TEXT.lock().expect("tab git text lock") = text;
    }

    /// From `bar-state-shared.rkt`.
    pub fn set_menu_pinned(pinned: bool) {
        bar_state_shared::set_menu_pinned(pinned);
    }

    /// From `bar-git-shared.rkt`: the current repository facts, or `None`
    /// when git is unavailable.
    pub fn git_facts(directory: &str) -> Option<String> {
        let status = git_out(directory, &["status", "--porcelain", "-b", "-uno"]);
        let log = git_out(directory, &["log", "-1", "--format=%h  %s"]);
        let row = bar_git_shared::facts(&status, &log);
        if row.is_empty() {
            None
        } else {
            Some(row)
        }
    }

    /// The output of one git command in `directory`, or the empty string.
    fn git_out(directory: &str, args: &[&str]) -> String {
        match Command::new("git")
            .arg("-C")
            .arg(directory)
            .args(args)
            .output()
        {
            Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
            Err(_) => String::new(),
        }
    }

    /// From `bar-git-shared.rkt`.
    pub fn git_text(row: &str) -> String {
        bar_git_shared::text(row)
    }

    /// From `../tabs/tabs-shared.rkt`; `()` stands for the Racket `void`.
    pub fn tab_rows(path: &str, width: Option<usize>, _sink: ()) -> Vec<String> {
        tabs_shared::tab_rows(Path::new(path), width.unwrap_or(80), || {})
    }

    /// From `../float/box-shared.rkt`.
    pub fn join_edge(row: &str) -> String {
        box_shared::join_edge(row).unwrap_or_else(|| row.to_string())
    }
}

/// `(define git-running (box #f))`: whether a background git refresh is
/// already running.
///
/// A box holding a boolean is an atomic flag in Rust, so the check-and-set
/// is one `swap`.
static GIT_RUNNING: AtomicBool = AtomicBool::new(false);

/// `(define last-layer (box #f))`: the layer git was last refreshed on.
///
/// A box holding an optional string is shared mutable state, so it is a
/// `Mutex<Option<String>>`.
static LAST_LAYER: Mutex<Option<String>> = Mutex::new(None);

/// Refreshes the git facts in the background, unless a refresh is running.
fn git_refresh_in_background() {
    if GIT_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    // `thread` becomes `std::thread::spawn`; the spawned closure writes the
    // shared git-info and tab-git-text state and clears the running flag.
    std::thread::spawn(|| {
        let row = shared::git_facts(&current_directory())
            .unwrap_or_else(|| "git unavailable".to_string());
        shared::set_git_info(row.clone());
        shared::set_tab_git_text(shared::git_text(&row));
        GIT_RUNNING.store(false, Ordering::SeqCst);
    });
}

/// Refreshes git when the bar switches to the visual layer, at most once a
/// minute.
fn git_on_layer(layer: &str) {
    {
        let mut last_layer = LAST_LAYER.lock().unwrap();
        if last_layer.as_deref() == Some(layer) {
            return;
        }
        *last_layer = Some(layer.to_string());
    }
    if layer == "visual" && now_seconds().saturating_sub(shared::git_stamp()) >= 60 {
        shared::set_git_stamp(now_seconds());
        git_refresh_in_background();
    }
}

/// Builds the rows of the bar for one request.
fn bar_stack(
    layer: &str,
    short: &str,
    width: Option<usize>,
    pending: Option<Vec<String>>,
) -> Vec<String> {
    git_on_layer(layer);

    let mut names = shared::bar_order();
    names.truncate(shared::bar_count());

    let bars = shared::bar_rows(layer, short, pending, &shared::git_info(), width, &names);
    let tabs = shared::tab_rows(&complete_path(short), width, ());

    if !tabs.is_empty() && !bars.is_empty() && shared::tab_joined() {
        let mut rows = tabs[..tabs.len() - 1].to_vec();
        rows.push(shared::join_edge(&bars[0]));
        rows.extend_from_slice(&bars[1..]);
        rows
    } else {
        let mut rows = tabs;
        rows.extend(bars);
        rows
    }
}

/// Splits one protocol line and renders it, turning failures into a
/// `RACKET-ERROR` row like the Racket `with-handlers`.
fn handle_line(line: &str) -> Vec<String> {
    let parts: Vec<&str> = line.split('\t').collect();
    match bar_stack_from_parts(&parts) {
        Ok(rows) => rows,
        Err(message) => vec![format!(
            "RACKET-ERROR {}",
            message.lines().next().unwrap_or_default()
        )],
    }
}

fn bar_stack_from_parts(parts: &[&str]) -> Result<Vec<String>, String> {
    let missing = || "list-ref: index too large for list".to_string();

    shared::set_menu_pinned(parts.len() > 4 && parts.get(4) == Some(&"1"));

    let layer = parts.first().copied().ok_or_else(missing)?;
    let short = parts.get(1).copied().ok_or_else(missing)?;
    let width = parts.get(2).ok_or_else(missing)?.parse::<usize>().ok();
    let pending = parts
        .get(3)
        .map(|pending| pending.split_whitespace().map(str::to_string).collect());

    Ok(bar_stack(layer, short, width, pending))
}

/// Reads protocol lines from stdin and writes the bar rows to stdout, until
/// stdin reaches EOF.
///
/// Racket's input and output ports are `std::io` readers and writers here.
fn serve() -> io::Result<()> {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = stdout.lock();

    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let line = line.trim_end_matches(|character| character == '\r' || character == '\n');
        for row in handle_line(line) {
            writeln!(output, "{row}")?;
        }
        writeln!(output)?;
        output.flush()?;
    }
}

/// `path->complete-path`: makes `short` absolute against the current
/// directory.
fn complete_path(short: &str) -> String {
    let path = Path::new(short);
    let complete = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|directory| directory.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    complete.to_string_lossy().into_owned()
}

/// `(current-directory)`: the process working directory.
///
/// Racket's `current-directory` is a parameter; Rust reads the process
/// directory instead.
fn current_directory() -> String {
    std::env::current_dir()
        .map(|directory| directory.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `(current-seconds)`.
fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// `(module+ main (serve))`.
fn main() -> io::Result<()> {
    serve()
}
