//! Rust translation of `bar-lines-server-shared.rkt`.
//!
//! The line-protocol server behind the bar: it reads tab-separated requests
//! from stdin, renders the bar rows and writes them back to stdout.
//!
//! The Racket file imports several sibling modules; their bindings are
//! declared in [`shared`] with `unimplemented!()` bodies, so this file only
//! carries the logic that lives in `bar-lines-server-shared.rkt`.

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Bindings imported from the Racket file's sibling modules.
///
/// Their implementations live in those modules; the declarations here keep
/// the call sites below faithful to the original.
mod shared {
    /// From `bar-rows-shared.rkt`.
    pub fn bar_order() -> Vec<String> {
        unimplemented!("bar-rows-shared.rkt")
    }

    /// From `bar-rows-shared.rkt`.
    pub fn bar_rows(
        _layer: &str,
        _short: &str,
        _pending: Option<Vec<String>>,
        _git_info: &str,
        _width: Option<usize>,
        _names: &[String],
    ) -> Vec<String> {
        unimplemented!("bar-rows-shared.rkt")
    }

    /// From `bar-state-shared.rkt`.
    pub fn bar_count() -> usize {
        unimplemented!("bar-state-shared.rkt")
    }

    /// From `bar-state-shared.rkt`.
    pub fn tab_joined() -> bool {
        unimplemented!("bar-state-shared.rkt")
    }

    /// From `bar-state-shared.rkt`.
    pub fn git_info() -> String {
        unimplemented!("bar-state-shared.rkt")
    }

    /// From `bar-state-shared.rkt`.
    pub fn set_git_info(_row: String) {
        unimplemented!("bar-state-shared.rkt")
    }

    /// From `bar-state-shared.rkt`.
    pub fn git_stamp() -> u64 {
        unimplemented!("bar-state-shared.rkt")
    }

    /// From `bar-state-shared.rkt`.
    pub fn set_git_stamp(_seconds: u64) {
        unimplemented!("bar-state-shared.rkt")
    }

    /// From `bar-state-shared.rkt`.
    pub fn set_tab_git_text(_text: String) {
        unimplemented!("bar-state-shared.rkt")
    }

    /// From `bar-state-shared.rkt`.
    pub fn set_menu_pinned(_pinned: bool) {
        unimplemented!("bar-state-shared.rkt")
    }

    /// From `bar-git-shared.rkt`: the current repository facts, or `None`
    /// when git is unavailable.
    pub fn git_facts(_directory: &str) -> Option<String> {
        unimplemented!("bar-git-shared.rkt")
    }

    /// From `bar-git-shared.rkt`.
    pub fn git_text(_row: &str) -> String {
        unimplemented!("bar-git-shared.rkt")
    }

    /// From `../tabs/tabs-shared.rkt`; `()` stands for the Racket `void`.
    pub fn tab_rows(_path: &str, _width: Option<usize>, _sink: ()) -> Vec<String> {
        unimplemented!("tabs-shared.rkt")
    }

    /// From `../float/box-shared.rkt`.
    pub fn join_edge(_row: &str) -> String {
        unimplemented!("box-shared.rkt")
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
        let row =
            shared::git_facts(&current_directory()).unwrap_or_else(|| "git unavailable".to_string());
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

    let bars = shared::bar_rows(
        layer,
        short,
        pending,
        &shared::git_info(),
        width,
        &names,
    );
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
