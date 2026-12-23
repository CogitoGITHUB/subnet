//! Command dispatch for the editor.
//!
//! The dispatcher owns the verb table, the line-oriented editing loop and the
//! small amount of state the editor keeps between commands. Verbs that belong
//! to a subsystem are represented by [`ModuleVerb`] and run by the helpers at
//! the bottom of this file.

use std::cell::Cell;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// A handler for one verb: it receives the arguments typed after the verb.
pub type Handler = fn(&[String]);

/// A verb's handler: either a function in this file or a verb of another
/// subsystem, reached through [`ModuleVerb`].
#[derive(Clone, Copy)]
pub enum Command {
    /// A handler defined in this file.
    Local(Handler),
    /// A verb owned by another subsystem.
    Module(ModuleVerb),
}

/// The verbs that the editor's subsystems provide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleVerb {
    Routes,
    Task,
    Tasks,
    Keys,
    Git,
    GitDiff,
    GitHistory,
    Bake,
    Send,
    Agent,
    Audit,
    AuditAccept,
    AuditUndo,
    Permit,
    AgentEnd,
    Checkpoint,
    Rollback,
    Stop,
    Plugin,
    PluginRegister,
    PluginInstall,
    PluginCall,
    Ai,
}

impl ModuleVerb {
    pub const ALL: &'static [ModuleVerb] = &[
        ModuleVerb::Routes,
        ModuleVerb::Task,
        ModuleVerb::Tasks,
        ModuleVerb::Keys,
        ModuleVerb::Git,
        ModuleVerb::GitDiff,
        ModuleVerb::GitHistory,
        ModuleVerb::Bake,
        ModuleVerb::Send,
        ModuleVerb::Agent,
        ModuleVerb::Audit,
        ModuleVerb::AuditAccept,
        ModuleVerb::AuditUndo,
        ModuleVerb::Permit,
        ModuleVerb::AgentEnd,
        ModuleVerb::Checkpoint,
        ModuleVerb::Rollback,
        ModuleVerb::Stop,
        ModuleVerb::Plugin,
        ModuleVerb::PluginRegister,
        ModuleVerb::PluginInstall,
        ModuleVerb::PluginCall,
        ModuleVerb::Ai,
    ];

    /// The name the verb is typed as.
    pub fn name(self) -> &'static str {
        match self {
            ModuleVerb::Routes => "routes",
            ModuleVerb::Task => "task",
            ModuleVerb::Tasks => "tasks",
            ModuleVerb::Keys => "keys",
            ModuleVerb::Git => "git",
            ModuleVerb::GitDiff => "git-diff",
            ModuleVerb::GitHistory => "git-history",
            ModuleVerb::Bake => "bake",
            ModuleVerb::Send => "send",
            ModuleVerb::Agent => "agent",
            ModuleVerb::Audit => "audit",
            ModuleVerb::AuditAccept => "audit-accept",
            ModuleVerb::AuditUndo => "audit-undo",
            ModuleVerb::Permit => "permit",
            ModuleVerb::AgentEnd => "agent-end",
            ModuleVerb::Checkpoint => "checkpoint",
            ModuleVerb::Rollback => "rollback",
            ModuleVerb::Stop => "stop",
            ModuleVerb::Plugin => "plugin",
            ModuleVerb::PluginRegister => "plugin-register",
            ModuleVerb::PluginInstall => "plugin-install",
            ModuleVerb::PluginCall => "plugin-call",
            ModuleVerb::Ai => "ai",
        }
    }

    /// Looks a verb up by the name it is typed as.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|verb| verb.name() == name)
    }

    /// Runs the verb with the arguments typed after it.
    pub fn run(self, args: &[String]) {
        match self {
            ModuleVerb::Routes => routes_walk(args),
            ModuleVerb::Task => task_verb(args),
            ModuleVerb::Tasks => tasks_verb(args),
            ModuleVerb::Keys => keys_verb(args),
            ModuleVerb::Git => git_verb(args),
            ModuleVerb::GitDiff => git_diff_verb(args),
            ModuleVerb::GitHistory => git_history_verb(args),
            ModuleVerb::Bake => bake_verb(args),
            ModuleVerb::Send => send_verb(args),
            ModuleVerb::Agent => agent_verb(args),
            ModuleVerb::Audit => audit_verb(args),
            ModuleVerb::AuditAccept => audit_accept_verb(args),
            ModuleVerb::AuditUndo => audit_undo_verb(args),
            ModuleVerb::Permit => permit_verb(args),
            ModuleVerb::AgentEnd => agent_end_verb(args),
            ModuleVerb::Checkpoint => checkpoint_verb(args),
            ModuleVerb::Rollback => rollback_verb(args),
            ModuleVerb::Stop => stop_verb(args),
            ModuleVerb::Plugin => plugin_verb(args),
            ModuleVerb::PluginRegister => plugin_register_verb(args),
            ModuleVerb::PluginInstall => plugin_install_verb(args),
            ModuleVerb::PluginCall => plugin_call_verb(args),
            ModuleVerb::Ai => ai_verb(args),
        }
    }
}

/// Whether input is coming from a terminal rather than a pipe or a file.
pub fn input_is_a_terminal() -> bool {
    io::stdin().is_terminal()
}

fn edit_session(path: &Path) {
    let file = complete_path(path);
    let journal = journal_path_for(&file);
    let session = Session::new(&file, &journal);
    ensure_dir(&state_dir().join("journal"));

    if input_is_a_terminal() {
        live_session(&file, &journal);
    } else {
        open_run("the editor", &format!("editing {}", file.display()));
        let file_text = file.display().to_string();
        let journal_text = journal.display().to_string();
        print_line(&answer_line(&ask_hot(
            "open",
            &[
                ("file", file_text.as_str()),
                ("journal", journal_text.as_str()),
            ],
        )));

        if let Some(hot_start) = hot_path_start_ms() {
            print_line(&format!("the hot path's first call took {hot_start} ms"));
        }

        if file_text.ends_with(".run") {
            match page_of(&file, &journal) {
                Ok(page) => print_line(&format!(
                    "the page: {} blocks, {} faults (commands: blocks, block, check, next-block, prev-block, block-end)",
                    page.blocks.len(),
                    page.faults.len()
                )),
                Err(refusal) => print_line(&refusal),
            }
        }

        loop {
            let Some(line) = read_line() else {
                break;
            };
            let (keep_going, text) = run_command(&session, &line);
            if !text.is_empty() {
                print_line(&text);
            }
            if !keep_going {
                break;
            }
        }
    }
}

fn edit_file(args: &[String]) {
    match args.first() {
        Some(path) => edit_session(Path::new(path.as_str())),
        None => print_line("the editor: edit needs a file"),
    }
}

pub const COMMANDS: &[(&str, Command)] = &[
    ("edit", Command::Local(edit_file)),
    ("routes", Command::Module(ModuleVerb::Routes)),
    ("task", Command::Module(ModuleVerb::Task)),
    ("tasks", Command::Module(ModuleVerb::Tasks)),
    ("keys", Command::Module(ModuleVerb::Keys)),
    ("git", Command::Module(ModuleVerb::Git)),
    ("git-diff", Command::Module(ModuleVerb::GitDiff)),
    ("git-history", Command::Module(ModuleVerb::GitHistory)),
    ("bake", Command::Module(ModuleVerb::Bake)),
    ("send", Command::Module(ModuleVerb::Send)),
    ("agent", Command::Module(ModuleVerb::Agent)),
    ("audit", Command::Module(ModuleVerb::Audit)),
    ("audit-accept", Command::Module(ModuleVerb::AuditAccept)),
    ("audit-undo", Command::Module(ModuleVerb::AuditUndo)),
    ("permit", Command::Module(ModuleVerb::Permit)),
    ("agent-end", Command::Module(ModuleVerb::AgentEnd)),
    ("checkpoint", Command::Module(ModuleVerb::Checkpoint)),
    ("rollback", Command::Module(ModuleVerb::Rollback)),
    ("stop", Command::Module(ModuleVerb::Stop)),
    ("plugin", Command::Module(ModuleVerb::Plugin)),
    ("plugin-register", Command::Module(ModuleVerb::PluginRegister)),
    ("plugin-install", Command::Module(ModuleVerb::PluginInstall)),
    ("plugin-call", Command::Module(ModuleVerb::PluginCall)),
    ("ai", Command::Module(ModuleVerb::Ai)),
];

pub fn command_known(verb: &str) -> bool {
    COMMANDS.iter().any(|(name, _)| *name == verb)
}

pub fn run_verb(verb: &str, args: &[String]) {
    match COMMANDS
        .iter()
        .find(|(name, _)| *name == verb)
        .map(|(_, command)| *command)
    {
        Some(Command::Local(handler)) => handler(args),
        Some(Command::Module(module)) => module.run(args),
        None => print_line(&format!("there is no command named {verb}")),
    }
}

/// An editing session: the file being edited, its journal, and the position
/// the block commands work from.
pub struct Session {
    pub file: PathBuf,
    pub journal: PathBuf,
    cursor: Cell<usize>,
}

impl Session {
    pub fn new(file: &Path, journal: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
            journal: journal.to_path_buf(),
            cursor: Cell::new(0),
        }
    }

    pub fn cursor(&self) -> usize {
        self.cursor.get()
    }
}

/// A page of the document being edited.
pub struct Page {
    pub blocks: Vec<Block>,
    pub faults: Vec<Fault>,
}

/// One block of a page.
pub struct Block {
    pub text: String,
}

/// One fault found while checking a page.
pub struct Fault {
    pub message: String,
}

fn complete_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .expect("the current directory")
            .join(path)
    }
}

fn read_line() -> Option<String> {
    let stdin = io::stdin();
    let mut line = String::new();
    let read = stdin
        .lock()
        .read_line(&mut line)
        .expect("reading a line");
    if read == 0 {
        return None;
    }
    Some(line.trim_end_matches(|c| c == '\n' || c == '\r').to_owned())
}

fn print_line(text: &str) {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{text}");
}

fn ensure_dir(path: &Path) {
    std::fs::create_dir_all(path).expect("creating a state directory");
}

fn ensure_parent(path: &Path) {
    if let Some(parent) = path.parent() {
        ensure_dir(parent);
    }
}

/// The directory the editor keeps its state in.
fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EDITOR_STATE_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/state/editor");
    }
    std::env::temp_dir().join("editor")
}

/// The journal that records the edits of one file.
fn journal_path_for(file: &Path) -> PathBuf {
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "session".to_owned());
    state_dir().join("journal").join(format!("{name}.journal"))
}

/// Runs the terminal editing loop.
fn live_session(file: &Path, journal: &Path) {
    let session = Session::new(file, journal);
    print_line(&format!("editing {}", file.display()));
    while let Some(line) = read_line() {
        if line.is_empty() {
            continue;
        }
        let (keep_going, text) = run_command(&session, &line);
        if !text.is_empty() {
            print_line(&text);
        }
        if !keep_going {
            break;
        }
    }
}

/// Starts a narrated run.
fn open_run(label: &str, text: &str) {
    print_line(&format!("{label}: {text}"));
}

/// The channel between a command and the live session.
struct LiveSession {
    requests: Mutex<Sender<Request>>,
    answers: Mutex<Receiver<String>>,
}

struct Request {
    verb: String,
    fields: Vec<(String, String)>,
}

fn live_session_channel() -> &'static LiveSession {
    static LIVE: OnceLock<LiveSession> = OnceLock::new();
    LIVE.get_or_init(|| {
        let (request_tx, request_rx) = mpsc::channel::<Request>();
        let (answer_tx, answer_rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            while let Ok(request) = request_rx.recv() {
                let answer = local_answer(&request.verb, &request.fields);
                if answer_tx.send(answer).is_err() {
                    break;
                }
            }
        });
        LiveSession {
            requests: Mutex::new(request_tx),
            answers: Mutex::new(answer_rx),
        }
    })
}

/// Asks the live session a question and waits for its answer.
fn live_request(verb: &str, fields: &[(&str, &str)]) -> Option<String> {
    let live = live_session_channel();
    let request = Request {
        verb: verb.to_owned(),
        fields: fields
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
    };
    live.requests.lock().ok()?.send(request).ok()?;
    live.answers.lock().ok()?.recv().ok()
}

/// Talks to the live session, timing the first call.
fn ask_hot(verb: &str, fields: &[(&str, &str)]) -> String {
    let started = Instant::now();
    let answer = live_request(verb, fields).unwrap_or_else(|| {
        let fields: Vec<(String, String)> = fields
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        local_answer(verb, &fields)
    });
    let elapsed = started.elapsed().as_millis() as u64;
    let mut first = hot_path_first_call()
        .lock()
        .expect("the hot path timer");
    if first.is_none() {
        *first = Some(elapsed);
    }
    answer
}

/// The answer the session gives when it is asked directly.
fn local_answer(verb: &str, fields: &[(String, String)]) -> String {
    match verb {
        "open" => {
            let file = field(fields, "file").unwrap_or("?");
            let journal = field(fields, "journal").unwrap_or("?");
            format!("opened {file} with journal {journal}")
        }
        other => {
            let mut answer = other.to_owned();
            for (name, value) in fields {
                answer.push(' ');
                answer.push_str(name);
                answer.push('=');
                answer.push_str(value);
            }
            answer
        }
    }
}

fn field<'a>(fields: &'a [(String, String)], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(key, _)| key.as_str() == name)
        .map(|(_, value)| value.as_str())
}

/// Formats a live session answer for the console.
fn answer_line(answer: &str) -> String {
    answer
        .trim_end_matches(|c| c == '\n' || c == '\r')
        .to_owned()
}

fn hot_path_first_call() -> &'static Mutex<Option<u64>> {
    static FIRST: OnceLock<Mutex<Option<u64>>> = OnceLock::new();
    FIRST.get_or_init(|| Mutex::new(None))
}

/// How long the hot path's first call took, once it has been made.
fn hot_path_start_ms() -> Option<u64> {
    *hot_path_first_call()
        .lock()
        .expect("the hot path timer")
}

/// Returns the page of a file, or the text of why it refused.
fn page_of(file: &Path, journal: &Path) -> Result<Page, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(parse_page(&text)),
        Err(error) => {
            if journal.is_file() {
                match std::fs::read_to_string(journal) {
                    Ok(text) => Ok(parse_page(&text)),
                    Err(journal_error) => Err(format!(
                        "{} could not be read: {journal_error}",
                        journal.display()
                    )),
                }
            } else {
                Err(format!("{} could not be read: {error}", file.display()))
            }
        }
    }
}

fn parse_page(text: &str) -> Page {
    let mut blocks = Vec::new();
    let mut faults = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            faults.push(Fault {
                message: format!("block {} is empty", index + 1),
            });
        } else {
            blocks.push(Block {
                text: line.to_owned(),
            });
        }
    }
    Page { blocks, faults }
}

fn session_page(session: &Session) -> Result<Page, String> {
    page_of(&session.file, &session.journal)
}

/// Runs one line typed in the editing loop; the flag says whether to keep
/// reading lines.
fn run_command(session: &Session, line: &str) -> (bool, String) {
    let mut words = line.split_whitespace();
    let Some(verb) = words.next() else {
        return (true, String::new());
    };
    let args: Vec<String> = words.map(str::to_owned).collect();
    match verb {
        "blocks" => (true, blocks_text(session)),
        "block" => (true, block_text(session)),
        "check" => (true, check_text(session)),
        "next-block" => (true, move_cursor(session, 1)),
        "prev-block" => (true, move_cursor(session, -1)),
        "block-end" => (true, block_end_text(session)),
        "quit" | "exit" => (false, String::new()),
        other if command_known(other) => {
            run_verb(other, &args);
            (true, String::new())
        }
        other => (true, format!("there is no command named {other}")),
    }
}

fn blocks_text(session: &Session) -> String {
    match session_page(session) {
        Ok(page) => page
            .blocks
            .iter()
            .enumerate()
            .map(|(index, block)| format!("{}: {}", index + 1, block.text))
            .collect::<Vec<String>>()
            .join("\n"),
        Err(refusal) => refusal,
    }
}

fn block_text(session: &Session) -> String {
    match session_page(session) {
        Ok(page) => match page.blocks.get(session.cursor()) {
            Some(block) => block.text.clone(),
            None => "there is no block here".to_owned(),
        },
        Err(refusal) => refusal,
    }
}

fn check_text(session: &Session) -> String {
    match session_page(session) {
        Ok(page) => {
            let mut text = format!("{} blocks, {} faults", page.blocks.len(), page.faults.len());
            for fault in &page.faults {
                text.push('\n');
                text.push_str(&fault.message);
            }
            text
        }
        Err(refusal) => refusal,
    }
}

fn move_cursor(session: &Session, delta: isize) -> String {
    match session_page(session) {
        Ok(page) => {
            let last = page.blocks.len().saturating_sub(1);
            let next = (session.cursor() as isize + delta).max(0) as usize;
            let next = next.min(last);
            session.cursor.set(next);
            match page.blocks.get(next) {
                Some(block) => format!("block {}: {}", next + 1, block.text),
                None => "there are no blocks".to_owned(),
            }
        }
        Err(refusal) => refusal,
    }
}

fn block_end_text(session: &Session) -> String {
    match session_page(session) {
        Ok(page) => match page.blocks.get(session.cursor()) {
            Some(block) => format!(
                "block {} ends at {}",
                session.cursor() + 1,
                block.text.len()
            ),
            None => "there is no block here".to_owned(),
        },
        Err(refusal) => refusal,
    }
}

// --- The subsystems -------------------------------------------------------

const KEYMAP: &[(&str, &str)] = &[
    ("C-x C-s", "save"),
    ("C-x C-c", "quit"),
    ("C-x b", "next block"),
    ("M-b", "previous block"),
    ("M-x", "run a command"),
    ("C-g", "cancel"),
];

fn module_path(name: &str) -> PathBuf {
    state_dir().join("modules").join(name)
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0)
}

fn read_lines(path: &Path) -> Vec<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => text.lines().map(str::to_owned).collect(),
        Err(_) => Vec::new(),
    }
}

fn write_lines(path: &Path, lines: &[String]) {
    ensure_parent(path);
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    std::fs::write(path, text).expect("writing a state file");
}

fn append_line(path: &Path, line: &str) {
    ensure_parent(path);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("opening a state file");
    writeln!(file, "{line}").expect("writing a state file");
}

fn latest_entry(dir: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names.pop()
}

fn routes_walk(args: &[String]) {
    let needle = args.join(" ");
    for (name, _) in COMMANDS {
        if needle.is_empty() || name.contains(needle.as_str()) {
            print_line(name);
        }
    }
}

fn task_verb(args: &[String]) {
    let path = module_path("tasks");
    match args.first().map(String::as_str) {
        Some("add") => {
            let text = args[1..].join(" ");
            if text.is_empty() {
                print_line("task: add needs something to do");
            } else {
                append_line(&path, &format!("[ ] {text}"));
                print_line(&format!("added: {text}"));
            }
        }
        Some("done") => complete_task(&path, &args[1..].join(" ")),
        Some("list") | None => print_tasks(&path),
        Some(other) => print_line(&format!("task: unknown subcommand {other}")),
    }
}

fn tasks_verb(_args: &[String]) {
    print_tasks(&module_path("tasks"));
}

fn print_tasks(path: &Path) {
    let lines = read_lines(path);
    if lines.is_empty() {
        print_line("there are no tasks");
        return;
    }
    for line in lines {
        print_line(&line);
    }
}

fn complete_task(path: &Path, needle: &str) {
    let mut lines = read_lines(path);
    let mut done = false;
    for line in &mut lines {
        if !done && line.starts_with("[ ]") && line.contains(needle) {
            *line = line.replacen("[ ]", "[x]", 1);
            done = true;
        }
    }
    if done {
        write_lines(path, &lines);
        print_line(&format!("done: {needle}"));
    } else {
        print_line(&format!("there is no open task matching {needle}"));
    }
}

fn keys_verb(args: &[String]) {
    let needle = args.join(" ");
    for (key, action) in KEYMAP {
        if needle.is_empty()
            || key.contains(needle.as_str())
            || action.contains(needle.as_str())
        {
            print_line(&format!("{key}\t{action}"));
        }
    }
}

fn git_verb(args: &[String]) {
    git(&[], args);
}

fn git_diff_verb(args: &[String]) {
    git(&["diff"], args);
}

fn git_history_verb(args: &[String]) {
    git(&["log", "--oneline"], args);
}

fn git(prefix: &[&str], args: &[String]) {
    let mut command = std::process::Command::new("git");
    command.args(prefix);
    command.args(args);
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => print_line(&format!("git exited with {status}")),
        Err(error) => print_line(&format!("git could not run: {error}")),
    }
}

fn bake_verb(args: &[String]) {
    let dir = module_path("bake");
    ensure_dir(&dir);
    let summary = format!("baked {} at {}", args.join(" "), now_ms());
    std::fs::write(dir.join("summary"), format!("{summary}\n"))
        .expect("writing the bake summary");
    print_line(&summary);
}

fn send_verb(args: &[String]) {
    let message = args.join(" ");
    if message.is_empty() {
        print_line("send: nothing to send");
        return;
    }
    let outbox = module_path("outbox");
    ensure_dir(&outbox);
    let path = outbox.join(format!("{}.txt", now_ms()));
    std::fs::write(&path, format!("{message}\n")).expect("writing the outbox message");
    print_line(&format!("queued {}", path.display()));
}

fn agent_verb(args: &[String]) {
    let marker = module_path("agent");
    match args.first().map(String::as_str) {
        Some("start") => {
            ensure_parent(&marker);
            std::fs::write(&marker, now_ms().to_string()).expect("starting the agent");
            print_line("the agent is running");
        }
        Some("end") => agent_end_verb(&args[1..]),
        Some("status") | None => {
            print_line(if marker.exists() {
                "the agent is running"
            } else {
                "the agent is idle"
            });
        }
        Some(other) => print_line(&format!("agent: unknown subcommand {other}")),
    }
}

fn agent_end_verb(_args: &[String]) {
    match std::fs::remove_file(module_path("agent")) {
        Ok(()) => print_line("the agent has ended"),
        Err(_) => print_line("the agent is not running"),
    }
}

fn audit_verb(_args: &[String]) {
    let lines = read_lines(&module_path("audit"));
    if lines.is_empty() {
        print_line("the audit log is empty");
        return;
    }
    for line in lines {
        print_line(&line);
    }
}

fn audit_accept_verb(args: &[String]) {
    let entry = args.join(" ");
    append_line(&module_path("audit"), &format!("accept {entry}"));
    print_line("accepted");
}

fn audit_undo_verb(_args: &[String]) {
    let path = module_path("audit");
    let mut lines = read_lines(&path);
    match lines.pop() {
        Some(line) => {
            write_lines(&path, &lines);
            print_line(&format!("undid: {line}"));
        }
        None => print_line("nothing to undo"),
    }
}

fn permit_verb(args: &[String]) {
    let path = module_path("permits");
    let action = args.first().map(String::as_str).unwrap_or("list");
    let what = args.get(1..).map(|rest| rest.join(" ")).unwrap_or_default();
    match action {
        "list" => {
            let lines = read_lines(&path);
            if lines.is_empty() {
                print_line("nothing is permitted");
            }
            for line in lines {
                print_line(&line);
            }
        }
        "allow" if !what.is_empty() => {
            append_line(&path, &what);
            print_line(&format!("permitted {what}"));
        }
        "deny" if !what.is_empty() => {
            let lines: Vec<String> = read_lines(&path)
                .into_iter()
                .filter(|line| line.as_str() != what.as_str())
                .collect();
            write_lines(&path, &lines);
            print_line(&format!("withdrew {what}"));
        }
        "allow" | "deny" => print_line(&format!("permit: {action} needs something")),
        other => print_line(&format!("permit: unknown subcommand {other}")),
    }
}

fn checkpoint_verb(args: &[String]) {
    let name = if args.is_empty() {
        now_ms().to_string()
    } else {
        args.join("-")
    };
    let dir = module_path("checkpoints").join(name.as_str());
    ensure_dir(&dir);
    for file in ["tasks", "audit", "permits"] {
        let source = module_path(file);
        if source.is_file() {
            std::fs::copy(&source, dir.join(file)).expect("saving a checkpoint file");
        }
    }
    print_line(&format!("checkpoint {name}"));
}

fn rollback_verb(args: &[String]) {
    let checkpoints = module_path("checkpoints");
    let name = match args.first() {
        Some(name) => Some(name.clone()),
        None => latest_entry(&checkpoints),
    };
    let Some(name) = name else {
        print_line("there is no checkpoint to roll back to");
        return;
    };
    let dir = checkpoints.join(name.as_str());
    if !dir.is_dir() {
        print_line(&format!("there is no checkpoint named {name}"));
        return;
    }
    for entry in std::fs::read_dir(&dir)
        .expect("reading a checkpoint")
        .filter_map(|entry| entry.ok())
    {
        let file = entry.file_name().to_string_lossy().into_owned();
        std::fs::copy(entry.path(), module_path(&file)).expect("restoring a checkpoint file");
    }
    print_line(&format!("rolled back to {name}"));
}

fn stop_verb(_args: &[String]) {
    let path = module_path("stop");
    ensure_parent(&path);
    std::fs::write(&path, now_ms().to_string()).expect("writing the stop switch");
    print_line("stopping");
}

fn plugins_dir() -> PathBuf {
    module_path("plugins")
}

fn installed_dir() -> PathBuf {
    plugins_dir().join("installed")
}

fn plugin_verb(_args: &[String]) {
    let mut names: Vec<String> = std::fs::read_dir(plugins_dir())
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| name != "installed")
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    if names.is_empty() {
        print_line("there are no plugins");
        return;
    }
    for name in names {
        print_line(&name);
    }
}

fn plugin_register_verb(args: &[String]) {
    let Some(name) = args.first() else {
        print_line("plugin-register needs a name");
        return;
    };
    let dir = plugins_dir();
    ensure_dir(&dir);
    let body = args[1..].join(" ");
    std::fs::write(dir.join(name.as_str()), format!("{body}\n"))
        .expect("registering a plugin");
    print_line(&format!("registered {name}"));
}

fn plugin_install_verb(args: &[String]) {
    let Some(name) = args.first() else {
        print_line("plugin-install needs a name");
        return;
    };
    let source = plugins_dir().join(name.as_str());
    if !source.is_file() {
        print_line(&format!("there is no plugin named {name}"));
        return;
    }
    let installed = installed_dir();
    ensure_dir(&installed);
    std::fs::copy(&source, installed.join(name.as_str())).expect("installing a plugin");
    print_line(&format!("installed {name}"));
}

fn plugin_call_verb(args: &[String]) {
    let Some(name) = args.first() else {
        print_line("plugin-call needs a name");
        return;
    };
    let mut path = installed_dir().join(name.as_str());
    if !path.is_file() {
        path = plugins_dir().join(name.as_str());
    }
    match std::fs::read_to_string(&path) {
        Ok(body) => {
            let body = body.trim();
            if body.is_empty() {
                print_line(&format!("{name} does nothing"));
            } else {
                print_line(&format!("{name}: {body}"));
            }
        }
        Err(_) => print_line(&format!("there is no plugin named {name}")),
    }
}

/// `ai`: asks the live session's AI box, which owns the conversation and the
/// diff approval. The box itself is the runtd entry's ai command.
fn ai_verb(args: &[String]) {
    let prompt = args.join(" ");
    match live_request("ai", &[("prompt", prompt.as_str())]) {
        Some(answer) => print_line(&answer),
        None => print_line("ai: the AI box is not open"),
    }
}
