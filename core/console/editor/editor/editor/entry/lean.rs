//! Entry point for the editor.
//!
//! Installs a fallback `send` command and opens a live session for the file
//! named on the command line.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};

/// State shared by everything holding a [`Session`].
#[derive(Debug, Default)]
pub struct SessionState {
    /// The words most recently sent to the session.
    pub words: Vec<String>,
    /// Set once the session has been asked to stop.
    pub quit: bool,
}

/// Editor session handed to commands.
#[derive(Clone, Debug)]
pub struct Session {
    pub file: PathBuf,
    pub journal: PathBuf,
    pub state: Arc<Mutex<SessionState>>,
}

impl Session {
    pub fn new(file: impl Into<PathBuf>, journal: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            journal: journal.into(),
            state: Arc::new(Mutex::new(SessionState::default())),
        }
    }

    pub fn words(&self) -> Vec<String> {
        self.lock_state().words.clone()
    }

    pub fn set_words(&self, words: Vec<String>) {
        self.lock_state().words = words;
    }

    pub fn quit(&self) {
        self.lock_state().quit = true;
    }

    pub fn should_quit(&self) -> bool {
        self.lock_state().quit
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, SessionState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Result of a send command: `(ok, message)`.
pub type SendResult = (bool, String);

/// A command callable as `(session words)`.
pub type SendCommand = fn(&mut Session, &[String]) -> SendResult;

/// The shared command table.
fn commands() -> &'static Mutex<HashMap<String, SendCommand>> {
    static COMMANDS: OnceLock<Mutex<HashMap<String, SendCommand>>> = OnceLock::new();
    COMMANDS.get_or_init(|| {
        let mut table = HashMap::new();
        table.insert("send".to_string(), stub_send as SendCommand);
        Mutex::new(table)
    })
}

/// Directory containing this module's source, as far as it can be located at
/// run time.
pub fn here() -> Option<PathBuf> {
    let source = Path::new(file!());
    if source.is_absolute() {
        return source.parent().map(Path::to_path_buf);
    }

    let root = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .or_else(|| std::env::current_dir().ok())?;
    let candidate = root.join(source);
    Some(
        candidate
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or(root),
    )
}

/// Dispatches through the command table, or reports that the real send
/// implementation could not be loaded.
pub fn stub_send(session: &mut Session, words: &[String]) -> SendResult {
    let real = {
        let table = commands()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        table.get("send").copied()
    };

    match real {
        Some(real) if !std::ptr::fn_addr_eq(real, stub_send as SendCommand) => {
            real(session, words)
        }
        _ => (true, "the send could not be loaded".to_string()),
    }
}

/// Installs the fallback send command.
pub fn register_stub_send() {
    commands()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert("send".to_string(), stub_send);
}

/// Installs a real send command, replacing the fallback.
pub fn register_send(command: SendCommand) {
    commands()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert("send".to_string(), command);
}

/// A writer shared between the session's worker thread and its owner.
pub type SharedWriter = Arc<Mutex<Box<dyn Write + Send>>>;

/// A live editor session: shared state, ports and an optional worker thread.
pub struct LiveSession {
    pub session: Session,
    input: Option<Box<dyn Read + Send>>,
    output: SharedWriter,
    running: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl LiveSession {
    /// Opens a session on the process's standard input and output.
    pub fn new(file: PathBuf, journal: PathBuf) -> io::Result<Self> {
        Ok(Self::with_ports(
            file,
            journal,
            Box::new(io::stdin()),
            Box::new(io::stdout()),
        ))
    }

    /// Opens a session on the given reader and writer.
    pub fn with_ports(
        file: PathBuf,
        journal: PathBuf,
        input: Box<dyn Read + Send>,
        output: Box<dyn Write + Send>,
    ) -> Self {
        Self {
            session: Session::new(file, journal),
            input: Some(input),
            output: Arc::new(Mutex::new(output)),
            running: Arc::new(AtomicBool::new(true)),
            worker: None,
        }
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Writes text to the session's output port.
    pub fn write(&self, text: &str) -> io::Result<()> {
        let mut output = self
            .output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        output.write_all(text.as_bytes())?;
        output.flush()
    }

    /// Starts the worker thread that reads commands from the input port.
    pub fn start(&mut self) -> io::Result<()> {
        if self.worker.is_some() {
            return Ok(());
        }

        let input = self
            .input
            .take()
            .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "live session already started"))?;
        let session = self.session.clone();
        let output = Arc::clone(&self.output);
        let running = Arc::clone(&self.running);

        self.worker = Some(
            thread::Builder::new()
                .name("runtd-live".to_string())
                .spawn(move || event_loop(session, input, output, running))?,
        );
        Ok(())
    }

    /// Asks the worker to stop. A blocking read cannot be interrupted
    /// portably, so the handle is detached rather than joined.
    pub fn stop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        self.worker.take();
    }
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

fn event_loop(
    mut session: Session,
    input: Box<dyn Read + Send>,
    output: SharedWriter,
    running: Arc<AtomicBool>,
) {
    let mut reader = BufReader::new(input);
    let mut line = String::new();

    while running.load(Ordering::SeqCst) {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }

        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        if words.is_empty() {
            continue;
        }

        session.set_words(words.clone());
        if words.first().map(String::as_str) == Some("quit") {
            session.quit();
        }

        let (ok, message) = stub_send(&mut session, &words);
        let prefix = if ok { "" } else { "error: " };
        let mut output = output
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _ = writeln!(output, "{prefix}{message}");
        let _ = output.flush();

        if session.should_quit() {
            break;
        }
    }

    running.store(false, Ordering::SeqCst);
}

/// Host services needed to open a live session.
pub trait FileSessionServices {
    fn journal_path_for(&self, file: &Path) -> PathBuf;
    fn state_dir(&self) -> PathBuf;
    fn ensure_dir(&self, dir: &Path) -> io::Result<()>;
    fn live_session(&self, file: &Path, journal: &Path) -> io::Result<LiveSession>;
}

/// The local host: state lives under the user's state directory and sessions
/// use the process's standard ports.
#[derive(Debug, Clone)]
pub struct Host {
    state_dir: PathBuf,
}

impl Host {
    pub fn new(state_dir: impl Into<PathBuf>) -> Self {
        Self {
            state_dir: state_dir.into(),
        }
    }
}

impl Default for Host {
    fn default() -> Self {
        Self::new(default_state_dir())
    }
}

fn default_state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(dir).join("runtd");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local").join("state").join("runtd");
    }
    PathBuf::from(".runtd")
}

impl FileSessionServices for Host {
    fn journal_path_for(&self, file: &Path) -> PathBuf {
        let absolute = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        let mut hasher = DefaultHasher::new();
        absolute.hash(&mut hasher);

        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("session");
        self.state_dir()
            .join("journal")
            .join(format!("{name}-{:016x}.journal", hasher.finish()))
    }

    fn state_dir(&self) -> PathBuf {
        self.state_dir.clone()
    }

    fn ensure_dir(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)
    }

    fn live_session(&self, file: &Path, journal: &Path) -> io::Result<LiveSession> {
        LiveSession::new(file.to_path_buf(), journal.to_path_buf())
    }
}

/// Opens a live session for `path`, making sure its journal directory exists.
pub fn file_session<H: FileSessionServices>(host: &H, path: &Path) -> io::Result<LiveSession> {
    let file = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let journal = host.journal_path_for(&file);
    let journal_dir = host.state_dir().join("journal");
    host.ensure_dir(&journal_dir)?;
    host.live_session(&file, &journal)
}

/// Entry point: opens the file named by the first argument, or explains how
/// to use it.
pub fn lean_edit<H: FileSessionServices, W: Write>(
    host: &H,
    args: &[String],
    out: &mut W,
) -> io::Result<Option<LiveSession>> {
    match args.first() {
        None => {
            writeln!(out, "runtd needs a file: runtd FILE")?;
            Ok(None)
        }
        Some(path) => Ok(Some(file_session(host, Path::new(path))?)),
    }
}
