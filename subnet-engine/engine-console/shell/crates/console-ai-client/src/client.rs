//! The ACP client: spawn an agent process, speak JSON-RPC to it over stdio,
//! and hand its stream to the caller as typed [`Event`]s.
//!
//! # Threads and blocking
//!
//! Everything here is blocking, built on the standard library only:
//!
//! - [`AcpClient::spawn`] starts the agent process and two reader threads.
//! - One thread reads the agent's stdout, answers the agent's own requests
//!   (file reads and writes, terminal calls, permission asks), and sends one
//!   [`Event`] per message into the channel.
//! - One thread copies the agent's stderr into [`Event::Stderr`] lines.
//! - [`AcpClient::next_event`] blocks until the next event;
//!   [`AcpClient::try_next_event`] does not.
//! - [`AcpHandle`]'s methods only write one request and return its id; they
//!   never wait for the answer, which arrives as an event.
//!
//! A UI runs the client on its own thread (or polls `try_next_event` from its
//! loop) and never blocks the agent: a permission request carries a
//! [`PermissionResponder`] the UI answers when the user chooses.
//!
//! # What the agent may ask for
//!
//! The client advertises file reading and, if the policy allows it, file
//! writing; it never advertises a terminal. A request is always answered:
//! allowed by policy and inside the session root, it is done; otherwise it is
//! refused with a JSON-RPC error. A terminal call is always refused
//! explicitly. Nothing is left hanging.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use serde_json::{Value, json};

use crate::acp::{
    self, ConfigOption, FsRequest, InitializeResult, PermissionRequest, PromptResult,
    SessionNewResult, SessionUpdate,
};
use crate::rpc::{self, Inbound, RequestId, RpcError};

/// The program to run as the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCommand {
    /// The executable.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
}

impl AgentCommand {
    /// A command from a program and its arguments.
    pub fn new<S: Into<String>>(
        program: impl Into<String>,
        args: impl IntoIterator<Item = S>,
    ) -> Self {
        Self {
            program: program.into(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }

    /// `opencode acp`, the reference ACP agent.
    pub fn opencode() -> Self {
        Self::new("opencode", ["acp"])
    }
}

/// Whether the client does one kind of file request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsPolicy {
    /// Do it, when the path is inside the session root.
    Allow,
    /// Refuse it, saying so.
    Deny,
}

/// What the client is willing to do for the agent, and where.
#[derive(Debug, Clone)]
pub struct ClientOptions {
    /// The folder the session runs in. File requests outside it are refused.
    pub root: PathBuf,
    /// Whether to read files for the agent.
    pub fs_read: FsPolicy,
    /// Whether to write files for the agent.
    pub fs_write: FsPolicy,
}

impl ClientOptions {
    /// The defaults: the given root, reading allowed, writing refused.
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
            fs_read: FsPolicy::Allow,
            fs_write: FsPolicy::Deny,
        }
    }

    /// Also write files, still only inside the root.
    pub fn allow_writes(mut self) -> Self {
        self.fs_write = FsPolicy::Allow;
        self
    }
}

/// Which file request the agent made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsRequestKind {
    /// `fs/read_text_file`.
    Read,
    /// `fs/write_text_file`.
    Write,
}

/// One file request, and what the client did with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FsRequestEvent {
    /// Read or write.
    pub kind: FsRequestKind,
    /// What the agent asked for.
    pub request: FsRequest,
    /// Whether the client did it. A refused request got an error answer.
    pub allowed: bool,
}

/// One thing that came out of the agent, in order.
pub enum Event {
    /// The agent answered `initialize`.
    Initialized(InitializeResult),
    /// The agent made a session.
    SessionCreated(SessionNewResult),
    /// The agent attached an existing session and replayed its history as
    /// [`Event::Update`]s. The id is the one the caller asked to load.
    SessionLoaded {
        /// The settings the agent reports for the loaded session.
        config_options: Vec<ConfigOption>,
    },
    /// One piece of the running turn.
    Update {
        /// The session it belongs to.
        session_id: String,
        /// The piece itself.
        update: SessionUpdate,
    },
    /// The agent wants the user's approval; answer through the responder.
    PermissionRequest {
        /// What is asked.
        request: PermissionRequest,
        /// How to answer it. Dropping it unanswered cancels the request.
        responder: PermissionResponder,
    },
    /// The agent asked for a file; it was done or refused.
    FsRequest(FsRequestEvent),
    /// The agent called a terminal method; it was refused.
    TerminalRequest {
        /// The method, such as `terminal/create`.
        method: String,
        /// Its params, kept whole.
        params: Value,
    },
    /// The turn ended.
    PromptFinished(PromptResult),
    /// A request failed instead of answering.
    RequestFailed {
        /// The request's id.
        id: RequestId,
        /// The error the agent sent.
        error: RpcError,
    },
    /// The answer to a request this client has no typed event for.
    RequestAnswered {
        /// The request's id.
        id: RequestId,
        /// The answer, or the error.
        result: Result<Value, RpcError>,
    },
    /// A notification this client has no typed event for.
    Notification {
        /// The method.
        method: String,
        /// Its params.
        params: Value,
    },
    /// One line the agent wrote to stderr.
    Stderr(String),
    /// The agent's output ended: it exited or closed its side.
    AgentExited,
}

/// The answer a permission request waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    /// The user picked one option.
    Selected(String),
    /// There is no decision: the request is cancelled.
    Cancelled,
}

/// Answers one permission request.
///
/// It writes the answer straight to the agent, so no thread has to wait.
/// Dropping it without an answer cancels the request, so an agent is never
/// left hanging.
pub struct PermissionResponder {
    request_id: RequestId,
    stdin: Arc<Mutex<ChildStdin>>,
    decision: Option<PermissionDecision>,
}

impl PermissionResponder {
    fn new(request_id: RequestId, stdin: Arc<Mutex<ChildStdin>>) -> Self {
        Self {
            request_id,
            stdin,
            decision: None,
        }
    }

    /// Pick an option by its id.
    pub fn select(&mut self, option_id: impl Into<String>) -> std::io::Result<()> {
        self.answer(PermissionDecision::Selected(option_id.into()))
    }

    /// The decision already given, if any.
    pub fn decision(&self) -> Option<&PermissionDecision> {
        self.decision.as_ref()
    }

    /// Allow once (or always, if once is not offered). Returns whether an
    /// allowing option existed.
    pub fn allow(&mut self, request: &PermissionRequest) -> std::io::Result<bool> {
        match request
            .option_of_kind("allow_once")
            .or_else(|| request.option_of_kind("allow_always"))
        {
            Some(option) => {
                let id = option.option_id.clone();
                self.select(id)?;
                Ok(true)
            }
            None => {
                self.cancel()?;
                Ok(false)
            }
        }
    }

    /// Reject once (or always, if once is not offered).
    pub fn reject(&mut self, request: &PermissionRequest) -> std::io::Result<bool> {
        match request
            .option_of_kind("reject_once")
            .or_else(|| request.option_of_kind("reject_always"))
        {
            Some(option) => {
                let id = option.option_id.clone();
                self.select(id)?;
                Ok(true)
            }
            None => {
                self.cancel()?;
                Ok(false)
            }
        }
    }

    /// Cancel the request: the agent gets the cancelled outcome.
    pub fn cancel(&mut self) -> std::io::Result<()> {
        self.answer(PermissionDecision::Cancelled)
    }

    fn answer(&mut self, decision: PermissionDecision) -> std::io::Result<()> {
        if self.decision.is_some() {
            return Ok(());
        }
        let result = permission_result(match &decision {
            PermissionDecision::Selected(option) => Some(option.as_str()),
            PermissionDecision::Cancelled => None,
        });
        let answer = rpc::response_ok(self.request_id, result);
        write_value(&self.stdin, &answer)?;
        self.decision = Some(decision);
        Ok(())
    }
}

impl Drop for PermissionResponder {
    fn drop(&mut self) {
        if self.decision.is_none() {
            let _ = self.cancel();
        }
    }
}

/// The result of a permission request: the chosen option, or cancelled.
pub fn permission_result(option_id: Option<&str>) -> Value {
    match option_id {
        Some(option_id) => json!({
            "outcome": { "outcome": "selected", "optionId": option_id }
        }),
        None => json!({ "outcome": { "outcome": "cancelled" } }),
    }
}

/// Sends requests to the agent. Cheap to clone; every clone writes to the
/// same process.
#[derive(Clone)]
pub struct AcpHandle {
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Arc<Mutex<HashMap<RequestId, Pending>>>,
    next_id: Arc<AtomicU64>,
    read_files: bool,
    write_files: bool,
}

impl AcpHandle {
    /// Ask the agent to start the protocol.
    pub fn initialize(&self) -> std::io::Result<RequestId> {
        self.send(
            acp::method::INITIALIZE,
            acp::initialize_params(self.read_files, self.write_files),
            Pending::Initialize,
        )
    }

    /// Open a conversation in `cwd`, with the given MCP servers (raw JSON:
    /// stdio, http or sse, as ACP defines them).
    pub fn new_session(
        &self,
        cwd: impl AsRef<Path>,
        mcp_servers: Vec<Value>,
    ) -> std::io::Result<RequestId> {
        let cwd = cwd.as_ref();
        self.send(
            acp::method::SESSION_NEW,
            json!({
                "cwd": path_text(cwd),
                "mcpServers": mcp_servers,
            }),
            Pending::SessionNew,
        )
    }

    /// Continue an existing conversation: the agent attaches to `session_id`
    /// and replays its history as [`Event::Update`]s, then answers
    /// [`Event::SessionLoaded`].
    pub fn load_session(
        &self,
        session_id: &str,
        cwd: impl AsRef<Path>,
        mcp_servers: Vec<Value>,
    ) -> std::io::Result<RequestId> {
        let cwd = cwd.as_ref();
        self.send(
            acp::method::SESSION_LOAD,
            json!({
                "sessionId": session_id,
                "cwd": path_text(cwd),
                "mcpServers": mcp_servers,
            }),
            Pending::SessionLoad,
        )
    }

    /// Send one text prompt. The turn streams as [`Event::Update`]s and ends
    /// with [`Event::PromptFinished`].
    pub fn prompt(&self, session_id: &str, text: &str) -> std::io::Result<RequestId> {
        self.prompt_content(session_id, vec![json!({ "type": "text", "text": text })])
    }

    /// Send a prompt made of ACP content blocks.
    pub fn prompt_content(
        &self,
        session_id: &str,
        prompt: Vec<Value>,
    ) -> std::io::Result<RequestId> {
        self.send(
            acp::method::SESSION_PROMPT,
            json!({ "sessionId": session_id, "prompt": prompt }),
            Pending::Prompt,
        )
    }

    /// Stop the running turn.
    pub fn cancel(&self, session_id: &str) -> std::io::Result<()> {
        write_value(
            &self.stdin,
            &rpc::notification(
                acp::method::SESSION_CANCEL,
                json!({ "sessionId": session_id }),
            ),
        )
    }

    /// Switch the session mode, such as `build` or `plan`.
    pub fn set_mode(&self, session_id: &str, mode_id: &str) -> std::io::Result<RequestId> {
        self.send(
            acp::method::SESSION_SET_MODE,
            json!({ "sessionId": session_id, "modeId": mode_id }),
            Pending::Other,
        )
    }

    /// Send any request the typed methods do not cover.
    pub fn raw_request(&self, method: &str, params: Value) -> std::io::Result<RequestId> {
        self.send(method, params, Pending::Other)
    }

    fn send(&self, method: &str, params: Value, kind: Pending) -> std::io::Result<RequestId> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(id, kind);
        }
        write_value(&self.stdin, &rpc::request(id, method, params))?;
        Ok(id)
    }
}

/// What a request this client sent expects as its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Initialize,
    SessionNew,
    SessionLoad,
    Prompt,
    Other,
}

/// A running agent process and its event stream.
pub struct AcpClient {
    child: Child,
    handle: AcpHandle,
    events: Receiver<Event>,
    reader: Option<JoinHandle<()>>,
    stderr: Option<JoinHandle<()>>,
}

impl AcpClient {
    /// Spawn the agent and start reading it.
    pub fn spawn(command: AgentCommand, options: ClientOptions) -> std::io::Result<Self> {
        let mut child = Command::new(&command.program)
            .args(&command.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let stdin = child
            .stdin
            .take()
            .map(|stdin| Arc::new(Mutex::new(stdin)))
            .ok_or_else(|| std::io::Error::other("the agent has no stdin"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("the agent has no stdout"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| std::io::Error::other("the agent has no stderr"))?;

        let (sender, events) = mpsc::channel();
        let pending = Arc::new(Mutex::new(HashMap::new()));
        let next_id = Arc::new(AtomicU64::new(0));
        let read_files = options.fs_read == FsPolicy::Allow;
        let write_files = options.fs_write == FsPolicy::Allow;
        let shared = Shared {
            stdin: Arc::clone(&stdin),
            pending: Arc::clone(&pending),
            options: Arc::new(options),
        };

        let reader_sender = sender.clone();
        let reader = thread::spawn(move || read_stdout(stdout, reader_sender, shared));
        let stderr_reader = thread::spawn(move || read_stderr(stderr, sender));

        Ok(Self {
            child,
            handle: AcpHandle {
                stdin,
                pending,
                next_id,
                read_files,
                write_files,
            },
            events,
            reader: Some(reader),
            stderr: Some(stderr_reader),
        })
    }

    /// A handle for sending requests.
    pub fn handle(&self) -> AcpHandle {
        self.handle.clone()
    }

    /// The next event, blocking until there is one. `None` when the stream is
    /// over.
    pub fn next_event(&self) -> Option<Event> {
        self.events.recv().ok()
    }

    /// The next event, if one is ready.
    pub fn try_next_event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }

    /// Wait for the agent to exit and reap it.
    pub fn wait(&mut self) -> std::io::Result<ExitStatus> {
        let status = match self.child.try_wait()? {
            Some(status) => status,
            None => self.child.wait()?,
        };
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if let Some(stderr) = self.stderr.take() {
            let _ = stderr.join();
        }
        Ok(status)
    }

    /// Kill the agent, reap it and join the reader threads.
    pub fn shutdown(&mut self) -> std::io::Result<ExitStatus> {
        if self.child.try_wait()?.is_none() {
            self.child.kill()?;
        }
        self.wait()
    }
}

impl Drop for AcpClient {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// The state the reader thread shares with the handles.
struct Shared {
    stdin: Arc<Mutex<ChildStdin>>,
    pending: Arc<Mutex<HashMap<RequestId, Pending>>>,
    options: Arc<ClientOptions>,
}

fn read_stdout(stdout: ChildStdout, sender: Sender<Event>, shared: Shared) {
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        let Some(message) = rpc::parse_line(&line) else {
            continue;
        };
        let event = match message {
            Inbound::Response { id, result } => {
                let kind = shared
                    .pending
                    .lock()
                    .ok()
                    .and_then(|mut pending| pending.remove(&id));
                match (kind, result) {
                    (Some(Pending::Initialize), Ok(value)) => {
                        Event::Initialized(InitializeResult::from_json(&value))
                    }
                    (Some(Pending::Initialize), Err(error)) => Event::RequestFailed { id, error },
                    (Some(Pending::SessionNew), Ok(value)) => {
                        Event::SessionCreated(SessionNewResult::from_json(&value))
                    }
                    (Some(Pending::SessionNew), Err(error)) => Event::RequestFailed { id, error },
                    (Some(Pending::SessionLoad), Ok(value)) => Event::SessionLoaded {
                        config_options: ConfigOption::list_from_json(value.get("configOptions")),
                    },
                    (Some(Pending::SessionLoad), Err(error)) => Event::RequestFailed { id, error },
                    (Some(Pending::Prompt), Ok(value)) => {
                        Event::PromptFinished(PromptResult::from_json(&value))
                    }
                    (Some(Pending::Prompt), Err(error)) => Event::RequestFailed { id, error },
                    (_, result) => Event::RequestAnswered { id, result },
                }
            }
            Inbound::Request {
                id,
                method,
                params,
            } => {
                answer_request(id, &method, &params, &sender, &shared);
                continue;
            }
            Inbound::Notification { method, params } => {
                if method == acp::method::SESSION_UPDATE {
                    Event::Update {
                        session_id: text_field(&params, "sessionId"),
                        update: params
                            .get("update")
                            .map(SessionUpdate::from_json)
                            .unwrap_or_else(|| SessionUpdate::Unknown {
                                kind: "missing".to_string(),
                                raw: params.clone(),
                            }),
                    }
                } else {
                    Event::Notification { method, params }
                }
            }
        };
        if sender.send(event).is_err() {
            break;
        }
    }
    let _ = sender.send(Event::AgentExited);
}

fn read_stderr(stderr: std::process::ChildStderr, sender: Sender<Event>) {
    for line in BufReader::new(stderr).lines() {
        let Ok(line) = line else {
            break;
        };
        if sender.send(Event::Stderr(line)).is_err() {
            break;
        }
    }
}

/// Answer one request from the agent. Every arm answers: nothing hangs.
fn answer_request(
    id: RequestId,
    method: &str,
    params: &Value,
    sender: &Sender<Event>,
    shared: &Shared,
) {
    let reply = match method {
        acp::method::SESSION_REQUEST_PERMISSION => {
            let request = PermissionRequest::from_json(params);
            let responder = PermissionResponder::new(id, Arc::clone(&shared.stdin));
            let _ = sender.send(Event::PermissionRequest { request, responder });
            return;
        }
        acp::method::FS_READ_TEXT_FILE => {
            let request = FsRequest::from_json(params);
            let path = within_root(&shared.options.root, &request.path);
            let allowed = shared.options.fs_read == FsPolicy::Allow && path.is_some();
            let _ = sender.send(Event::FsRequest(FsRequestEvent {
                kind: FsRequestKind::Read,
                request: request.clone(),
                allowed,
            }));
            match (allowed, path) {
                (true, Some(path)) => match read_text(&path, request.line, request.limit) {
                    Ok(text) => rpc::response_ok(id, json!({ "content": text })),
                    Err(error) => rpc::response_error(id, &RpcError::new(-32000, error)),
                },
                _ => rpc::response_error(
                    id,
                    &RpcError::new(-32000, "the client refused this file read"),
                ),
            }
        }
        acp::method::FS_WRITE_TEXT_FILE => {
            let request = FsRequest::from_json(params);
            let path = within_root(&shared.options.root, &request.path);
            let allowed = shared.options.fs_write == FsPolicy::Allow && path.is_some();
            let _ = sender.send(Event::FsRequest(FsRequestEvent {
                kind: FsRequestKind::Write,
                request: request.clone(),
                allowed,
            }));
            match (allowed, path, request.content) {
                (true, Some(path), Some(content)) => match write_text(&path, &content) {
                    Ok(()) => rpc::response_ok(id, json!({})),
                    Err(error) => rpc::response_error(id, &RpcError::new(-32000, error)),
                },
                _ => rpc::response_error(
                    id,
                    &RpcError::new(-32000, "the client refused this file write"),
                ),
            }
        }
        _ if method.starts_with(acp::method::TERMINAL_PREFIX) => {
            let _ = sender.send(Event::TerminalRequest {
                method: method.to_string(),
                params: params.clone(),
            });
            rpc::response_error(id, &RpcError::method_not_found(method))
        }
        _ => rpc::response_error(id, &RpcError::method_not_found(method)),
    };
    let _ = write_value(&shared.stdin, &reply);
}

/// Resolve a requested path and say whether it is inside the root. Relative
/// paths are taken from the root. A path that does not exist yet is resolved
/// through its parent, so a write cannot escape with `..`.
fn within_root(root: &Path, requested: &str) -> Option<PathBuf> {
    let root = std::fs::canonicalize(root).ok()?;
    let requested = Path::new(requested);
    let joined = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        root.join(requested)
    };
    let resolved = if joined.exists() {
        std::fs::canonicalize(&joined).ok()?
    } else {
        let parent = joined.parent()?;
        let parent = std::fs::canonicalize(parent).ok()?;
        parent.join(joined.file_name()?)
    };
    resolved.starts_with(&root).then_some(resolved)
}

fn read_text(path: &Path, line: Option<u64>, limit: Option<u64>) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    if line.is_none() && limit.is_none() {
        return Ok(text);
    }
    let start = line.unwrap_or(1).max(1) as usize - 1;
    let count = limit.map(|limit| limit as usize).unwrap_or(usize::MAX);
    let lines: Vec<&str> = text.lines().skip(start).take(count).collect();
    Ok(lines.join("\n"))
}

fn write_text(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, content).map_err(|error| error.to_string())
}

fn write_value(stdin: &Arc<Mutex<ChildStdin>>, value: &Value) -> std::io::Result<()> {
    let mut stdin = stdin
        .lock()
        .map_err(|_| std::io::Error::other("the agent's stdin lock was poisoned"))?;
    stdin.write_all(value.to_string().as_bytes())?;
    stdin.write_all(b"\n")?;
    stdin.flush()
}

fn text_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("console-ai-client-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a temp folder");
        root
    }

    #[test]
    fn a_path_inside_the_root_resolves() {
        let root = temp_root("inside");
        let path = root.join("a.txt");
        std::fs::write(&path, "hi").expect("a file");
        assert_eq!(
            within_root(&root, "a.txt"),
            Some(std::fs::canonicalize(&path).expect("the same file"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_path_outside_the_root_is_refused() {
        let root = temp_root("outside");
        assert_eq!(within_root(&root, "../elsewhere.txt"), None);
        assert_eq!(within_root(&root, "/etc/passwd"), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_new_file_resolves_through_its_parent() {
        let root = temp_root("new");
        std::fs::create_dir_all(root.join("sub")).expect("a folder");
        assert_eq!(
            within_root(&root, "sub/new.txt"),
            Some(std::fs::canonicalize(root.join("sub")).expect("the folder").join("new.txt"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_line_window_is_one_based() {
        let root = temp_root("lines");
        let path = root.join("lines.txt");
        std::fs::write(&path, "one\ntwo\nthree\nfour").expect("a file");
        assert_eq!(read_text(&path, Some(2), Some(2)), Ok("two\nthree".to_string()));
        assert_eq!(read_text(&path, None, None), Ok("one\ntwo\nthree\nfour".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_permission_result_names_its_option() {
        assert_eq!(
            permission_result(Some("once")),
            json!({ "outcome": { "outcome": "selected", "optionId": "once" } })
        );
        assert_eq!(
            permission_result(None),
            json!({ "outcome": { "outcome": "cancelled" } })
        );
    }
}
