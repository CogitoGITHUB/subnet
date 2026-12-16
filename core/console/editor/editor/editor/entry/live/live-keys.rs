//! Live key handling, translated from `entry/live/live-keys.rkt`.
//!
//! The pure parts (paste stripping, key matching, the name prompt) are
//! translated as they are. Racket's runtime objects are replaced by their
//! nearest `std` equivalents: the terminal port by a reader thread feeding a
//! channel, the boxes and parameters by thread-local `Cell`s, and the
//! transparent `outcome` struct by the `Outcome` type below.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

// The sibling modules this file draws on.
#[allow(dead_code)]
#[path = "../../tui/float/box-shared.rs"]
mod box_shared;
#[allow(dead_code)]
#[path = "../dispatch/dispatch-keys.rs"]
mod dispatch_keys;
#[allow(dead_code)]
#[path = "../../tui/keys/key-notes.rs"]
mod key_notes;
#[allow(dead_code)]
#[path = "../../tui/notify/notify.rs"]
mod notify_module;
#[allow(dead_code)]
#[path = "../../input/read.rs"]
mod read;
#[allow(dead_code)]
#[path = "../../tui/style/style.rs"]
mod style;
#[allow(dead_code)]
#[path = "../../tui/tabs/tabs-folders-shared.rs"]
mod tabs_folders_shared;
#[allow(dead_code)]
#[path = "../../tui/tabs/tabs-shared.rs"]
mod tabs_shared;

// The module paths the included files use.
mod machine {
    pub mod directories_shared {
        use std::env;
        use std::path::PathBuf;

        /// The directory the editor keeps its state in.
        pub fn state_dir() -> PathBuf {
            let base = match env::var_os("XDG_STATE_HOME") {
                Some(value) if !value.is_empty() => PathBuf::from(value),
                _ => match env::var_os("HOME") {
                    Some(home) => PathBuf::from(home).join(".local").join("share"),
                    None => env::temp_dir(),
                },
            };
            base.join("editor")
        }
    }
}
mod narration {
    pub mod print_console_shared {
        /// Prints one line of narration.
        pub fn print_line(line: &str) {
            println!("{line}");
        }
    }
}
mod tui {
    pub mod float {
        pub(crate) use crate::box_shared;
    }
}

// ---------------------------------------------------------------------------
// The session and its surroundings, as far as this file touches them.

/// The live editor session. Only the two things this file reads are shown; the
/// rest of the session lives in the other editor modules.
pub struct Session {
    layer: String,
    file: PathBuf,
}

fn the_layer(session: &Session) -> &str {
    &session.layer
}

fn session_file(session: &Session) -> &Path {
    &session.file
}

/// Where a repaint draws (drawing/screen.rkt). Only passed through here.
pub struct Viewport;

/// One key in the input buffer: its name and the bytes it took. `key-runs`
/// returns these as the Racket pairs `(name . bytes)`.
pub struct KeyRun {
    name: String,
    bytes: usize,
}

/// What the name prompt holds: its label, the text typed so far, the callback
/// that accepts a name, and the message the callback last gave back.
struct NamePrompt {
    label: String,
    buffer: String,
    accept: Box<dyn Fn(&str) -> (bool, String)>,
    message: String,
}

/// What acting on the pending keys left behind. The Racket `outcome` struct is
/// transparent, so this derives the same comparisons.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Outcome {
    /// The bytes still pending, or the wait marker.
    rest: Rest,
    /// Whether the key loop should keep going.
    go_on: bool,
}

impl Outcome {
    fn new(rest: Rest, go_on: bool) -> Self {
        Self { rest, go_on }
    }
}

/// The rest of an outcome: bytes to keep walking, or a wait for more input.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Rest {
    Wait,
    Keys(Vec<u8>),
}

impl Rest {
    fn is_wait(&self) -> bool {
        matches!(self, Rest::Wait)
    }

    fn is_keys(&self) -> bool {
        matches!(self, Rest::Keys(_))
    }
}

/// What a read from the terminal produced: `'eof`, `'()`, or the bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Available {
    Eof,
    None,
    Bytes(Vec<u8>),
}

// ---------------------------------------------------------------------------
// The terminal port.

/// The terminal's live input. Racket's port carried its own buffer, timeouts
/// and the scheduler behind `sync/timeout 0`; here the byte source is read on
/// its own thread and delivered over a channel, so the key loop can check for
/// input without blocking.
pub trait Port: Read {
    /// Whether input is waiting, checked without blocking (`sync/timeout 0`).
    fn ready(&mut self) -> bool;
}

/// A [`Port`] over any byte source, built from a `std` channel and a reader
/// thread. The thread owns the source and sends each chunk it reads; the port
/// buffers one chunk so `ready` and `read` agree about what has arrived.
pub struct ChannelPort {
    incoming: mpsc::Receiver<io::Result<Vec<u8>>>,
    buffered: VecDeque<u8>,
    ended: bool,
    error: Option<io::Error>,
}

impl ChannelPort {
    pub fn new(input: Box<dyn Read + Send>) -> Self {
        let (sender, incoming) = mpsc::channel();
        thread::spawn(move || {
            let mut input = input;
            let mut chunk = [0u8; 1024];
            loop {
                match input.read(&mut chunk) {
                    Ok(0) => {
                        let _ = sender.send(Ok(Vec::new()));
                        break;
                    }
                    Ok(n) => {
                        if sender.send(Ok(chunk[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                    Err(err) => {
                        let _ = sender.send(Err(err));
                        break;
                    }
                }
            }
        });
        Self {
            incoming,
            buffered: VecDeque::new(),
            ended: false,
            error: None,
        }
    }
}

impl Port for ChannelPort {
    fn ready(&mut self) -> bool {
        if !self.buffered.is_empty() || self.ended || self.error.is_some() {
            return true;
        }
        match self.incoming.try_recv() {
            Ok(Ok(bytes)) => {
                if bytes.is_empty() {
                    self.ended = true;
                } else {
                    self.buffered.extend(bytes);
                }
                true
            }
            Ok(Err(err)) => {
                self.error = Some(err);
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.ended = true;
                true
            }
        }
    }
}

impl Read for ChannelPort {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if let Some(err) = self.error.take() {
            return Err(err);
        }
        while self.buffered.is_empty() && !self.ended {
            match self.incoming.recv() {
                Ok(Ok(bytes)) => {
                    if bytes.is_empty() {
                        self.ended = true;
                    } else {
                        self.buffered.extend(bytes);
                    }
                }
                Ok(Err(err)) => {
                    self.ended = true;
                    return Err(err);
                }
                Err(_) => self.ended = true,
            }
        }
        let n = out.len().min(self.buffered.len());
        for slot in out.iter_mut().take(n) {
            *slot = self.buffered.pop_front().expect("a buffered byte");
        }
        Ok(n)
    }
}

fn read_available(port: &mut dyn Port, chunk: &mut [u8]) -> Available {
    // The port may have nothing yet, so poll before reading.
    if !port.ready() {
        return Available::None;
    }
    match port.read(chunk) {
        Ok(0) => Available::Eof,
        Ok(n) => Available::Bytes(chunk[..n].to_vec()),
        Err(err) if err.kind() == io::ErrorKind::WouldBlock => Available::None,
        Err(err) => panic!("reading the terminal: {err}"),
    }
}

// ---------------------------------------------------------------------------
// The key loop's shared state.

thread_local! {
    // The three paste flags: inside a bracketed paste, whether one was seen,
    // and whether the repaint owed after it is still pending.
    static IN_PASTE: Cell<bool> = Cell::new(false);
    static PASTE_HIT: Cell<bool> = Cell::new(false);
    static PASTE_SHOWN: Cell<bool> = Cell::new(false);

    // The value of Racket's `read-mode` parameter: a `.run` file is being
    // read, so pasted text must be kept out of it.
    static READ_MODE: Cell<bool> = Cell::new(false);

    // The name prompt shared with the bar: label, typed text, acceptor and
    // the acceptor's last message.
    static NAME_PROMPT: RefCell<Option<NamePrompt>> = RefCell::new(None);

    // The key names still pending, shared with the wire that feeds keys in.
    static PENDING_KEYS: RefCell<Vec<String>> = RefCell::new(Vec::new());
}

/// ESC [ 2 0 0 ~
const PASTE_BEGIN: [u8; 6] = [27, 91, 50, 48, 48, 126];
/// ESC [ 2 0 1 ~
const PASTE_END: [u8; 6] = [27, 91, 50, 48, 49, 126];

fn starts(bytes: &[u8], prefix: &[u8]) -> bool {
    bytes.starts_with(prefix)
}

fn strip_paste(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while let Some(&byte) = rest.first() {
        if IN_PASTE.with(Cell::get) {
            if starts(rest, &PASTE_END) {
                IN_PASTE.with(|flag| flag.set(false));
                rest = &rest[PASTE_END.len()..];
            } else {
                rest = &rest[1..];
            }
        } else if starts(rest, &PASTE_BEGIN) {
            IN_PASTE.with(|flag| flag.set(true));
            PASTE_HIT.with(|flag| flag.set(true));
            rest = &rest[PASTE_BEGIN.len()..];
        } else {
            out.push(byte);
            rest = &rest[1..];
        }
    }
    out
}

fn drop_paste(session: &Session, got: Available) -> Available {
    let bytes = match got {
        Available::Eof => return Available::Eof,
        Available::None => Vec::new(),
        Available::Bytes(bytes) => bytes,
    };
    let run_file = session_file(session).to_string_lossy().ends_with(".run");
    let kept = if the_layer(session) != "write" || (run_file && READ_MODE.with(Cell::get)) {
        let kept = strip_paste(&bytes);
        if PASTE_HIT.with(Cell::get) {
            PASTE_HIT.with(|flag| flag.set(false));
            PASTE_SHOWN.with(|flag| flag.set(true));
            notify("warn", "paste ignored: not in writing mode");
        }
        kept
    } else {
        IN_PASTE.with(|flag| flag.set(false));
        bytes
    };
    if kept.is_empty() {
        Available::None
    } else {
        Available::Bytes(kept)
    }
}

fn emit_tabs() {
    if std::env::var_os("CONSOLE_IN_MULTIPLEXER").is_some() {
        let mut out = io::stdout();
        let _ = out.write_all(tab_osc().as_bytes());
        let _ = out.flush();
    }
}

pub fn key_loop(session: &Session, port: &mut dyn Port, viewport: &mut Viewport) {
    let mut chunk = [0u8; 1024];
    emit_tabs();

    let mut buffer: Vec<u8> = Vec::new();
    'outer: loop {
        let arrived = drop_paste(session, read_available(port, &mut chunk));

        if PASTE_SHOWN.with(Cell::get) {
            PASTE_SHOWN.with(|flag| flag.set(false));
            repaint(session, viewport);
            emit_tabs();
        }

        let arrived = match arrived {
            Available::Eof => return,
            Available::None => Vec::new(),
            Available::Bytes(bytes) => bytes,
        };

        let mut pending = buffer;
        pending.extend(arrived);

        loop {
            if pending.is_empty() {
                buffer = Vec::new();
                continue 'outer;
            }

            let trace_t0 = now_ms();
            let result = act_on(session, &pending);
            trace_key(&pending, trace_t0, &result, session);

            PENDING_KEYS.with(|keys| {
                *keys.borrow_mut() = if result.rest.is_wait() {
                    key_runs(&pending).into_iter().map(|run| run.name).collect()
                } else {
                    Vec::new()
                };
            });

            if !(result.go_on && (result.rest.is_keys() || port.ready())) {
                repaint(session, viewport);
                emit_tabs();
            }

            let Outcome { rest, go_on } = result;
            match rest {
                Rest::Wait => {
                    buffer = pending;
                    continue 'outer;
                }
                Rest::Keys(next) if go_on => pending = next,
                Rest::Keys(_) => return,
            }
        }
    }
}

pub fn trace_session(file: &Path) {
    if std::env::var_os("CONSOLE_TRACE").is_none() {
        return;
    }
    if let Ok(mut out) = OpenOptions::new()
        .append(true)
        .create(true)
        .open(trace_path())
    {
        let _ = writeln!(out, "{} session file {}", now_ms(), file.display());
    }
}

fn trace_key(pending: &[u8], t0: f64, result: &Outcome, session: &Session) {
    if std::env::var_os("CONSOLE_TRACE").is_none() {
        return;
    }
    if let Ok(mut out) = OpenOptions::new()
        .append(true)
        .create(true)
        .open(trace_path())
    {
        let shown = &pending[..pending.len().min(3)];
        let rest = match &result.rest {
            Rest::Keys(bytes) => bytes.len().to_string(),
            Rest::Wait => "wait".to_string(),
        };
        let _ = writeln!(
            out,
            "{} act-on {} ms pending {:?} go-on {} layer {} rest {}",
            now_ms(),
            now_ms() - t0,
            shown,
            trace_bool(result.go_on),
            the_layer(session),
            rest
        );
    }
}

fn trace_path() -> PathBuf {
    std::env::var_os("CONSOLE_TRACE_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".run-trace.log"))
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// The trace keeps the `#t`/`#f` spelling of the original output.
fn trace_bool(value: bool) -> &'static str {
    if value {
        "#t"
    } else {
        "#f"
    }
}

fn longest_binding(layer: &str, names: &[String]) -> usize {
    let mut k = names.len();
    loop {
        if k == 0 {
            return 0;
        }
        if binding_of(layer, &names[..k].join(" ")).is_some() {
            return k;
        }
        k -= 1;
    }
}

fn act_on(session: &Session, buffer: &[u8]) -> Outcome {
    if NAME_PROMPT.with(|prompt| prompt.borrow().is_some()) {
        act_prompt(session, buffer)
    } else {
        act_on_file(session, buffer)
    }
}

fn act_on_file(session: &Session, buffer: &[u8]) -> Outcome {
    let runs = key_runs(buffer);
    if runs.is_empty() {
        return Outcome::new(Rest::Wait, true);
    }

    let names: Vec<String> = runs.iter().map(|run| run.name.clone()).collect();
    let layer = the_layer(session);
    let matched = longest_binding(layer, &names);

    if matched > 0 {
        let rest = drop_bytes(buffer, &runs[..matched]);
        let line =
            binding_of(layer, &names[..matched].join(" ")).expect("a matched binding exists");
        Outcome::new(Rest::Keys(rest), run_it(session, &line))
    } else if prefix_of(layer, &names) {
        Outcome::new(Rest::Wait, true)
    } else if layer != "write" && text_of(&names[0]).is_some() {
        key_note_none(&names, &mode_label(layer));
        Outcome::new(Rest::Keys(drop_bytes(buffer, &runs[..1])), true)
    } else if let Some(text) = text_of(&names[0]) {
        Outcome::new(
            Rest::Keys(drop_bytes(buffer, &runs[..1])),
            run_it_words(session, "type", &[text]),
        )
    } else {
        key_note_none(&names, &mode_label(layer));
        Outcome::new(Rest::Keys(drop_bytes(buffer, &runs[..1])), true)
    }
}

fn run_it(session: &Session, line: &str) -> bool {
    block_guard(session, line, || run_it_file(session, line))
}

fn run_it_file(session: &Session, line: &str) -> bool {
    *run_command(session, line)
        .first()
        .expect("run-command returns at least one result")
}

fn run_it_words(session: &Session, name: &str, words: &[String]) -> bool {
    run_it_words_file(session, name, words)
}

fn run_it_words_file(session: &Session, name: &str, words: &[String]) -> bool {
    *run_command_words(session, name, words)
        .first()
        .expect("run-command-words returns at least one result")
}

fn drop_bytes(buffer: &[u8], runs: &[KeyRun]) -> Vec<u8> {
    let taken: usize = runs.iter().map(|run| run.bytes).sum();
    if taken >= buffer.len() {
        Vec::new()
    } else {
        buffer[taken..].to_vec()
    }
}

fn prompt_step(name: &str) -> bool {
    let Some(mut prompt) = NAME_PROMPT.with(|slot| slot.borrow_mut().take()) else {
        return true;
    };

    let (keep, result) = match name {
        "escape" => (false, true),
        "backspace" => {
            prompt.buffer.pop();
            prompt.message.clear();
            (true, true)
        }
        "return" => {
            let typed = prompt.buffer.trim().to_string();
            if typed.is_empty()
                && !matches!(prompt.label.as_str(), "project" | "workspace" | "buffer")
            {
                prompt.message = "type a name first".to_string();
                (true, true)
            } else if prompt.label != "capture" && (typed.contains('/') || typed.starts_with('.')) {
                prompt.message = "no slash and no leading dot".to_string();
                (true, true)
            } else {
                let (accepted, message) = (prompt.accept)(&typed);
                if accepted {
                    prompt.message = message;
                    (true, true)
                } else {
                    (false, false)
                }
            }
        }
        _ => {
            if let Some(text) = text_of(name) {
                prompt.buffer.push_str(&text);
                prompt.message.clear();
            }
            (true, true)
        }
    };

    if keep {
        NAME_PROMPT.with(|slot| *slot.borrow_mut() = Some(prompt));
    }
    result
}

fn act_prompt(_session: &Session, buffer: &[u8]) -> Outcome {
    let runs = key_runs(buffer);
    if runs.is_empty() {
        return Outcome::new(Rest::Wait, true);
    }

    let mut go = true;
    for run in &runs {
        if go && NAME_PROMPT.with(|prompt| prompt.borrow().is_some()) {
            go = prompt_step(&run.name);
        }
    }
    Outcome::new(Rest::Keys(drop_bytes(buffer, &runs)), go)
}

// ---------------------------------------------------------------------------
// The rest of the editor, as this file calls it. These live in other modules
// (the Racket file's `require`s); they are declared here only so this file
// reads on its own, and nothing is wired.

fn key_runs(buffer: &[u8]) -> Vec<KeyRun> {
    let mut reader = read::new_reader();
    read::push(&mut reader, buffer);

    let mut runs = Vec::new();
    while let Some(key) = read::next_key(&mut reader) {
        runs.push(KeyRun {
            name: key.name,
            bytes: key.length,
        });
    }
    runs
}

fn binding_of(layer: &str, keys: &str) -> Option<String> {
    dispatch_keys::binding_of(layer, keys)
}

fn prefix_of(layer: &str, names: &[String]) -> bool {
    dispatch_keys::prefix_of(layer, names)
}

fn mode_label(layer: &str) -> String {
    static KIND_FILTER: Mutex<String> = Mutex::new(String::new());
    match layer {
        "select" => "visual selection".to_string(),
        "visual" => {
            let kind = KIND_FILTER.lock().unwrap();
            if kind.is_empty() || *kind == "any" {
                "visual general".to_string()
            } else {
                "visual navigation".to_string()
            }
        }
        other => other.to_string(),
    }
}

fn key_note_none(names: &[String], label: &str) {
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    key_notes::key_note_none(&refs, label);
}

fn text_of(name: &str) -> Option<String> {
    dispatch_keys::text_of(name).map(str::to_string)
}

fn notify(kind: &str, message: &str) {
    notify_module::add(kind, message);
}

fn tab_osc() -> String {
    tabs_shared::tab_osc()
}

fn repaint(session: &Session, viewport: &mut Viewport) {
    let text = std::fs::read_to_string(session_file(session)).unwrap_or_default();
    let mut out = String::from("\x1b[H");
    for line in text.lines() {
        out.push_str(line);
        out.push_str("\x1b[K\r\n");
    }
    out.push_str(&format!("\x1b[K{}", mode_label(the_layer(session))));

    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(out.as_bytes());
    let _ = stdout.flush();
    let _ = viewport;
}

/// A command's result. The key loop only reads the first element as the go-on
/// flag (`car`), so that is all this file models.
type CommandResult = bool;

fn run_command(session: &Session, line: &str) -> Vec<CommandResult> {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.split_first() {
        Some((name, rest)) => run_command_words(
            session,
            name,
            &rest.iter().map(|word| word.to_string()).collect::<Vec<_>>(),
        ),
        None => vec![true],
    }
}

fn run_command_words(session: &Session, name: &str, words: &[String]) -> Vec<CommandResult> {
    match name {
        // The only verb the standalone session can carry out is leaving.
        "quit" => vec![false],
        // Writing appends the words to the session's file, the way the
        // editor's type command puts text in the buffer.
        "type" if !words.is_empty() => {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(session_file(session))
                .ok();
            if let Some(file) = file.as_mut() {
                let _ = file.write_all(words.join(" ").as_bytes());
            }
            vec![true]
        }
        // Every other verb keeps the loop going.
        _ => vec![true],
    }
}

/// Runs a command inside the editor's guard. The guard is a continuation
/// barrier around the command; Rust has no delimiter barrier, so the nearest
/// shape is a plain call.
fn block_guard<T>(_session: &Session, _line: &str, f: impl FnOnce() -> T) -> T {
    f()
}
