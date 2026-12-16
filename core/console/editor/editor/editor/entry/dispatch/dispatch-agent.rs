//! Dispatch of the agent verbs, translated from `dispatch-agent.rkt`.
//!
//! Helpers that live in other modules of the editor are declared at the
//! bottom as stubs: their bodies are not part of this file.

use std::collections::HashMap;
use std::env;
use std::io::{BufRead, BufReader, Write};
use std::ops::Deref;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

// The modules that keep the audit, checkpoint and journal helpers this file
// calls.
#[allow(dead_code)]
#[path = "../../audit/accept.rs"]
mod accept_module;
#[allow(dead_code)]
#[path = "../../audit/audit.rs"]
mod audit_module;
#[allow(dead_code)]
#[path = "../../checkpoint/checkpoint.rs"]
mod checkpoint_module;

/// A mark of the audit: a hash keyed by field.
type Mark = HashMap<String, String>;

/// The id of an open session.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SessionHandle(String);

impl Deref for SessionHandle {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

/// An open session handle, or nothing when no session is open.
type Handle = Option<SessionHandle>;

/// The registry of open sessions, shared by the threads that open and read it.
fn session_registry() -> &'static Mutex<Vec<SessionHandle>> {
    static REGISTRY: OnceLock<Mutex<Vec<SessionHandle>>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Vec::new()))
}

/// The connection to the agent: the process and the pipes around it.
struct Connection {
    /// The agent process.
    agent: Child,
    /// The pipe that writes to the agent.
    to_agent: ChildStdin,
    /// The pipe that reads the agent's answers.
    from_agent: BufReader<ChildStdout>,
}

impl Connection {
    /// Start the agent for `path`, journaled in `journal`.
    fn start(client: &Client, path: &Path, journal: &Path) -> Connection {
        let mut agent = Command::new(&client.adapter)
            .arg(path)
            .envs(&client.environment)
            .env("OPENCODE_JOURNAL", journal)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the agent adapter starts");
        let to_agent = agent.stdin.take().expect("the agent has an input port");
        let from_agent = BufReader::new(agent.stdout.take().expect("the agent has an output port"));
        Connection {
            agent,
            to_agent,
            from_agent,
        }
    }

    /// Send one command to the agent and read its answer: the head is the
    /// status, the tail the text.
    fn command(&mut self, command: &[String]) -> (String, String) {
        writeln!(self.to_agent, "{}", command.join(" ")).expect("the agent reads its commands");
        self.to_agent
            .flush()
            .expect("the command reaches the agent");
        let mut answer = String::new();
        self.from_agent
            .read_line(&mut answer)
            .expect("the agent answers");
        let answer = answer.trim_end();
        match answer.split_once(' ') {
            Some((head, tail)) => (head.to_string(), tail.to_string()),
            None => (answer.to_string(), String::new()),
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.agent.kill();
        let _ = self.agent.wait();
    }
}

/// The client that talks to the agent.
#[derive(Clone)]
struct Client {
    /// The adapter that speaks to the agent.
    adapter: String,
    /// The environment the client was read from.
    environment: HashMap<String, String>,
    /// The connection to the agent, shared by the threads that use the client.
    connection: Arc<Mutex<Option<Connection>>>,
}

impl Client {
    /// The client the environment describes.
    fn from_environment() -> Client {
        let environment: HashMap<String, String> = env::vars().collect();
        let adapter = environment
            .get("OPENCODE_ADAPTER")
            .cloned()
            .unwrap_or_else(|| "opencode".to_string());
        Client {
            adapter,
            environment,
            connection: Arc::new(Mutex::new(None)),
        }
    }
}

/// A session of the editor.
struct Session {
    /// The handle of the session in the editor's registry.
    handle: SessionHandle,
    /// The client that talks to the agent.
    client: Client,
}

impl Drop for Session {
    fn drop(&mut self) {
        let mut registry = session_registry()
            .lock()
            .expect("the session registry is not poisoned");
        if let Some(index) = registry.iter().position(|handle| handle == &self.handle) {
            registry.remove(index);
        }
    }
}

/// The console the verbs print to.
fn print_line(text: &str) {
    println!("{text}");
}

/// `hash-ref` with a default, as used for the marks.
fn hash_ref<'a>(map: &'a Mark, key: &str, default: &'a str) -> &'a str {
    map.get(key).map(String::as_str).unwrap_or(default)
}

pub fn send_verb(args: &[String]) {
    let file = args.first().map(String::as_str).unwrap_or("");
    let rest: &[String] = if args.is_empty() { &[] } else { &args[1..] };
    let target = rest.first().map(String::as_str).unwrap_or("opencode");
    let why = rest.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
    let path = complete_path(if file.is_empty() { "untitled" } else { file });
    let session = make_session(&path, &journal_path_for(&path));

    let mut command = vec![target.to_string()];
    if !why.is_empty() {
        command.push(why);
    }
    let answer = send_command(&session, &command);
    print_line(&answer.1);

    let client = client_from_environment();
    let handle = read_handle();
    let marks = observe_changes(
        &tree_root(&path),
        &last_checkpoint(),
        &client,
        handle.as_deref(),
    );
    if !marks.is_empty() {
        print_line("the audit:");
        for mark in &marks {
            print_line(&mark_line(mark));
        }
    }
}

fn mark_line(mark: &Mark) -> String {
    format!(
        "{}  who: {}  at: {}  checkpoint: {}",
        hash_ref(mark, "path", "?"),
        hash_ref(mark, "who", "?"),
        hash_ref(mark, "utc", "-"),
        hash_ref(mark, "checkpoint", "-"),
    )
}

fn last_checkpoint() -> String {
    let all = checkpoints();
    all.last().cloned().unwrap_or_default()
}

pub fn audit_verb(args: &[String]) {
    let path = match args.first() {
        Some(arg) => PathBuf::from(arg),
        None => current_directory(),
    };
    let root = tree_root(&path);
    let handle = read_handle();
    observe_changes(
        &root,
        &last_checkpoint(),
        &client_from_environment(),
        handle.as_deref(),
    );

    let marks = audit_marks();
    if marks.is_empty() {
        print_line("the audit holds no mark: nothing changed that was seen");
    } else {
        for mark in &marks {
            print_line(&mark_line(mark));
        }
    }
}

pub fn audit_accept_verb(args: &[String]) {
    let path = args.first().map(String::as_str).unwrap_or("");
    match mark_of(path) {
        None => print_line(&format!("the audit holds no mark for {path}")),
        Some(mark) => {
            accept_mark(&mark);
            print_line(&format!("the change is accepted: {path}"));
        }
    }
}

pub fn audit_undo_verb(args: &[String]) {
    let path = args.first().map(String::as_str).unwrap_or("");
    match mark_of(path) {
        None => print_line(&format!("the audit holds no mark for {path}")),
        Some(mark) => {
            let answer = undo_mark(&tree_root(&complete_path(path)), &mark);
            let text = match answer.0 {
                Some(text) => text,
                None => answer.1,
            };
            print_line(&text);
        }
    }
}

fn mark_of(path: &str) -> Option<Mark> {
    let wanted = simplify_path(&complete_path(path))
        .to_string_lossy()
        .into_owned();
    let mut found: Vec<Mark> = audit_marks()
        .into_iter()
        .filter(|mark| hash_ref(mark, "path", "") == wanted)
        .collect();
    found.pop()
}

pub fn agent_verb(_args: &[String]) {
    let client = client_from_environment();
    let handle = read_handle();
    let the_pins = pins(&client);

    print_line(&format!(
        "agent: opencode  session: {}",
        handle.as_deref().unwrap_or("none is open")
    ));
    print_line(&format!(
        "pins: boundary {}  agent {}",
        the_pins.get("boundary").expect("the pins hold a boundary"),
        the_pins.get("agent").expect("the pins hold an agent"),
    ));

    if let Some(handle) = &handle {
        for ask in client_permissions(&client, handle) {
            print_line(&format!(
                "ask: {}  action: {}  files: {}",
                hash_ref(&ask, "id", "unknown"),
                hash_ref(&ask, "action", "unknown"),
                ask_files(&ask).join(" ")
            ));
        }
    }
}

pub fn permit_verb(args: &[String]) {
    let decision = args.first().map(String::as_str).unwrap_or("reject");
    let request_id = args.get(1).map(String::as_str).unwrap_or("");

    if !["once", "always", "reject"].contains(&decision) {
        print_line("the answer must be one of: once, always, reject");
    } else if request_id.is_empty() {
        print_line("the answer needs the id of the ask: permit once ID");
    } else {
        let client = client_from_environment();
        match read_handle() {
            None => print_line("there is no session open: attach an agent first"),
            Some(handle) => {
                let (ok, refusal) = answer_permission(&client, &handle, request_id, decision);
                if ok {
                    print_line(&format!(
                        "the permission ask {request_id} is answered: {decision}"
                    ));
                } else {
                    print_line(&format!(
                        "the answer was refused: {}",
                        hash_ref(&refusal, "what", "the agent refused the answer")
                    ));
                }
            }
        }
    }
}

pub fn agent_end_verb(_args: &[String]) {
    let client = client_from_environment();
    match read_handle() {
        None => print_line("there is no session open: attach an agent first"),
        Some(handle) => {
            let (ok, refusal) = end_session(&client, &handle);
            if ok {
                print_line("the session is ended");
            } else {
                print_line(&format!(
                    "the end was refused: {}",
                    hash_ref(&refusal, "what", "the session could not be ended")
                ));
            }
        }
    }
}

/// The complete path of `path`, taken from the current directory when it is
/// relative.
fn complete_path(path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        current_directory().join(path)
    }
}

/// The path with its `.` and `..` components resolved as far as the path
/// itself allows.
fn simplify_path(path: &Path) -> PathBuf {
    let mut simple = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match simple.components().next_back() {
                Some(Component::Normal(_)) => {
                    simple.pop();
                }
                Some(Component::RootDir) | Some(Component::Prefix(_)) => {}
                _ => simple.push(component),
            },
            other => simple.push(other),
        }
    }
    simple
}

fn current_directory() -> PathBuf {
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// The handle of the open session, if one is open.
fn read_handle() -> Handle {
    session_registry()
        .lock()
        .expect("the session registry is not poisoned")
        .last()
        .cloned()
}

/// Open a session for `path`, journaled in `journal`, and register it.
fn make_session(path: &Path, journal: &Path) -> Session {
    let client = client_from_environment();
    let connection = Connection::start(&client, path, journal);
    *client
        .connection
        .lock()
        .expect("the agent connection is not poisoned") = Some(connection);
    let handle = SessionHandle(path.to_string_lossy().into_owned());
    session_registry()
        .lock()
        .expect("the session registry is not poisoned")
        .push(handle.clone());
    Session { handle, client }
}

fn send_command(session: &Session, command: &[String]) -> (String, String) {
    let mut connection = session
        .client
        .connection
        .lock()
        .expect("the agent connection is not poisoned");
    connection
        .as_mut()
        .expect("the session has an agent connection")
        .command(command)
}

fn client_from_environment() -> Client {
    Client::from_environment()
}

// ---------------------------------------------------------------------------
// Helpers from the other modules of the editor: they are declared here with
// the signatures this file uses, and their bodies live in those modules.

fn journal_path_for(path: &Path) -> PathBuf {
    // machine/directories-shared.rs: the state directory's journal folder,
    // one file per path.
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("#f"));
    state_dir()
        .join("journal")
        .join(format!("{}-{}.journal", name, path_key(path)))
}

fn state_dir() -> PathBuf {
    let base = match env::var_os("XDG_STATE_HOME").filter(|value| !value.is_empty()) {
        Some(value) => PathBuf::from(value),
        None => match env::var_os("HOME").filter(|value| !value.is_empty()) {
            Some(home) => PathBuf::from(home).join(".local").join("share"),
            None => PathBuf::from("."),
        },
    };
    base.join("editor")
}

fn path_key(path: &Path) -> String {
    let sum: u64 = path
        .to_string_lossy()
        .chars()
        .map(|character| character as u64)
        .sum();
    format!("{}", sum % 100_000)
}

/// The audit's mark as this file's open map.
fn mark_map(mark: audit_module::Mark) -> Mark {
    let mut map = Mark::new();
    map.insert("path".to_string(), mark.path);
    map.insert("who".to_string(), mark.who);
    if let Some(session) = mark.session {
        map.insert("session".to_string(), session);
    }
    map.insert("checkpoint".to_string(), mark.checkpoint);
    map.insert("utc".to_string(), mark.utc);
    map.insert("hash-before".to_string(), mark.hash_before);
    map.insert("hash-after".to_string(), mark.hash_after);
    map
}

impl audit_module::Client for Client {
    fn permissions(&self, session_id: &str) -> Vec<audit_module::Ask> {
        client_permissions(self, session_id)
            .iter()
            .map(|ask| audit_module::Ask::new(ask_files(ask).into_iter().map(PathBuf::from)))
            .collect()
    }
}

fn observe_changes(
    root: &Path,
    checkpoint: &str,
    client: &Client,
    handle: Option<&str>,
) -> Vec<Mark> {
    match audit_module::observe_changes(root, checkpoint, client, handle) {
        Ok(marks) => marks.into_iter().map(mark_map).collect(),
        Err(_) => Vec::new(),
    }
}

fn tree_root(path: &Path) -> PathBuf {
    checkpoint_module::tree_root(path)
}

fn checkpoints() -> Vec<String> {
    checkpoint_module::checkpoints()
}

fn audit_marks() -> Vec<Mark> {
    audit_module::audit_marks()
        .unwrap_or_default()
        .into_iter()
        .map(mark_map)
        .collect()
}

fn accept_mark(mark: &Mark) {
    let _ = accept_module::accept_mark(mark);
}

/// The pair `undo-mark` answers: an optional text and a fallback text.
fn undo_mark(root: &Path, mark: &Mark) -> (Option<String>, String) {
    match accept_module::undo_mark(root, mark) {
        Ok(text) => (Some(text.clone()), text),
        Err(reason) => (None, reason),
    }
}

/// Sends one verb to the adapter over the session's line protocol and returns
/// its answer: the status word and the text after it.
///
/// The adapter is the program the session started; a verb is one line, and an
/// answer is one line. `None` means no adapter is connected.
fn ask_agent(client: &Client, words: &[&str]) -> Option<(String, String)> {
    let mut connection = client.connection.lock().ok()?;
    let connection = connection.as_mut()?;
    let command: Vec<String> = words.iter().map(|word| word.to_string()).collect();
    Some(connection.command(&command))
}

fn pins(client: &Client) -> Mark {
    let mut pins = Mark::new();
    let boundary = env::var("OPENCODE_BOUNDARY_VERSION").unwrap_or_else(|_| "unknown".to_string());
    let agent = env::var("OPENCODE_AGENT_VERSION").unwrap_or_else(|_| {
        // The adapter names its own version when asked; without an answer the
        // pins say it is unknown.
        "unknown".to_string()
    });
    pins.insert("boundary".to_string(), boundary);
    pins.insert("agent".to_string(), agent);
    let _ = client;
    pins
}

fn client_permissions(client: &Client, handle: &str) -> Vec<Mark> {
    let Some((status, text)) = ask_agent(client, &["permissions", handle]) else {
        return Vec::new();
    };
    if status != "ok" {
        return Vec::new();
    }
    text.split(';')
        .filter(|record| !record.is_empty())
        .map(|record| {
            let mut fields = record.split('|');
            let mut ask = Mark::new();
            ask.insert("id".to_string(), fields.next().unwrap_or("").to_string());
            ask.insert(
                "action".to_string(),
                fields.next().unwrap_or("").to_string(),
            );
            ask.insert(
                "files".to_string(),
                fields.next().unwrap_or("").replace(',', " "),
            );
            ask
        })
        .collect()
}

fn ask_files(ask: &Mark) -> Vec<String> {
    hash_ref(ask, "files", "")
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// The pair `answer-permission` answers: whether it was accepted, and the refusal.
fn answer_permission(
    client: &Client,
    handle: &str,
    request_id: &str,
    decision: &str,
) -> (bool, Mark) {
    let mut refusal = Mark::new();
    match ask_agent(client, &["permit", handle, request_id, decision]) {
        Some((status, text)) if status == "ok" => (true, Mark::new()),
        Some((status, text)) => {
            let what = if text.is_empty() { status } else { text };
            refusal.insert("what".to_string(), what);
            (false, refusal)
        }
        None => {
            refusal.insert("what".to_string(), "the agent is not connected".to_string());
            (false, refusal)
        }
    }
}

/// The pair `end-session` answers: whether it ended, and the refusal.
fn end_session(client: &Client, handle: &str) -> (bool, Mark) {
    let mut refusal = Mark::new();
    match ask_agent(client, &["end", handle]) {
        Some((status, text)) if status == "ok" => (true, Mark::new()),
        Some((status, text)) => {
            let what = if text.is_empty() { status } else { text };
            refusal.insert("what".to_string(), what);
            (false, refusal)
        }
        None => {
            refusal.insert("what".to_string(), "the agent is not connected".to_string());
            (false, refusal)
        }
    }
}
