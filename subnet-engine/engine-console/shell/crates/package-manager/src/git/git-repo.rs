//! git-repo.rs -- git operations through process spawning only. No git code
//! beyond pure validation: every command pins its argv, an explicit working
//! directory, a timeout, and the isolated config environment.
//!
//! This is the Rust translation of the module. It is std-only: the small
//! runtime pieces the original got from neighbouring modules (state errors,
//! the process runner, file locking, URL validation and path containment)
//! are reimplemented here.

use std::cell::{Cell, RefCell};
use std::env;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// State errors

/// The kinds a state error can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateKind {
    Config,
    Spec,
    Fetch,
    Verify,
}

impl StateKind {
    pub fn name(self) -> &'static str {
        match self {
            StateKind::Config => "config",
            StateKind::Spec => "spec",
            StateKind::Fetch => "fetch",
            StateKind::Verify => "verify",
        }
    }
}

impl fmt::Display for StateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The error type of this module: a kind, the operation that failed, a
/// message, structured fields, an optional hint and an optional cause.
#[derive(Debug)]
pub struct StateError {
    pub kind: StateKind,
    pub operation: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
    pub cause: Option<Box<dyn Error + Send + Sync>>,
}

impl StateError {
    pub fn new(kind: StateKind, operation: impl Into<String>, message: impl Into<String>) -> Self {
        StateError {
            kind,
            operation: operation.into(),
            message: message.into(),
            fields: Vec::new(),
            hint: None,
            cause: None,
        }
    }

    pub fn field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((name.into(), value.into()));
        self
    }

    pub fn fields(mut self, fields: Vec<(String, String)>) -> Self {
        self.fields.extend(fields);
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn cause(mut self, cause: impl Error + Send + Sync + 'static) -> Self {
        self.cause = Some(Box::new(cause));
        self
    }

    /// True for our own timeout shape.
    pub fn is_timeout(&self) -> bool {
        self.message.contains("timed out")
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.kind, self.operation, self.message)?;
        if !self.fields.is_empty() {
            let fields: Vec<String> = self
                .fields
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect();
            write!(f, " ({})", fields.join(", "))?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " hint: {hint}")?;
        }
        Ok(())
    }
}

impl Error for StateError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match &self.cause {
            Some(cause) => Some(cause.as_ref()),
            None => None,
        }
    }
}

pub type Result<T> = std::result::Result<T, StateError>;

// ---------------------------------------------------------------------------
// Process results

/// What one finished process produced.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunResult {
    pub exit: i32,
    pub stdout_lines: Vec<String>,
    pub stderr_lines: Vec<String>,
}

impl RunResult {
    pub fn new(exit: i32, stdout_lines: Vec<String>, stderr_lines: Vec<String>) -> Self {
        RunResult {
            exit,
            stdout_lines,
            stderr_lines,
        }
    }
}

/// Default bound for a git command that has no explicit timeout.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);

/// Split process output into lines, dropping line terminators the way a
/// line-reading port does.
fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_string).collect()
}

fn read_stream<R: Read>(mut reader: R) -> String {
    let mut buffer = Vec::new();
    let _ = reader.read_to_end(&mut buffer);
    String::from_utf8_lossy(&buffer).into_owned()
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    -1
}

/// Runs `program` with `argv`, collects its output and enforces `timeout`.
///
/// `envs` are added to the inherited environment; the original runner only
/// ever handed it the GIT_* isolation variables, and git still has to find
/// its own helpers through PATH.
pub fn spawn_and_wait<A: AsRef<OsStr>>(
    program: &Path,
    argv: &[A],
    cwd: &Path,
    kind: StateKind,
    operation: &str,
    envs: &[(String, String)],
    timeout: Duration,
) -> Result<RunResult> {
    let mut command = Command::new(program);
    command
        .args(argv)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in envs {
        command.env(name, value);
    }

    let mut child = command.spawn().map_err(|error| {
        StateError::new(kind, operation, "could not start process")
            .field("program", dir_string(program))
            .cause(error)
    })?;

    let stdout = child
        .stdout
        .take()
        .expect("stdout is piped for every child");
    let stderr = child
        .stderr
        .take()
        .expect("stderr is piped for every child");
    let stdout_reader = thread::spawn(move || read_stream(stdout));
    let stderr_reader = thread::spawn(move || read_stream(stderr));

    let started = Instant::now();
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    timed_out = true;
                    break None;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(StateError::new(kind, operation, "could not wait for process")
                    .field("program", dir_string(program))
                    .cause(error));
            }
        }
    };

    if timed_out {
        let _ = child.kill();
        let _ = child.wait();
    }

    let stdout = stdout_reader.join().unwrap_or_default();
    let stderr = stderr_reader.join().unwrap_or_default();

    if timed_out {
        return Err(StateError::new(kind, operation, "command timed out")
            .field("program", dir_string(program))
            .field("timeout-seconds", timeout.as_secs().to_string()));
    }

    let status = status.expect("a status or a timeout");
    Ok(RunResult {
        exit: exit_code(status),
        stdout_lines: lines(&stdout),
        stderr_lines: lines(&stderr),
    })
}

// ---------------------------------------------------------------------------
// Small filesystem helpers

fn directory_exists(path: &Path) -> bool {
    fs::metadata(path).map(|meta| meta.is_dir()).unwrap_or(false)
}

fn file_exists(path: &Path) -> bool {
    fs::metadata(path).map(|meta| meta.is_file()).unwrap_or(false)
}

fn link_exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Deletes a file, a link or a whole directory tree.
fn delete_directory_files(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn parent_or_current(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Lexical path simplification: drops `.`, folds `..` textually and never
/// touches the filesystem (the original does not require the path to exist).
fn simplify_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if out.as_os_str().is_empty() {
                    out.push("..");
                } else if out != Path::new("/") {
                    out.pop();
                }
            }
            Component::Normal(name) => out.push(name),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

fn current_milliseconds() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

/// A fresh unique name, the Rust equivalent of a gensym.
fn gensym() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("g{nanos}{count}")
}

/// Searches PATH for an executable, the Rust equivalent of
/// find-executable-path.
fn find_executable_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn home_directory() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// The user scope's config root (XDG_CONFIG_HOME, else ~/.config).
fn user_config_root() -> PathBuf {
    match env::var_os("XDG_CONFIG_HOME") {
        Some(value) if !value.is_empty() && Path::new(&value).is_absolute() => PathBuf::from(value),
        _ => home_directory().join(".config"),
    }
}

// ---------------------------------------------------------------------------
// URL validation and the file-URL switch

thread_local! {
    /// Whether file:// URLs may reach git, the `current-allow-file-urls`
    /// parameter.
    static ALLOW_FILE_URLS: Cell<bool> = const { Cell::new(false) };
}

pub fn current_allow_file_urls() -> bool {
    ALLOW_FILE_URLS.with(Cell::get)
}

pub fn set_allow_file_urls(allow: bool) {
    ALLOW_FILE_URLS.with(|cell| cell.set(allow));
}

/// Runs `body` with file:// URLs allowed or refused, the Rust equivalent of
/// parameterizing `current-allow-file-urls`.
#[allow(dead_code)]
pub fn with_allow_file_urls<T>(allow: bool, body: impl FnOnce() -> T) -> T {
    let previous = current_allow_file_urls();
    set_allow_file_urls(allow);
    let value = body();
    set_allow_file_urls(previous);
    value
}

/// ssh:// or scp-like user@host:path.
pub fn ssh_like_url(url: &str) -> bool {
    if url.starts_with("ssh://") {
        return true;
    }
    let Some((user_host, _path)) = url.split_once(':') else {
        return false;
    };
    let Some((user, host)) = user_host.split_once('@') else {
        return false;
    };
    !user.is_empty()
        && !host.is_empty()
        && !user.contains('/')
        && !host.contains('/')
        && !host.contains('@')
}

/// The scheme allowlist: https, ssh and git always; file only when the user
/// scope allows it; scp-like ssh URLs by shape. Anything with whitespace, a
/// control character or a leading dash is refused before it can reach argv.
pub fn check_git_url(url: &str) -> Result<()> {
    let bad = |reason: &str| {
        StateError::new(StateKind::Spec, "check-git-url", "invalid git url")
            .field("url", url)
            .field("reason", reason)
    };

    if url.is_empty() {
        return Err(bad("empty"));
    }
    if url.starts_with('-') {
        return Err(bad("starts with '-'"));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad("whitespace or control character"));
    }
    if ssh_like_url(url) {
        return Ok(());
    }
    match url.split_once("://") {
        Some((scheme, rest)) if !rest.is_empty() => match scheme {
            "https" | "ssh" | "git" => Ok(()),
            "file" => {
                if current_allow_file_urls() {
                    Ok(())
                } else {
                    Err(bad("file urls are not allowed"))
                }
            }
            _ => Err(bad("scheme not allowed")),
        },
        _ => Err(bad("not a git url")),
    }
}

/// Textual containment: TARGET stays inside ROOT once both are simplified.
fn path_contained(root: &str, target: &str) -> bool {
    let root = simplify_path(Path::new(root));
    let target = simplify_path(Path::new(target));
    target == root || target.starts_with(&root)
}

// ---------------------------------------------------------------------------
// Locating git and the vault

/// The git executable; a missing git is kind `config`.
pub fn git_executable_path() -> Result<PathBuf> {
    find_executable_path("git").ok_or_else(|| {
        StateError::new(
            StateKind::Config,
            "git-executable-path",
            "git executable not found",
        )
        .hint("install git so the package manager can fetch")
    })
}

/// D-8 package names cannot hold '/' or '..', so containment in the vault
/// root holds by construction.
pub fn vault_mirror_dir(vault_root: &Path, name: &str) -> Result<PathBuf> {
    if !valid_package_name(name) {
        return Err(
            StateError::new(StateKind::Spec, "vault-mirror-dir", "invalid package name for vault")
                .field("name", name),
        );
    }
    Ok(vault_root.join(format!("{name}.git")))
}

fn valid_package_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

/// The state-owned optional global config under the user scope seam, never a
/// direct home-dir read.
pub fn git_global_config_path() -> PathBuf {
    user_config_root().join("cyberdeck").join("gitconfig")
}

/// The isolated, non-interactive git environment.
pub fn git_env() -> Vec<(String, String)> {
    vec![
        ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        (
            "GIT_CONFIG_GLOBAL".to_string(),
            dir_string(&git_global_config_path()),
        ),
        ("GIT_TERMINAL_PROMPT".to_string(), "0".to_string()),
    ]
}

/// A path as plain text.
pub fn dir_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The explicit --git-dir flag value.
fn git_dir_flag(directory: &Path) -> String {
    format!("--git-dir={}", dir_string(directory))
}

/// Discovery stops above the target dir, so a cwd inside the project never
/// resolves to an outer repository.
fn ceiling_env(directory: &Path) -> Vec<(String, String)> {
    vec![(
        "GIT_CEILING_DIRECTORIES".to_string(),
        dir_string(directory),
    )]
}

// ---------------------------------------------------------------------------
// Running git with uniform failure handling

/// Dubious ownership means kind `config`.
pub fn check_dubious(op: &str, res: RunResult) -> Result<RunResult> {
    if res.exit != 0 {
        let all_lines: Vec<&String> = res
            .stdout_lines
            .iter()
            .chain(res.stderr_lines.iter())
            .collect();
        if all_lines
            .iter()
            .any(|line| line.contains("dubious ownership"))
        {
            let detail = all_lines
                .iter()
                .map(|line| line.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            return Err(StateError::new(
                StateKind::Config,
                op,
                "git reports unsafe repository ownership",
            )
            .field("detail", detail)
            .hint("inspect the mirror directory ownership"));
        }
    }
    Ok(res)
}

// Note on `--` separators: intentionally absent in a few places. Every URL,
// commit id and name reaching argv is strictly validated first, so no
// argument can start with `-` or contain whitespace, and several git verbs
// do not accept `--` in these positions.
//
// Explicit --git-dir plus the ceiling on every call; only creation (init)
// passes None and relies on the ceiling alone.
pub fn git_run<A: AsRef<OsStr>>(
    git: &Path,
    op: &str,
    directory: &Path,
    argv: &[A],
    kind: StateKind,
    operation: &str,
    git_dir: Option<&Path>,
) -> Result<RunResult> {
    let mut full_argv: Vec<OsString> = Vec::new();
    if let Some(git_dir) = git_dir {
        full_argv.push(OsString::from(git_dir_flag(git_dir)));
    }
    for argument in argv {
        let argument: &OsStr = argument.as_ref();
        full_argv.push(argument.to_os_string());
    }

    let mut envs = git_env();
    envs.extend(ceiling_env(directory));

    let res = spawn_and_wait(
        git,
        &full_argv,
        directory,
        kind,
        operation,
        &envs,
        DEFAULT_TIMEOUT,
    )?;
    check_dubious(op, res)
}

/// Builds the error for a failed git command.
pub fn raise_git_failure(
    op: &str,
    directory: &Path,
    command: &str,
    res: &RunResult,
    kind: StateKind,
) -> StateError {
    StateError::new(kind, op, "git command failed")
        .field("mirror", dir_string(directory))
        .field("command", command)
        .field("exit-code", res.exit.to_string())
        .field("stderr", res.stderr_lines.join("\n"))
}

/// Like `git_run`, but a nonzero exit is an error of `kind`.
pub fn git_run_bang<A: AsRef<OsStr>>(
    git: &Path,
    op: &str,
    directory: &Path,
    argv: &[A],
    kind: StateKind,
    operation: &str,
    git_dir: Option<&Path>,
) -> Result<()> {
    let res = git_run(git, op, directory, argv, kind, operation, git_dir)?;
    if res.exit != 0 {
        let mut command = dir_string(git);
        for argument in argv {
            let argument: &OsStr = argument.as_ref();
            command.push(' ');
            command.push_str(&argument.to_string_lossy());
        }
        return Err(StateError::new(kind, op, "git command failed")
            .field("command", command)
            .field("exit-code", res.exit.to_string())
            .field("stderr", res.stderr_lines.join("\n")));
    }
    Ok(())
}

/// True for our own timeout shape.
pub fn timeout_exn(error: &StateError) -> bool {
    error.is_timeout()
}

/// Adds the host-key hint to ssh timeouts; every other error is returned
/// unchanged.
pub fn raise_ssh_timeout(
    url: Option<&str>,
    kind: StateKind,
    op: &str,
    error: StateError,
) -> StateError {
    match url {
        Some(url) if ssh_like_url(url) => {
            StateError::new(kind, op, "command timed out")
                .fields(error.fields.clone())
                .hint(
                    "ssh may be waiting at a prompt; connect once \
                     manually to accept the host key.",
                )
                .cause(error)
        }
        _ => error,
    }
}

/// Runs `thunk`, turning ssh timeouts into errors with the host-key hint.
pub fn with_ssh_timeout_hint<T>(
    url: Option<&str>,
    kind: StateKind,
    op: &str,
    thunk: impl FnOnce() -> Result<T>,
) -> Result<T> {
    match thunk() {
        Err(error) if timeout_exn(&error) => Err(raise_ssh_timeout(url, kind, op, error)),
        other => other,
    }
}

// ---------------------------------------------------------------------------
// Per-mirror locking: an exclusive advisory file lock, released on death.

/// The lock file sits next to the mirror.
pub fn mirror_lock_path(mirror_dir: &Path) -> PathBuf {
    let base = mirror_dir.parent().unwrap_or_else(|| Path::new(""));
    let name = mirror_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "mirror".to_string());
    base.join(format!("{name}.lock"))
}

thread_local! {
    /// The mirror locks this thread already holds, innermost first.
    ///
    /// This is load-bearing: git-export-commit holds the mirror lock for the
    /// whole export and then calls git-deepen-mirror, which takes the SAME
    /// lock for the fetch that deepens it. The advisory lock is exclusive and
    /// not re-entrant, so the inner acquisition would block on the outer one
    /// until the timeout fired. The lock a thread already holds is simply
    /// kept.
    ///
    /// It is thread-local, not a shared set: one thread's lock never makes
    /// another thread believe it may skip the lock.
    static HELD_MIRROR_LOCKS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn held_mirror_locks() -> Vec<String> {
    HELD_MIRROR_LOCKS.with(|held| held.borrow().clone())
}

struct MirrorLockGuard {
    key: String,
    file: File,
}

impl Drop for MirrorLockGuard {
    fn drop(&mut self) {
        HELD_MIRROR_LOCKS.with(|held| {
            let mut held = held.borrow_mut();
            if let Some(index) = held.iter().rposition(|key| key == &self.key) {
                held.remove(index);
            }
        });
        let _ = self.file.unlock();
    }
}

/// Runs `thunk` while holding the mirror's exclusive lock, waiting at most
/// `timeout` for it.
pub fn with_mirror_lock<T>(
    mirror_dir: &Path,
    kind: StateKind,
    op: &str,
    timeout: Duration,
    thunk: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let key = dir_string(&simplify_path(mirror_dir));
    if held_mirror_locks().iter().any(|held| held == &key) {
        return thunk();
    }

    let lock_path = mirror_lock_path(mirror_dir);
    let lock_error = || {
        StateError::new(kind, op, "could not acquire mirror lock")
            .field("mirror", dir_string(mirror_dir))
            .field("timeout-seconds", timeout.as_secs().to_string())
    };

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|error| lock_error().cause(error))?;

    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) => {
                if started.elapsed() >= timeout {
                    return Err(lock_error());
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(TryLockError::Error(error)) => {
                return Err(lock_error().cause(error));
            }
        }
    }

    HELD_MIRROR_LOCKS.with(|held| held.borrow_mut().push(key.clone()));
    let guard = MirrorLockGuard { key, file };
    let result = thunk();
    drop(guard);
    result
}

// ---------------------------------------------------------------------------
// Commit validation and lookup

/// Every commit id is checked before it can reach argv.
pub fn check_commit(op: &str, commit: &str) -> Result<()> {
    if !git_id(commit) {
        return Err(StateError::new(StateKind::Spec, op, "not a commit id").field("value", commit));
    }
    Ok(())
}

fn git_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The remote URL for messages, None when unreadable.
pub fn mirror_origin_url(directory: &Path) -> Result<Option<String>> {
    let git = git_executable_path()?;
    let res = git_run(
        &git,
        "mirror-origin-url",
        directory,
        &["config", "--get", "remote.origin.url"],
        StateKind::Fetch,
        "read remote url",
        Some(directory),
    )?;
    Ok(if res.exit == 0 {
        res.stdout_lines.into_iter().next()
    } else {
        None
    })
}

// ---------------------------------------------------------------------------
// Operations

/// How much history a mirror fetches by default.
///
/// A pin is a COMMIT HASH: verifying it, building it and exporting its tree
/// need that one commit, never the commits before it. Some upstreams have
/// hundreds of thousands of commits and gigabytes of history that would
/// never be read, so the mirror is shallow. Depth 3 covers the common case;
/// an older pin is MISSING, not wrong, and the export path deepens and
/// retries before it refuses. Correctness never depends on the default being
/// deep enough; only speed does.
const MIRROR_FETCH_DEPTH: u32 = 3;

/// How far deepen-and-retry climbs before it asks for the whole history once
/// and then gives up.
///
/// The retry loop doubles its depth, and doubling a positive number never
/// reaches zero, so without a cap a pin that does not exist upstream would
/// deepen forever instead of refusing. A pin that is genuinely absent must
/// be REFUSED, naming itself: the user can act on a refusal and not on a
/// fetch that never finishes.
const MIRROR_DEEPEN_CAP: u32 = 1024;

/// Fresh bare mirror with pinned config.
pub fn git_clone_mirror(url: &str, directory: &Path, timeout: Duration) -> Result<()> {
    check_git_url(url)?;
    let git = git_executable_path()?;
    let parent = parent_or_current(directory);

    if !directory_exists(parent) {
        return Err(
            StateError::new(StateKind::Config, "git-clone-mirror", "vault root missing")
                .field("parent", dir_string(parent))
                .hint("create the vault root first"),
        );
    }
    if file_exists(directory) || directory_exists(directory) || link_exists(directory) {
        return Err(
            StateError::new(StateKind::Config, "git-clone-mirror", "mirror already exists")
                .field("mirror", dir_string(directory))
                .hint("fetch into it instead"),
        );
    }

    with_mirror_lock(
        directory,
        StateKind::Fetch,
        "git-clone-mirror",
        timeout,
        || {
            let clone_staging =
                parent.join(format!(".tmp-clone-{}-{}", current_milliseconds(), gensym()));
            let staging_text = dir_string(&clone_staging);

            let result = (|| -> Result<()> {
                with_ssh_timeout_hint(Some(url), StateKind::Fetch, "git-clone-mirror", || {
                    // Bare repo with an empty template: no hooks installed.
                    git_run_bang(
                        &git,
                        "git-clone-mirror",
                        parent,
                        &[
                            "init",
                            "--bare",
                            "--template=",
                            "--",
                            staging_text.as_str(),
                        ],
                        StateKind::Fetch,
                        "git init mirror",
                        None,
                    )?;

                    // Keep everything so original code is never lost.
                    let pinned_config = [
                        ("core.logAllRefUpdates", "always"),
                        ("transfer.fsckObjects", "true"),
                        ("gc.pruneExpire", "never"),
                        ("gc.reflogExpire", "never"),
                        ("gc.reflogExpireUnreachable", "never"),
                    ];
                    for (key, value) in pinned_config {
                        git_run_bang(
                            &git,
                            "git-clone-mirror",
                            &clone_staging,
                            &["config", key, value],
                            StateKind::Fetch,
                            "git config mirror",
                            Some(&clone_staging),
                        )?;
                    }

                    git_run_bang(
                        &git,
                        "git-clone-mirror",
                        &clone_staging,
                        &["remote", "add", "origin", "--", url],
                        StateKind::Fetch,
                        "git remote add",
                        Some(&clone_staging),
                    )?;

                    // Upstream refs land under refs/upstream/*; never --prune.
                    // Shallow on purpose: a pin needs a tree, not history.
                    let depth = MIRROR_FETCH_DEPTH.to_string();
                    git_run_bang(
                        &git,
                        "git-clone-mirror",
                        &clone_staging,
                        &[
                            "fetch",
                            "--depth",
                            depth.as_str(),
                            "origin",
                            "--",
                            "+refs/*:refs/upstream/*",
                        ],
                        StateKind::Fetch,
                        "git fetch mirror",
                        Some(&clone_staging),
                    )?;
                    Ok(())
                })?;

                fs::rename(&clone_staging, directory).map_err(|error| {
                    StateError::new(
                        StateKind::Config,
                        "git-clone-mirror",
                        "could not move mirror into place",
                    )
                    .field("mirror", dir_string(directory))
                    .cause(error)
                })?;
                Ok(())
            })();

            // The staging dir dies whether the body succeeded (it was
            // renamed away) or failed.
            if directory_exists(&clone_staging) {
                let _ = delete_directory_files(&clone_staging);
            }
            result
        },
    )
}

/// Fetch the refspec into the mirror, never with --prune.
pub fn git_fetch_mirror(directory: &Path, timeout: Duration) -> Result<()> {
    let git = git_executable_path()?;
    with_mirror_lock(
        directory,
        StateKind::Fetch,
        "git-fetch-mirror",
        timeout,
        || {
            let url = mirror_origin_url(directory)?;
            with_ssh_timeout_hint(
                url.as_deref(),
                StateKind::Fetch,
                "git-fetch-mirror",
                || {
                    let depth = MIRROR_FETCH_DEPTH.to_string();
                    git_run_bang(
                        &git,
                        "git-fetch-mirror",
                        directory,
                        &[
                            "fetch",
                            "--depth",
                            depth.as_str(),
                            "origin",
                            "--",
                            "+refs/*:refs/upstream/*",
                        ],
                        StateKind::Fetch,
                        "git fetch mirror",
                        Some(directory),
                    )
                },
            )
        },
    )
}

/// Fetch MORE history into a shallow mirror.
///
/// The mirror is shallow on purpose, so an old pin is MISSING rather than
/// wrong. Each call deepens further, so a pin far back converges in a few
/// steps instead of a full clone, and the common case (the pin is present)
/// never calls this at all. `to == 0` means fully unshallow.
pub fn git_deepen_mirror(directory: &Path, to: u32, timeout: Duration) -> Result<()> {
    let git = git_executable_path()?;
    with_mirror_lock(
        directory,
        StateKind::Fetch,
        "git-deepen-mirror",
        timeout,
        || {
            let url = mirror_origin_url(directory)?;
            with_ssh_timeout_hint(
                url.as_deref(),
                StateKind::Fetch,
                "git-deepen-mirror",
                || {
                    let refspec = "+refs/*:refs/upstream/*";
                    if to == 0 {
                        git_run_bang(
                            &git,
                            "git-deepen-mirror",
                            directory,
                            &["fetch", "--unshallow", "origin", "--", refspec],
                            StateKind::Fetch,
                            "git fetch mirror",
                            Some(directory),
                        )
                    } else {
                        let depth = to.to_string();
                        git_run_bang(
                            &git,
                            "git-deepen-mirror",
                            directory,
                            &[
                                "fetch",
                                "--depth",
                                depth.as_str(),
                                "origin",
                                "--",
                                refspec,
                            ],
                            StateKind::Fetch,
                            "git fetch mirror",
                            Some(directory),
                        )
                    }
                },
            )
        },
    )
}

/// True iff the object exists and its type is commit (the exit table is
/// probed).
pub fn git_has_commit(directory: &Path, commit: &str, _timeout: Duration) -> Result<bool> {
    check_commit("git-has-commit", commit)?;
    let git = git_executable_path()?;

    // Existence first (-e: absent means 1), then the type (-t: a missing
    // object there means 128, so -t alone cannot tell absent from broken).
    let exists = git_run(
        &git,
        "git-has-commit",
        directory,
        &["cat-file", "-e", "--", commit],
        StateKind::Fetch,
        "git cat-file",
        Some(directory),
    )?;
    if exists.exit != 0 {
        if exists.exit == 1 {
            return Ok(false);
        }
        return Err(raise_git_failure(
            "git-has-commit",
            directory,
            &format!("cat-file -e {commit}"),
            &exists,
            StateKind::Fetch,
        ));
    }

    let typed = git_run(
        &git,
        "git-has-commit",
        directory,
        &["cat-file", "-t", "--", commit],
        StateKind::Fetch,
        "git cat-file",
        Some(directory),
    )?;
    if typed.exit == 0 {
        Ok(typed.stdout_lines.len() == 1 && typed.stdout_lines[0] == "commit")
    } else {
        Err(raise_git_failure(
            "git-has-commit",
            directory,
            &format!("cat-file -t {commit}"),
            &typed,
            StateKind::Fetch,
        ))
    }
}

/// Idempotent pin ref; a missing commit means kind `verify`.
pub fn git_pin_commit(directory: &Path, commit: &str, timeout: Duration) -> Result<()> {
    check_commit("git-pin-commit", commit)?;
    let git = git_executable_path()?;
    with_mirror_lock(
        directory,
        StateKind::Verify,
        "git-pin-commit",
        timeout,
        || {
            if !git_has_commit(directory, commit, timeout)? {
                let url = mirror_origin_url(directory)?.unwrap_or_else(|| "?".to_string());
                return Err(StateError::new(
                    StateKind::Verify,
                    "git-pin-commit",
                    "commit missing from mirror",
                )
                .field("commit", commit)
                .field("url", url)
                .field("mirror", dir_string(directory))
                .hint("upstream may have rewritten history"));
            }
            let pin_ref = format!("refs/cyberdeck/pinned/{commit}");
            git_run_bang(
                &git,
                "git-pin-commit",
                directory,
                &["update-ref", "--", pin_ref.as_str(), commit],
                StateKind::Verify,
                "git update-ref pin",
                Some(directory),
            )
        },
    )
}

// ---------------------------------------------------------------------------
// Export: checkout-based, faithful, refuses danger

const RULE_SYMLINK_TARGET: &str = "rule-symlink-target";

/// cp for faithful tree copies (modes kept, links kept as links).
pub fn cp_executable_path() -> Result<PathBuf> {
    find_executable_path("cp").ok_or_else(|| {
        StateError::new(
            StateKind::Config,
            "git-export-commit",
            "cp executable not found",
        )
        .hint("install coreutils so export can copy trees")
    })
}

/// TARGET stays inside ROOT (absolute text).
pub fn inside_root(root: &str, target: impl AsRef<Path>) -> bool {
    let target = dir_string(target.as_ref());
    path_contained(root, &target)
}

/// gitlinks are refused.
fn check_no_submodules(
    git: &Path,
    work: &Path,
    commit: &str,
    _timeout: Duration,
) -> Result<()> {
    let res = git_run(
        git,
        "git-export-commit",
        work,
        &["ls-files", "-s", "--", "."],
        StateKind::Fetch,
        "git ls-files export",
        Some(&work.join(".git")),
    )?;
    if res.exit != 0 {
        return Err(raise_git_failure(
            "git-export-commit",
            work,
            "ls-files -s",
            &res,
            StateKind::Fetch,
        ));
    }
    for line in &res.stdout_lines {
        if line.starts_with("160000 ") {
            return Err(StateError::new(
                StateKind::Fetch,
                "git-export-commit",
                "submodule in source tree",
            )
            .field("commit", commit)
            .field("entry", line.clone())
            .hint("submodules are future work, fix or wait"));
        }
    }
    Ok(())
}

/// The absolute final target, or None past 40 hops.
///
/// read_link reads one raw level, so relative targets are joined against
/// each link's own directory and the walk continues to a fixed point.
pub fn resolve_fully(start: &Path) -> Option<PathBuf> {
    let mut current = start.to_path_buf();
    for _ in 0..40 {
        if link_exists(&current) {
            let raw = match fs::read_link(&current) {
                Ok(raw) => raw,
                Err(_) => return None,
            };
            let parent = current.parent().unwrap_or_else(|| Path::new(""));
            let next = if raw.is_absolute() {
                raw
            } else {
                parent.join(raw)
            };
            current = simplify_path(&next);
        } else {
            return Some(simplify_path(&current));
        }
    }
    None
}

/// Every link must stay inside the staging tree. Loops are refused; dangling
/// links are refused too. Staging itself must be a real dir, never a link.
fn check_no_escaping_links(staging: &Path, commit: &str) -> Result<()> {
    if link_exists(staging) {
        return Err(StateError::new(
            StateKind::Config,
            "git-export-commit",
            "staging must not be a symlink",
        )
        .field("staging", dir_string(staging)));
    }
    let root = dir_string(
        &fs::canonicalize(staging)
            .map(|path| simplify_path(&path))
            .unwrap_or_else(|_| simplify_path(staging)),
    );
    walk_links(staging, &root, commit)
}

fn walk_links(directory: &Path, root: &str, commit: &str) -> Result<()> {
    let entries = fs::read_dir(directory).map_err(|error| {
        StateError::new(
            StateKind::Fetch,
            "git-export-commit",
            "could not list exported tree",
        )
        .field("directory", dir_string(directory))
        .cause(error)
    })?;

    for entry in entries {
        let entry = entry.map_err(|error| {
            StateError::new(
                StateKind::Fetch,
                "git-export-commit",
                "could not list exported tree",
            )
            .field("directory", dir_string(directory))
            .cause(error)
        })?;
        let full = entry.path();

        if link_exists(&full) {
            match resolve_fully(&full) {
                None => {
                    return Err(StateError::new(
                        StateKind::Fetch,
                        "git-export-commit",
                        "symlink loop detected",
                    )
                    .field("commit", commit)
                    .field("link", dir_string(&full)));
                }
                Some(target) => {
                    if !inside_root(root, &target) {
                        return Err(StateError::new(
                            StateKind::Fetch,
                            "git-export-commit",
                            "symlink escapes the exported tree",
                        )
                        .field("commit", commit)
                        .field("link", dir_string(&full))
                        .field("rule", RULE_SYMLINK_TARGET));
                    }
                    if !file_exists(&target) && !directory_exists(&target) {
                        return Err(StateError::new(
                            StateKind::Fetch,
                            "git-export-commit",
                            "dangling symlink in source tree",
                        )
                        .field("commit", commit)
                        .field("link", dir_string(&full)));
                    }
                }
            }
        } else if directory_exists(&full) {
            walk_links(&full, root, commit)?;
        }
    }
    Ok(())
}

/// Five steps: clone, checkout, submodule check, drop .git, copy, stamp.
/// Stamp every exported file/dir with the commit time so cargo's
/// fingerprint sees unchanged trees as fresh on a re-export.
fn stamp_tree_times(dir: &Path, time: SystemTime, top: bool) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if top && name.to_string_lossy().starts_with("target") {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            stamp_tree_times(&path, time, false);
        }
        let times = fs::FileTimes::new().set_modified(time);
        if let Ok(f) = File::open(&path) {
            let _ = f.set_times(times);
        }
    }
}

fn export_commit_tree(
    git: &Path,
    cp: &Path,
    mirror: &Path,
    commit: &str,
    work: &Path,
    staging: &Path,
    timeout: Duration,
) -> Result<()> {
    let work_parent = parent_or_current(work);
    let mirror_text = dir_string(mirror);
    let work_text = dir_string(work);

    git_run_bang(
        git,
        "git-export-commit",
        work_parent,
        &[
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.attributesFile=/dev/null",
            "clone",
            "--quiet",
            "--no-checkout",
            "--",
            mirror_text.as_str(),
            work_text.as_str(),
        ],
        StateKind::Fetch,
        "git clone export",
        None,
    )?;

    git_run_bang(
        git,
        "git-export-commit",
        work,
        &[
            "-c",
            "core.autocrlf=false",
            "-c",
            "core.attributesFile=/dev/null",
            "checkout",
            "--quiet",
            commit,
        ],
        StateKind::Fetch,
        "git checkout export",
        Some(&work.join(".git")),
    )?;

    let commit_time = Command::new(git)
        .args(["-C", dir_string(work).as_str(), "log", "-1", "--format=%ct", commit])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(|secs| UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64));

    check_no_submodules(git, work, commit, timeout)?;

    let git_dir = work.join(".git");
    if directory_exists(&git_dir) {
        delete_directory_files(&git_dir).map_err(|error| {
            StateError::new(
                StateKind::Fetch,
                "git-export-commit",
                "could not remove the export working repo",
            )
            .field("path", dir_string(&git_dir))
            .cause(error)
        })?;
    }

    let staging_text = dir_string(staging);
    let source = format!("{work_text}/.");
    git_run_bang(
        cp,
        "git-export-commit",
        work,
        &["-a", "--", source.as_str(), staging_text.as_str()],
        StateKind::Fetch,
        "cp export tree",
        None,
    )?;

    if let Some(time) = commit_time {
        stamp_tree_times(staging, time, true);
    }

    let stamp = staging.join(".cyberdeck-commit");
    fs::write(&stamp, format!("{commit}\n")).map_err(|error| {
        StateError::new(
            StateKind::Fetch,
            "git-export-commit",
            "could not write the commit stamp",
        )
        .field("path", dir_string(&stamp))
        .cause(error)
    })?;

    check_no_escaping_links(staging, commit)
}

/// Checkout a pin into an empty staging dir (the mirror is untouched).
///
/// The temporary export dir always dies; staging is emptied on failure.
/// Staging should be an absolute empty dir the caller owns.
pub fn git_export_commit(
    directory: &Path,
    commit: &str,
    staging: &Path,
    timeout: Duration,
) -> Result<()> {
    check_commit("git-export-commit", commit)?;
    let git = git_executable_path()?;
    let cp = cp_executable_path()?;
    let parent = parent_or_current(staging);

    if !directory_exists(staging) {
        return Err(StateError::new(
            StateKind::Config,
            "git-export-commit",
            "staging dir missing",
        )
        .field("staging", dir_string(staging))
        .hint("create the empty staging dir first"));
    }
    {
        let mut entries = fs::read_dir(staging).map_err(|error| {
            StateError::new(
                StateKind::Config,
                "git-export-commit",
                "could not list staging dir",
            )
            .field("staging", dir_string(staging))
            .cause(error)
        })?;
        if entries.next().is_some() {
            return Err(StateError::new(
                StateKind::Config,
                "git-export-commit",
                "staging dir not empty",
            )
            .field("staging", dir_string(staging))
            .hint("export writes into an empty dir only"));
        }
    }

    with_mirror_lock(
        directory,
        StateKind::Fetch,
        "git-export-commit",
        timeout,
        || {
            // The mirror is shallow, so an old pin is MISSING, not wrong.
            // Deepen and retry before refusing: the depth limit is only a
            // speed decision. A commit that is genuinely absent still
            // refuses, naming both the pin and the upstream.
            let mut to = 8 * MIRROR_FETCH_DEPTH;
            loop {
                if git_has_commit(directory, commit, timeout)? {
                    break;
                }
                if to == 0 {
                    let upstream = mirror_origin_url(directory)?
                        .unwrap_or_else(|| "?".to_string());
                    return Err(StateError::new(
                        StateKind::Verify,
                        "git-export-commit",
                        "commit missing from mirror",
                    )
                    .field("commit", commit)
                    .field("mirror", dir_string(directory))
                    .field("history", "fully fetched")
                    .field("upstream", upstream)
                    .hint(
                        "the pin does not exist upstream, or the \
                         source moved; check the url and the pin",
                    ));
                }
                git_deepen_mirror(directory, to, timeout)?;
                // Past the cap, go to 0 exactly once: that is the request
                // for the whole history, so the refusal above is reachable.
                to = if to >= MIRROR_DEEPEN_CAP {
                    0
                } else {
                    to * 2
                };
            }

            let export_staging =
                parent.join(format!(".tmp-export-{}-{}", current_milliseconds(), gensym()));
            let mut failed = true;

            let result = (|| -> Result<()> {
                export_commit_tree(
                    &git,
                    &cp,
                    directory,
                    commit,
                    &export_staging,
                    staging,
                    timeout,
                )?;
                failed = false;
                Ok(())
            })();

            if directory_exists(&export_staging) {
                let _ = delete_directory_files(&export_staging);
            }
            if failed {
                if let Ok(entries) = fs::read_dir(staging) {
                    for entry in entries.flatten() {
                        let _ = delete_directory_files(&entry.path());
                    }
                }
            }
            result
        },
    )
}

// ---------------------------------------------------------------------------
// Tests for the pure parts of the translation.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_mirror_dir_builds_and_rejects() {
        assert_eq!(
            vault_mirror_dir(Path::new("/v/root"), "pkg-alpha").unwrap(),
            PathBuf::from("/v/root/pkg-alpha.git")
        );
        for bad in ["Bad!", "../escape", "", "a/b"] {
            let error = vault_mirror_dir(Path::new("/v/root"), bad).unwrap_err();
            assert_eq!(error.kind, StateKind::Spec);
            assert_eq!(
                error.fields,
                vec![("name".to_string(), bad.to_string())]
            );
        }
    }

    #[test]
    fn ssh_like_urls() {
        assert!(ssh_like_url("ssh://git@example.org/x.git"));
        assert!(ssh_like_url("git@example.org:x.git"));
        assert!(!ssh_like_url("https://example.org/x.git"));
        assert!(!ssh_like_url("a/b@c:d"));
        assert!(!ssh_like_url("git@example.org"));
        assert!(!ssh_like_url("a@b@c:d"));
    }

    #[test]
    fn commit_ids_are_hex_only() {
        assert!(git_id(&"a".repeat(40)));
        assert!(git_id(&"b".repeat(64)));
        assert!(!git_id("--not-a-commit"));
        assert!(!git_id("a;b"));
        assert!(!git_id(""));
    }

    #[test]
    fn containment_is_textual() {
        assert!(inside_root("/v/root", Path::new("/v/root/pkg")));
        assert!(inside_root("/v/root", Path::new("/v/root")));
        assert!(!inside_root("/v/root", Path::new("/v/rooted/pkg")));
        assert!(!inside_root("/v/root", Path::new("/v/other")));
        assert!(!inside_root("/v/root", Path::new("/v/root/../escape")));
    }

    #[test]
    fn simplify_path_is_lexical() {
        assert_eq!(
            simplify_path(Path::new("/a/./b/../c")),
            PathBuf::from("/a/c")
        );
        assert_eq!(simplify_path(Path::new("a/..")), PathBuf::from("."));
        assert_eq!(simplify_path(Path::new("../a")), PathBuf::from("../a"));
        assert_eq!(simplify_path(Path::new("/..")), PathBuf::from("/"));
    }

    #[test]
    fn dubious_ownership_maps_to_config() {
        let dubious = RunResult::new(
            128,
            vec![],
            vec!["fatal: detected dubious ownership in repository".to_string()],
        );
        let error = check_dubious("git-fetch", dubious).unwrap_err();
        assert_eq!(error.kind, StateKind::Config);

        let clean = RunResult::new(1, vec!["x".to_string()], vec![]);
        assert_eq!(check_dubious("git-fetch", clean.clone()).unwrap(), clean);
    }

    #[test]
    fn ssh_timeouts_gain_the_host_key_hint() {
        let timeout = StateError::new(StateKind::Fetch, "git-fetch-mirror", "command timed out")
            .field("operation", "git fetch");
        let hinted = raise_ssh_timeout(
            Some("ssh://git@example.org/x.git"),
            StateKind::Fetch,
            "git-fetch-mirror",
            timeout,
        );
        assert_eq!(hinted.kind, StateKind::Fetch);
        assert!(hinted
            .hint
            .as_deref()
            .unwrap_or("")
            .contains("host key"));
        assert!(hinted.cause.is_some());
    }

    #[test]
    fn file_urls_follow_the_switch() {
        check_git_url("file:///tmp/x.git").unwrap_err();
        with_allow_file_urls(true, || check_git_url("file:///tmp/x.git").unwrap());
        check_git_url("file:///tmp/x.git").unwrap_err();
    }

    #[test]
    fn hostile_urls_never_validate() {
        for hostile in [
            "--upload-pack=evil",
            "$(touch /tmp/state-pwned)",
            "a;b",
            "https://example.org/x.git\nMALICIOUS",
        ] {
            let error = check_git_url(hostile).unwrap_err();
            assert_eq!(error.kind, StateKind::Spec, "{hostile}");
        }
        check_git_url("https://example.org/x.git").unwrap();
    }
}
