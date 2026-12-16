//! spawn.rs -- create and start the child: the prelude that validates the
//! working directory BEFORE anything exists, the wrapper script, the fifo, and
//! the wrapped process call. It must not wait, collect output, or kill.
//!
//! This is the piece that decides whether a child ever runs at all. Every
//! refusal here happens BEFORE a temp dir, a fifo or a process exists, so a bad
//! request is reported instead of becoming a parent that waits for a child that
//! was never going to speak.

use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

/// Operation name attached to every error raised while spawning.
const SPAWN_AND_WAIT: &str = "spawn-and-wait";

// ---------------------------------------------------------------------------
// Errors

/// The kind of a launcher state error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateKind {
    Internal,
    Config,
    Other(String),
}

impl fmt::Display for StateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StateKind::Internal => f.write_str("internal"),
            StateKind::Config => f.write_str("config"),
            StateKind::Other(name) => f.write_str(name),
        }
    }
}

/// An error reported to the launcher's state channel.
#[derive(Debug)]
pub struct StateError {
    pub kind: StateKind,
    pub operation: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
    pub cause: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl StateError {
    pub fn with_field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((name.into(), value.into()));
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn with_cause(
        mut self,
        cause: impl std::error::Error + Send + Sync + 'static,
    ) -> Self {
        self.cause = Some(Box::new(cause));
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}: {}", self.kind, self.operation, self.message)?;
        for (name, value) in &self.fields {
            write!(f, " {name}={value}")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_ref()
            .map(|cause| cause.as_ref() as &(dyn std::error::Error + 'static))
    }
}

/// Build a [`StateError`]; callers return it as `Err` from fallible functions.
pub fn raise_state_error(
    kind: StateKind,
    operation: impl Into<String>,
    message: impl Into<String>,
) -> StateError {
    StateError {
        kind,
        operation: operation.into(),
        message: message.into(),
        fields: Vec::new(),
        hint: None,
        cause: None,
    }
}

// ---------------------------------------------------------------------------
// Environment (S-6): fixed allowlist, everything else dropped.

/// Fixed variable names passed to every child.
const FIXED_ENV_NAMES: &[&str] = &[
    "PATH",
    "HOME",
    "LANG",
    "SSH_AUTH_SOCK",
    "http_proxy",
    "https_proxy",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "no_proxy",
    "NO_PROXY",
];

/// Whether `name` is a portable environment variable name.
fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Validate caller-supplied environment variable names; bad names are our bug.
fn check_env_names(extras: &[(String, String)]) -> Result<(), StateError> {
    for (name, _) in extras {
        if !valid_env_name(name) {
            return Err(raise_state_error(
                StateKind::Internal,
                SPAWN_AND_WAIT,
                "invalid environment variable name",
            )
            .with_field("name", name.clone()));
        }
    }
    Ok(())
}

/// Render `NAME=value` assignments for the allowlisted environment.
pub fn env_assignments(extras: &[(String, String)]) -> Vec<String> {
    let mut table: BTreeMap<String, String> = BTreeMap::new();
    for name in FIXED_ENV_NAMES {
        if let Ok(value) = env::var(name) {
            table.insert((*name).to_string(), value);
        }
    }
    for (name, value) in extras {
        table.insert(name.clone(), value.clone());
    }
    table
        .into_iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect()
}

// ---------------------------------------------------------------------------
// Spawning with whole-tree kill on cancel.
//
// Process groups are unavailable under proot, so children launch via setsid
// (own process group) and die via pkill -g on cancel. Building the environment
// for a child also misbehaves under this proot, so the allowlist is enforced
// with env -i instead. Values passed here are visible in ps output; never pass
// secrets via the environment.
//
// The wrapper opens the status fifo FIRST (as its first act), traps TERM/INT
// into a KILLED line, runs the command, and always ends with an EXIT line
// carrying the command's own code. Spawn failure is reported synchronously
// with the cause attached.

/// Find an executable helper on `PATH`, or fail with kind `config`.
fn find_helper(name: &str) -> Result<PathBuf, StateError> {
    let path = env::var_os("PATH").unwrap_or_default();
    for dir in env::split_paths(&path) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Ok(candidate);
        }
    }
    Err(raise_state_error(
        StateKind::Config,
        SPAWN_AND_WAIT,
        "helper executable missing",
    )
    .with_field("helper", name))
}

/// Whether `path` exists, is a regular file and carries an execute bit.
fn is_executable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(metadata) => metadata.is_file() && metadata.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// The wrapper all children run under. Its argv carries the fifo path, the
/// executable and its arguments, so no shell quoting is ever needed.
///
/// The single write end is opened first and closed last: a reader can neither
/// strand in open (a writer is guaranteed) nor see early EOF (the writer
/// outlives every read). Fifo reads with zero writers return EOF at once, so
/// this ordering is load-bearing, not incidental.
pub const STATUS_SCRIPT: &str = r#"fifo="$1"; shift; exe="$1"; shift; exec 3>"$fifo" || exit 99; trap 'echo "KILLED:$?" >&3' TERM INT; "$exe" "$@"; st=$?; echo "EXIT:$st" >&3"#;

/// Render argv as text, with every path shown as its string form.
pub fn command_text(exe: &Path, argv: &[String]) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(argv.len() + 1);
    parts.push(exe.to_string_lossy().into_owned());
    parts.extend(argv.iter().cloned());
    parts.join(" ")
}

/// Everything needed to start a wrapped child.
#[derive(Debug)]
pub struct SpawnPrelude {
    pub setsid: PathBuf,
    pub pkill: PathBuf,
    pub env: PathBuf,
    pub sh: PathBuf,
    pub exe_string: String,
    pub temp_dir: PathBuf,
    pub status_path: PathBuf,
}

/// Validate a spawn request and prepare its helper paths, temp dir and fifo.
///
/// Nothing is created and no process is started until every check passed.
pub fn spawn_prelude(
    exe: &Path,
    _argv: &[String],
    cwd: &Path,
    _kind: StateKind,
    operation: &str,
    extras: &[(String, String)],
) -> Result<SpawnPrelude, StateError> {
    check_env_names(extras)?;
    let setsid_exe = find_helper("setsid")?;
    let pkill_exe = find_helper("pkill")?;
    let env_exe = find_helper("env")?;
    let sh_exe = find_helper("sh")?;
    if !exe.exists() {
        return Err(raise_state_error(
            StateKind::Config,
            SPAWN_AND_WAIT,
            "executable not found",
        )
        .with_field("exe", exe.to_string_lossy()));
    }
    // A cwd that is not an existing directory is refused HERE, before the temp
    // dir and the fifo are created and before anything is spawned.
    //
    // It used to reach the process call, which chdirs the CHILD. The child died
    // in chdir before the wrapper's first act, so the wrapper never ran
    // `exec 3>"$fifo"` and never became a writer. The reader -- the only thing
    // that ever wakes the wait -- then blocked inside open() on the fifo's read
    // end, for ever, silently: opening a fifo read end waits for a writer that
    // is not coming, and that is a BLOCK, not an error, so no handler could
    // ever have caught it. A valid pid was handed back for that child anyway,
    // so the claim that a spawn failure is reported synchronously was false in
    // this case.
    if !cwd.is_dir() {
        return Err(raise_state_error(
            StateKind::Config,
            SPAWN_AND_WAIT,
            "cwd is not an existing directory",
        )
        .with_field("cwd", cwd.to_string_lossy())
        .with_field("operation", operation)
        .with_hint(
            "the child is chdir'd there before it runs, so create the directory \
             first, or pass one that already exists",
        ));
    }
    let exe_string = exe.to_string_lossy().into_owned();
    // Atomic exclusive create: uniqueness never comes from a clock.
    let temp_dir = make_temporary_directory("state-run")?;
    let status_path = temp_dir.join("status.fifo");
    make_status_fifo(&find_helper("mkfifo")?, &status_path, operation)?;
    Ok(SpawnPrelude {
        setsid: setsid_exe,
        pkill: pkill_exe,
        env: env_exe,
        sh: sh_exe,
        exe_string,
        temp_dir,
        status_path,
    })
}

/// A started child together with its piped standard streams.
pub struct Spawned {
    pub process: Child,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

/// Start the wrapped child; any failure is reported as kind `config`.
pub fn spawn_wrapped(
    status_path: &Path,
    setsid_exe: &Path,
    env_exe: &Path,
    sh_exe: &Path,
    exe_string: &str,
    argv: &[String],
    extras: &[(String, String)],
    cwd: &Path,
    operation: &str,
) -> Result<Spawned, StateError> {
    let mut command = Command::new(setsid_exe);
    command.current_dir(cwd);
    command.arg(env_exe).arg("-i");
    for assignment in env_assignments(extras) {
        command.arg(assignment);
    }
    command
        .arg(sh_exe)
        .arg("-c")
        .arg(STATUS_SCRIPT)
        .arg("sh")
        .arg(status_path)
        .arg(exe_string);
    command.args(argv);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut process = command.spawn().map_err(|cause| {
        raise_state_error(StateKind::Config, SPAWN_AND_WAIT, "spawn failed")
            .with_field("operation", operation)
            .with_field("command", command_text(Path::new(exe_string), argv))
            .with_cause(cause)
    })?;

    let stdin = process.stdin.take();
    let stdout = process.stdout.take();
    let stderr = process.stderr.take();
    Ok(Spawned {
        process,
        stdin,
        stdout,
        stderr,
    })
}

// ---------------------------------------------------------------------------
// Filesystem helpers

/// Create a fresh directory under the system temp dir, retrying on collisions.
fn make_temporary_directory(template: &str) -> Result<PathBuf, StateError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let base = env::temp_dir();
    let pid = std::process::id();
    loop {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!("{template}{pid}-{n}"));
        match fs::create_dir(&dir) {
            Ok(()) => {
                let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
                return Ok(dir);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(cause) => {
                return Err(raise_state_error(
                    StateKind::Internal,
                    SPAWN_AND_WAIT,
                    "cannot create temporary directory",
                )
                .with_field("dir", dir.to_string_lossy())
                .with_cause(cause));
            }
        }
    }
}

/// Create the status fifo with the `mkfifo` helper.
fn make_status_fifo(
    mkfifo: &Path,
    status_path: &Path,
    operation: &str,
) -> Result<(), StateError> {
    match Command::new(mkfifo).arg(status_path).status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(raise_state_error(
            StateKind::Config,
            SPAWN_AND_WAIT,
            format!("cannot create status fifo: mkfifo exited with {status}"),
        )
        .with_field("path", status_path.to_string_lossy())
        .with_field("operation", operation)),
        Err(cause) => Err(raise_state_error(
            StateKind::Config,
            SPAWN_AND_WAIT,
            "cannot create status fifo",
        )
        .with_field("path", status_path.to_string_lossy())
        .with_field("operation", operation)
        .with_cause(cause)),
    }
}
