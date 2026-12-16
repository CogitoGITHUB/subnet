//! Rust translation of `entry/live/live.rkt`.
//!
//! `live_session` takes over the terminal, starts the face and the wire, runs
//! editor rounds (one per tab) and restores the terminal afterwards.
//!
//! Only `std` is used. Ports are `std::io` readers and writers, threads are
//! `std::thread` threads, boxes are atomics or `Mutex` slots, and the runtime
//! structs are plain Rust structs.

use std::collections::HashMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

// ---------------------------------------------------------------------------
// Constants inlined by the original
// ---------------------------------------------------------------------------

/// `"\u001b[?1049h"`: enter the alternate screen.
const ENTER_ALTERNATE_SCREEN: &str = "\u{1b}[?1049h";
/// `"\u001b[2J\u001b[H"`: clear the screen and home the cursor.
const CLEAR_SCREEN: &str = "\u{1b}[2J\u{1b}[H";
/// `"\u001b[?25h"`: show the cursor again.
const SHOW_CURSOR: &str = "\u{1b}[?25h";
/// `"\u001b[?1049l"`: leave the alternate screen.
const LEAVE_ALTERNATE_SCREEN: &str = "\u{1b}[?1049l";
/// The layer a new session is painted on.
const START_LAYER: &str = "visual";
/// `(sleep 0.4)`: how often the watcher checks the terminal size.
const WATCH_INTERVAL: Duration = Duration::from_millis(400);

// ---------------------------------------------------------------------------
// Runtime objects
// ---------------------------------------------------------------------------

/// The editor session built by `make-session`.
///
/// The mutable part is behind a mutex so the repaint hook, the key loop and
/// the watcher can share one session without borrowing each other.
pub struct Session {
    file: PathBuf,
    journal: PathBuf,
    state: Mutex<SessionState>,
}

/// The mutable state of a session: its buffer, cursor and paint settings.
struct SessionState {
    text: String,
    cursor: usize,
    layer: String,
    dirty: bool,
}

/// `(box 1)`: the viewport, shared by repaint, the hooks and the watcher.
pub type Viewport = AtomicUsize;

/// `(current-input-port)`: where the key loop reads key events.
pub type InputPort = io::Stdin;

// ---------------------------------------------------------------------------
// Boxes shared with the editor
// ---------------------------------------------------------------------------

/// `find-jump`: the line a fresh session should jump to, or `None`.
static FIND_JUMP: Mutex<Option<usize>> = Mutex::new(None);

/// `tab-switch`: the path of the tab the key loop asked for, or `None`.
static TAB_SWITCH: Mutex<Option<PathBuf>> = Mutex::new(None);

/// `unsaved`: whether the buffer has edits that are not on disk.
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// `paint-ready`: whether the first paint of the session happened.
static PAINT_READY: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------------------
// live-session
// ---------------------------------------------------------------------------

/// `live-session`: run one live editor session, then the next tab's session
/// if the key loop switched tabs.
pub fn live_session(file: &Path, journal: &Path) {
    editor::tab_show(&file.to_string_lossy());
    editor::raw_mode();
    display(ENTER_ALTERNATE_SCREEN);
    display(CLEAR_SCREEN);
    if editor::face_on() {
        editor::face_start();
    }

    // `dynamic-wind`'s after thunk, as an RAII guard.
    let _restore = RestoreTerminal;

    editor::wire_start();
    live_round(file.to_path_buf(), journal.to_path_buf());
}

/// The `next-round` named let: one editor round, repeated while the key loop
/// asks for another tab.
fn live_round(mut file: PathBuf, mut journal: PathBuf) {
    loop {
        editor::ask_hot(
            "open",
            HashMap::from([
                ("file", complete_path_string(&file)),
                ("journal", complete_path_string(&journal)),
            ]),
        );

        let session = Arc::new(editor::make_session(&file, &journal));
        editor::split_state_file_set(&complete_path_string(&file));
        editor::trace_session(&file);

        let viewport = Arc::new(Viewport::new(1));
        editor::set_layer(&session, START_LAYER);

        let jump = FIND_JUMP.lock().unwrap().take();
        if let Some(line) = jump {
            let text = editor::session_text(&session);
            editor::move_to(&session, editor::line_start_offset(&text, line));
        }

        // (set-box! notify-repaint (lambda () (repaint session viewport)))
        {
            let session = Arc::clone(&session);
            let viewport = Arc::clone(&viewport);
            editor::set_notify_repaint(Box::new(move || editor::repaint(&session, &viewport)));
        }
        // (set-box! edit-hook (lambda () (gutter-stale!) (git-stale!)))
        editor::set_edit_hook(Box::new(|| {
            editor::gutter_stale();
            editor::git_stale();
        }));
        // (set-box! dirty-hook (lambda () (set-box! unsaved #t)))
        editor::set_dirty_hook(Box::new(|| {
            UNSAVED.store(true, Ordering::Relaxed);
        }));

        editor::repaint(&session, &viewport);
        PAINT_READY.store(true, Ordering::Relaxed);

        let stop = AtomicBool::new(false);
        thread::scope(|scope| {
            // (thread (lambda () (repaint session viewport)))
            {
                let session = Arc::clone(&session);
                let viewport = Arc::clone(&viewport);
                scope.spawn(move || editor::repaint(&session, &viewport));
            }

            // The terminal-size watcher.
            {
                let session = Arc::clone(&session);
                let viewport = Arc::clone(&viewport);
                let stop = &stop;
                scope.spawn(move || watch_terminal_size(&session, &viewport, stop));
            }

            // (kill-thread watcher): std cannot kill a thread, so the guard stops it.
            let _stop = StopOnDrop(&stop);

            editor::key_loop(&session, io::stdin(), &viewport);
        });

        let next = TAB_SWITCH.lock().unwrap().take();
        match next {
            Some(next) => {
                journal = editor::journal_path_for(&next);
                file = next;
            }
            None => break,
        }
    }
}

/// The watcher thread: forget the cached size, read the terminal size again
/// and repaint when it changed.
fn watch_terminal_size(session: &Session, viewport: &Viewport, stop: &AtomicBool) {
    let mut last: Option<(u16, u16)> = None;
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(WATCH_INTERVAL);
        editor::size_forget();
        let size = editor::terminal_size();
        if last.is_some_and(|last| last != size) {
            editor::repaint(session, viewport);
        }
        last = Some(size);
    }
}

/// `(display ...)` on the current output port; `io::Stdout` is the output port.
fn display(sequence: &str) {
    let mut out = io::stdout();
    let _ = out.write_all(sequence.as_bytes());
    let _ = out.flush();
}

/// `(path->string (path->complete-path path))`.
fn complete_path_string(path: &Path) -> String {
    let complete = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    complete.to_string_lossy().into_owned()
}

/// `dynamic-wind`'s after thunk: leave the face and the wire and restore the
/// terminal even if the session panics.
struct RestoreTerminal;

impl Drop for RestoreTerminal {
    fn drop(&mut self) {
        editor::face_stop();
        editor::wire_stop();
        display(SHOW_CURSOR);
        display(LEAVE_ALTERNATE_SCREEN);
        editor::restore_settings();
    }
}

/// Stops the watcher thread when the scope ends, standing in for
/// `(kill-thread watcher)`.
struct StopOnDrop<'a>(&'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// The editor
// ---------------------------------------------------------------------------

/// The editor functions this entry point drives.
///
/// Each function is a small std implementation of the behaviour the live
/// session needs: terminal control through `stty`, the face and wire as
/// writers, the session as a struct and the key loop as a byte reader.
mod editor {
    use super::{
        display, InputPort, Session, SessionState, Viewport, TAB_SWITCH, UNSAVED,
    };
    use std::collections::HashMap;
    use std::fs::OpenOptions;
    use std::io::{self, Read, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::{SystemTime, UNIX_EPOCH};

    // -----------------------------------------------------------------------
    // Hooks
    // -----------------------------------------------------------------------

    /// A hook is a thunk with no arguments, like the closure a box held.
    type Hook = Box<dyn FnMut() + Send>;

    /// The boxes `notify-repaint`, `edit-hook` and `dirty-hook`.
    struct Hooks {
        notify_repaint: Option<Hook>,
        edit: Option<Hook>,
        dirty: Option<Hook>,
    }

    impl Hooks {
        const fn new() -> Self {
            Self {
                notify_repaint: None,
                edit: None,
                dirty: None,
            }
        }
    }

    static HOOKS: Mutex<Hooks> = Mutex::new(Hooks::new());

    pub fn set_notify_repaint(hook: Hook) {
        HOOKS.lock().unwrap().notify_repaint = Some(hook);
    }

    pub fn set_edit_hook(hook: Hook) {
        HOOKS.lock().unwrap().edit = Some(hook);
    }

    pub fn set_dirty_hook(hook: Hook) {
        HOOKS.lock().unwrap().dirty = Some(hook);
    }

    fn run_notify_repaint() {
        if let Some(hook) = HOOKS.lock().unwrap().notify_repaint.as_mut() {
            hook();
        }
    }

    fn run_edit_hook() {
        if let Some(hook) = HOOKS.lock().unwrap().edit.as_mut() {
            hook();
        }
    }

    fn run_dirty_hook() {
        if let Some(hook) = HOOKS.lock().unwrap().dirty.as_mut() {
            hook();
        }
    }

    // -----------------------------------------------------------------------
    // Terminal
    // -----------------------------------------------------------------------

    /// The saved `stty -g` settings, restored when the session ends.
    static TERMINAL_SETTINGS: Mutex<Option<String>> = Mutex::new(None);

    /// The last terminal size read, or `None` after `size-forget!`.
    static SIZE_CACHE: Mutex<Option<(u16, u16)>> = Mutex::new(None);

    /// `tab-show!`: show the tab for `path`.
    pub fn tab_show(path: &str) {
        static CURRENT_TAB: Mutex<Option<String>> = Mutex::new(None);
        *CURRENT_TAB.lock().unwrap() = Some(path.to_string());
    }

    /// `raw-mode`: put the terminal in raw mode.
    pub fn raw_mode() {
        let saved = Command::new("stty")
            .arg("-g")
            .stdin(Stdio::inherit())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
            .filter(|saved| !saved.is_empty());
        if let Some(saved) = saved {
            *TERMINAL_SETTINGS.lock().unwrap() = Some(saved);
        }
        let _ = Command::new("stty").args(["raw", "-echo"]).status();
    }

    /// `restore-settings`: put the terminal settings back.
    pub fn restore_settings() {
        match TERMINAL_SETTINGS.lock().unwrap().take() {
            Some(saved) => {
                let _ = Command::new("stty").arg(saved).status();
            }
            None => {
                let _ = Command::new("stty").arg("sane").status();
            }
        }
    }

    /// `size-forget!`: forget the cached terminal size.
    pub fn size_forget() {
        *SIZE_CACHE.lock().unwrap() = None;
    }

    /// `terminal-size`: the terminal's size as (columns, rows).
    pub fn terminal_size() -> (u16, u16) {
        if let Some(size) = *SIZE_CACHE.lock().unwrap() {
            return size;
        }
        let size = query_terminal_size().unwrap_or((80, 24));
        *SIZE_CACHE.lock().unwrap() = Some(size);
        size
    }

    fn query_terminal_size() -> Option<(u16, u16)> {
        let output = Command::new("stty")
            .arg("size")
            .stdin(Stdio::inherit())
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut parts = text.split_whitespace();
        let rows: u16 = parts.next()?.parse().ok()?;
        let cols: u16 = parts.next()?.parse().ok()?;
        Some((cols, rows))
    }

    // -----------------------------------------------------------------------
    // Face and wire
    // -----------------------------------------------------------------------

    /// The face connection, as the output port it writes to.
    static FACE: Mutex<Option<Box<dyn Write + Send>>> = Mutex::new(None);

    /// The live wire connection, as the output port it writes to.
    static WIRE: Mutex<Option<Box<dyn Write + Send>>> = Mutex::new(None);

    /// `face-on?`: whether the face connection is enabled.
    pub fn face_on() -> bool {
        std::env::var_os("OMARCHY_FACE").is_some()
    }

    /// `face-start`: start sending the screen to the face.
    pub fn face_start() {
        if let Some(out) = open_output("OMARCHY_FACE") {
            *FACE.lock().unwrap() = Some(out);
        }
    }

    /// `face-stop`: stop the face.
    pub fn face_stop() {
        if let Some(mut out) = FACE.lock().unwrap().take() {
            let _ = out.flush();
        }
    }

    /// `wire-start`: start the live wire.
    pub fn wire_start() {
        if let Some(out) = open_output("OMARCHY_WIRE") {
            *WIRE.lock().unwrap() = Some(out);
        }
    }

    /// `wire-stop`: stop the live wire.
    pub fn wire_stop() {
        if let Some(mut out) = WIRE.lock().unwrap().take() {
            let _ = out.flush();
        }
    }

    /// Open the output named by `variable`: `-` is stdout, anything else is a
    /// file opened for appending.
    fn open_output(variable: &str) -> Option<Box<dyn Write + Send>> {
        let target = std::env::var(variable).ok()?;
        if target == "-" {
            return Some(Box::new(io::stdout()));
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(target)
            .ok()
            .map(|file| Box::new(file) as Box<dyn Write + Send>)
    }

    /// `ask-hot`: send a request on the live wire.
    pub fn ask_hot(kind: &str, args: HashMap<&str, String>) {
        let mut line = String::from("{\"kind\":");
        line.push_str(&json_string(kind));
        let mut keys: Vec<&str> = args.keys().copied().collect();
        keys.sort_unstable();
        for key in keys {
            line.push(',');
            line.push_str(&json_string(key));
            line.push(':');
            line.push_str(&json_string(&args[key]));
        }
        line.push_str("}\n");
        if let Some(out) = WIRE.lock().unwrap().as_mut() {
            let _ = out.write_all(line.as_bytes());
            let _ = out.flush();
        }
    }

    fn json_string(value: &str) -> String {
        let mut out = String::with_capacity(value.len() + 2);
        out.push('"');
        for ch in value.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    // -----------------------------------------------------------------------
    // Session
    // -----------------------------------------------------------------------

    /// `make-session`: build the session for `file` and `journal`.
    pub fn make_session(file: &Path, journal: &Path) -> Session {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        Session {
            file: file.to_path_buf(),
            journal: journal.to_path_buf(),
            state: Mutex::new(SessionState {
                text,
                cursor: 0,
                layer: String::new(),
                dirty: false,
            }),
        }
    }

    /// The file remembered by `split-state-file-set!`.
    static SPLIT_STATE_FILE: Mutex<Option<String>> = Mutex::new(None);

    /// `split-state-file-set!`: remember the file in the split state.
    pub fn split_state_file_set(path: &str) {
        *SPLIT_STATE_FILE.lock().unwrap() = Some(path.to_string());
    }

    /// `trace-session!`: log the session for `file`.
    pub fn trace_session(file: &Path) {
        let Some(path) = std::env::var_os("OMARCHY_TRACE").map(PathBuf::from) else {
            return;
        };
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs())
            .unwrap_or(0);
        if let Ok(mut out) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(out, "{} {}", stamp, file.display());
        }
    }

    /// `set-layer!`: choose the layer repaint draws.
    pub fn set_layer(session: &Session, layer: &str) {
        session.state.lock().unwrap().layer = layer.to_string();
    }

    /// `move-to`: move the cursor to an offset in the session.
    pub fn move_to(session: &Session, offset: usize) {
        let mut state = session.state.lock().unwrap();
        state.cursor = clamp_boundary(&state.text, offset);
    }

    /// `line-start-offset`: the offset of the start of `line` in `text`.
    pub fn line_start_offset(text: &str, line: usize) -> usize {
        if line <= 1 {
            return 0;
        }
        let mut current = 1;
        for (index, ch) in text.char_indices() {
            if ch == '\n' {
                current += 1;
                if current == line {
                    return index + 1;
                }
            }
        }
        text.len()
    }

    /// `session-text`: the text of the session.
    pub fn session_text(session: &Session) -> String {
        session.state.lock().unwrap().text.clone()
    }

    // -----------------------------------------------------------------------
    // Painting
    // -----------------------------------------------------------------------

    /// `repaint`: draw the session on the viewport.
    pub fn repaint(session: &Session, viewport: &Viewport) {
        let (cols, rows) = terminal_size();
        let cols = cols.max(1) as usize;
        let rows = rows.max(2) as usize;

        let state = session.state.lock().unwrap();
        let top = viewport.load(Ordering::Relaxed).saturating_sub(1);
        let lines: Vec<&str> = state.text.split('\n').collect();

        let mut out = String::new();
        out.push_str("\u{1b}[H");
        for row in 0..rows - 1 {
            let line = lines.get(top + row).copied().unwrap_or("");
            let mut width = 0usize;
            for ch in line.chars() {
                if width >= cols {
                    break;
                }
                out.push(ch);
                width += 1;
            }
            out.push_str("\u{1b}[K");
            if row + 1 < rows - 1 {
                out.push_str("\r\n");
            }
        }

        let (cursor_line, cursor_col) = cursor_position(&state.text, state.cursor);
        let dirty = state.dirty || UNSAVED.load(Ordering::Relaxed);
        let marker = if dirty { "*" } else { " " };
        let status = format!(
            " {}{} {}:{} ",
            marker, state.layer, cursor_line, cursor_col
        );

        out.push_str(&format!("\u{1b}[{};1H", rows));
        let mut width = 0usize;
        for ch in status.chars() {
            if width >= cols {
                break;
            }
            out.push(ch);
            width += 1;
        }
        out.push_str("\u{1b}[K");

        let screen_row = cursor_line.saturating_sub(top).clamp(1, rows - 1);
        let screen_col = cursor_col.min(cols.saturating_sub(1)) + 1;
        out.push_str(&format!("\u{1b}[{};{}H", screen_row, screen_col));

        drop(state);
        display(&out);
        face_write(&out);
    }

    fn face_write(text: &str) {
        if let Some(out) = FACE.lock().unwrap().as_mut() {
            let _ = out.write_all(text.as_bytes());
            let _ = out.flush();
        }
    }

    /// The 1-based line and column of a byte offset in `text`.
    fn cursor_position(text: &str, cursor: usize) -> (usize, usize) {
        let cursor = cursor.min(text.len());
        let mut line = 1;
        let mut col = 1;
        for (index, ch) in text.char_indices() {
            if index >= cursor {
                break;
            }
            if ch == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
        }
        (line, col)
    }

    /// The nearest char boundary at or before `offset`.
    fn clamp_boundary(text: &str, offset: usize) -> usize {
        let mut offset = offset.min(text.len());
        while offset > 0 && !text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    // -----------------------------------------------------------------------
    // Keys
    // -----------------------------------------------------------------------

    /// Whether the key loop was asked to quit.
    static QUIT: AtomicBool = AtomicBool::new(false);

    /// Tabs waiting to be opened, used by the tab key.
    static TAB_QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    /// Whether the gutter cache is stale.
    static GUTTER_STALE: AtomicBool = AtomicBool::new(false);

    /// Whether the git cache is stale.
    static GIT_STALE: AtomicBool = AtomicBool::new(false);

    /// `gutter-stale!`: mark the gutter cache stale.
    pub fn gutter_stale() {
        GUTTER_STALE.store(true, Ordering::Relaxed);
    }

    /// `git-stale!`: mark the git cache stale.
    pub fn git_stale() {
        GIT_STALE.store(true, Ordering::Relaxed);
    }

    /// `key-loop`: read keys until the user switches tabs or quits.
    pub fn key_loop(session: &Session, input: InputPort, viewport: &Viewport) {
        QUIT.store(false, Ordering::Relaxed);
        let mut input = input;
        let mut escape: Vec<u8> = Vec::new();
        let mut utf8: Vec<u8> = Vec::new();

        loop {
            if QUIT.load(Ordering::Relaxed) || TAB_SWITCH.lock().unwrap().is_some() {
                break;
            }

            let mut byte = [0u8; 1];
            match input.read(&mut byte) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let key = byte[0];

            if !escape.is_empty() {
                escape.push(key);
                if escape.len() == 2 && escape[1] != b'[' {
                    escape.clear();
                    handle_key(session, viewport, key);
                } else if escape.len() >= 3 {
                    handle_escape(session, viewport, &escape);
                    escape.clear();
                }
                continue;
            }

            if key == 0x1b {
                escape.push(key);
                continue;
            }

            if !utf8.is_empty() || key >= 0x80 {
                utf8.push(key);
                match std::str::from_utf8(&utf8) {
                    Ok(text) => {
                        if let Some(ch) = text.chars().next() {
                            insert(session, ch);
                            run_dirty_hook();
                            run_notify_repaint();
                        }
                        utf8.clear();
                    }
                    Err(err) => {
                        if err.error_len().is_some() || utf8.len() >= 4 {
                            utf8.clear();
                        }
                    }
                }
                continue;
            }

            handle_key(session, viewport, key);
        }
    }

    fn handle_key(session: &Session, viewport: &Viewport, key: u8) {
        match key {
            // Ctrl-Q: quit.
            0x11 => QUIT.store(true, Ordering::Relaxed),
            // Ctrl-S: save.
            0x13 => {
                save(session);
                run_edit_hook();
                run_notify_repaint();
            }
            // Ctrl-L: repaint.
            0x0c => run_notify_repaint(),
            // Ctrl-N: scroll down.
            0x0e => {
                scroll(viewport, 1);
                run_notify_repaint();
            }
            // Ctrl-P: scroll up.
            0x10 => {
                scroll(viewport, -1);
                run_notify_repaint();
            }
            // Ctrl-T: switch to a queued tab.
            0x14 => {
                let next = TAB_QUEUE.lock().unwrap().pop();
                if let Some(next) = next {
                    *TAB_SWITCH.lock().unwrap() = Some(next);
                }
            }
            // Backspace.
            0x7f | 0x08 => {
                backspace(session);
                run_dirty_hook();
                run_notify_repaint();
            }
            // Enter.
            b'\r' | b'\n' => {
                insert(session, '\n');
                run_dirty_hook();
                run_notify_repaint();
            }
            // Printable ASCII.
            key if key >= 0x20 => {
                insert(session, key as char);
                run_dirty_hook();
                run_notify_repaint();
            }
            _ => {}
        }
    }

    fn handle_escape(session: &Session, viewport: &Viewport, sequence: &[u8]) {
        match sequence.get(2).copied() {
            // Up and down scroll the viewport.
            Some(b'A') => scroll(viewport, -1),
            Some(b'B') => scroll(viewport, 1),
            // Left and right move the cursor.
            Some(b'C') => move_cursor(session, true),
            Some(b'D') => move_cursor(session, false),
            // Home and end move within the line.
            Some(b'H') => move_line_start(session),
            Some(b'F') => move_line_end(session),
            _ => return,
        }
        run_notify_repaint();
    }

    fn scroll(viewport: &Viewport, delta: isize) {
        let current = viewport.load(Ordering::Relaxed);
        let next = if delta < 0 {
            current.saturating_sub((-delta) as usize).max(1)
        } else {
            current + delta as usize
        };
        viewport.store(next, Ordering::Relaxed);
    }

    fn insert(session: &Session, ch: char) {
        let mut state = session.state.lock().unwrap();
        let cursor = clamp_boundary(&state.text, state.cursor);
        state.text.insert(cursor, ch);
        state.cursor = cursor + ch.len_utf8();
        state.dirty = true;
    }

    fn backspace(session: &Session) {
        let mut state = session.state.lock().unwrap();
        let cursor = clamp_boundary(&state.text, state.cursor);
        if cursor == 0 {
            return;
        }
        let mut start = cursor - 1;
        while start > 0 && !state.text.is_char_boundary(start) {
            start -= 1;
        }
        state.text.drain(start..cursor);
        state.cursor = start;
        state.dirty = true;
    }

    fn move_cursor(session: &Session, forward: bool) {
        let mut state = session.state.lock().unwrap();
        let length = state.text.len();
        let mut cursor = state.cursor.min(length);
        if forward {
            if cursor < length {
                cursor += 1;
                while cursor < length && !state.text.is_char_boundary(cursor) {
                    cursor += 1;
                }
            }
        } else if cursor > 0 {
            cursor -= 1;
            while cursor > 0 && !state.text.is_char_boundary(cursor) {
                cursor -= 1;
            }
        }
        state.cursor = cursor;
    }

    fn move_line_start(session: &Session) {
        let mut state = session.state.lock().unwrap();
        let cursor = clamp_boundary(&state.text, state.cursor);
        state.cursor = state.text[..cursor]
            .rfind('\n')
            .map(|index| index + 1)
            .unwrap_or(0);
    }

    fn move_line_end(session: &Session) {
        let mut state = session.state.lock().unwrap();
        let cursor = clamp_boundary(&state.text, state.cursor);
        state.cursor = state.text[cursor..]
            .find('\n')
            .map(|index| cursor + index)
            .unwrap_or(state.text.len());
    }

    fn save(session: &Session) {
        let mut state = session.state.lock().unwrap();
        let _ = std::fs::write(&session.file, state.text.as_bytes());
        let _ = std::fs::write(&session.journal, b"");
        state.dirty = false;
        UNSAVED.store(false, Ordering::Relaxed);
    }

    // -----------------------------------------------------------------------
    // Paths
    // -----------------------------------------------------------------------

    /// `journal-path-for`: the journal a file's edits go to.
    pub fn journal_path_for(path: &Path) -> PathBuf {
        let base = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| PathBuf::from(home).join(".local").join("state"))
            })
            .unwrap_or_else(std::env::temp_dir);

        let mut name = String::new();
        for component in path.components() {
            if !name.is_empty() {
                name.push('%');
            }
            name.push_str(&component.as_os_str().to_string_lossy());
        }
        name.push_str(".journal");

        base.join("omarchy").join("journal").join(name)
    }
}
