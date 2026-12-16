// vault.rs -- the monorepo vault (D-011, D-012, docs/VAULT-SPEC.org).
// One bare repo, per-package namespaces, try-lock writers (vault-lock),
// lock-free readers. All git traffic runs through spawn-and-wait with
// cancellation and progress; no timeouts anywhere (D-015). Git children
// hold a sibling child.lock via flock so a kill -9 orphan is observable.

use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::env;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub type VaultResult<T> = Result<T, StateError>;

// ---------------------------------------------------------------------------
// Errors

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorKind {
    Spec,
    Config,
    Fetch,
    Verify,
    Build,
    Internal,
    Cancelled,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Spec => "spec",
            ErrorKind::Config => "config",
            ErrorKind::Fetch => "fetch",
            ErrorKind::Verify => "verify",
            ErrorKind::Build => "build",
            ErrorKind::Internal => "internal",
            ErrorKind::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug)]
pub struct StateError {
    pub kind: ErrorKind,
    pub op: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
    pub rule: Option<String>,
}

impl StateError {
    pub fn new(kind: ErrorKind, op: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            op: op.into(),
            message: message.into(),
            fields: Vec::new(),
            hint: None,
            rule: None,
        }
    }

    pub fn field(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((key.into(), value.into()));
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn rule(mut self, rule: impl Into<String>) -> Self {
        self.rule = Some(rule.into());
        self
    }

    /// Whether this failure is a cancellation, which is never swallowed.
    pub fn is_cancelled(&self) -> bool {
        self.kind == ErrorKind::Cancelled
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.kind.as_str(), self.op, self.message)?;
        for (key, value) in &self.fields {
            write!(f, "\n  {key}: {value}")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, "\n  hint: {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

fn state_error(
    kind: ErrorKind,
    op: impl Into<String>,
    message: impl Into<String>,
) -> StateError {
    StateError::new(kind, op, message)
}

// ---------------------------------------------------------------------------
// Public structs

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FetchProgress {
    pub phase: String,
    pub percent: Option<u64>,
    pub bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PinSource {
    Given,
    RemoteHead,
}

impl std::fmt::Display for PinSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            PinSource::Given => "given",
            PinSource::RemoteHead => "remote-head",
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultAddResult {
    pub name: String,
    pub namespace: String,
    pub pin: String,
    pub pin_source: PinSource,
    pub refs_created: Vec<String>,
    pub superseded: Vec<String>,
    pub gone_upstream: Vec<String>,
    pub warnings: Vec<String>,
    pub size_before: VaultSizeReport,
    pub size_after: VaultSizeReport,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct VaultSizeReport {
    pub bytes: u64,
    pub objects: u64,
    pub loose_refs: u64,
    pub packed_refs: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultFetchResult {
    pub name: String,
    pub namespace: String,
    pub refs_created: Vec<String>,
    pub superseded: Vec<String>,
    pub gone_upstream: Vec<String>,
    pub warnings: Vec<String>,
    pub size_before: VaultSizeReport,
    pub size_after: VaultSizeReport,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackupPushResult {
    pub name: String,
    pub ok: bool,
    pub reason: Option<String>,
    pub pushed_refs: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackupState {
    InSync,
    BackupOnly,
    LocalOnly,
    Diverged,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackupStatusEntry {
    pub name: String,
    pub r#ref: String,
    pub local: Option<String>,
    pub backup: Option<String>,
    pub state: BackupState,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RestoreResult {
    pub name: String,
    pub ok: bool,
    pub reason: Option<String>,
    pub refs_restored: Vec<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DriftKind {
    MissingNamespace,
    UnlistedNamespace,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VaultDrift {
    pub kind: DriftKind,
    pub detail: String,
}

// ---------------------------------------------------------------------------
// Options and runtime helpers

#[derive(Clone, Default)]
pub struct RunOptions {
    pub cancel: Option<CancelToken>,
    pub on_progress: Option<Arc<dyn Fn(FetchProgress) + Send + Sync>>,
}

#[derive(Clone)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

#[derive(Clone, Default)]
pub struct VaultAddOptions {
    pub pin: Option<String>,
    pub holder: Option<String>,
    pub fsck_allow: Vec<String>,
    pub run: RunOptions,
}

#[derive(Clone, Default)]
pub struct VaultFetchOptions {
    pub holder: Option<String>,
    pub fsck_allow: Vec<String>,
    pub run: RunOptions,
}

#[derive(Clone, Default)]
pub struct VaultBackupPushOptions {
    pub allow_large: bool,
    pub holder: Option<String>,
    pub run: RunOptions,
}

#[derive(Clone, Default)]
pub struct VaultRestoreOptions {
    pub holder: Option<String>,
    pub run: RunOptions,
}

#[derive(Clone, Default)]
pub struct VaultGcOptions {
    pub holder: Option<String>,
    pub run: RunOptions,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ProcessResult {
    exit: i32,
    stdout: String,
    stderr: String,
}

impl ProcessResult {
    fn stdout_lines(&self) -> Vec<String> {
        self.stdout.lines().map(str::to_string).collect()
    }

    fn stderr_lines(&self) -> Vec<String> {
        self.stderr.lines().map(str::to_string).collect()
    }
}

#[derive(Clone, Debug)]
enum GitDir {
    Default,
    None,
    Path(PathBuf),
}

// ---------------------------------------------------------------------------
// Names (D-8; namespaces are derived, never passed in)

fn package_name_valid(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    name.chars().all(|c| {
        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' || c == '.'
    })
}

pub fn vault_namespace(name: &str) -> VaultResult<String> {
    if !package_name_valid(name) {
        return Err(state_error(
            ErrorKind::Spec,
            "vault-namespace",
            "invalid package name",
        )
        .field("name", name));
    }
    Ok(format!("refs/vault/{name}"))
}

pub fn check_url_unchanged(
    name: &str,
    recorded_url: &str,
    new_url: &str,
) -> VaultResult<()> {
    if recorded_url != new_url {
        return Err(state_error(
            ErrorKind::Config,
            "check-url-unchanged",
            "package URL changed",
        )
        .field("package", name)
        .field("recorded", recorded_url)
        .field("new", new_url)
        .hint("see D-013; no replace option in v1"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Spawning git under flock (orphan-safe children)

fn dir_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn vault_cwd(vault_root: &Path) -> PathBuf {
    match vault_root.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn vault_child_lock(vault_root: &Path) -> PathBuf {
    vault_cwd(vault_root).join("child.lock")
}

fn roots_config_user() -> PathBuf {
    if let Some(home) = env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(home).join("runpm")
    } else if let Some(home) = env::var_os("HOME") {
        PathBuf::from(home).join(".config").join("runpm")
    } else {
        PathBuf::from(".config").join("runpm")
    }
}

fn vault_env(vault_root: &Path) -> Vec<(String, String)> {
    vec![
        ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        (
            "GIT_CONFIG_GLOBAL".to_string(),
            dir_string(&roots_config_user().join("state").join("gitconfig")),
        ),
        ("GIT_TERMINAL_PROMPT".to_string(), "0".to_string()),
        (
            "GIT_CEILING_DIRECTORIES".to_string(),
            dir_string(&vault_cwd(vault_root)),
        ),
    ]
}

pub const PROGRESS_RX: &str =
    r"(?i:(receiving|resolving|enumerating|counting|compressing)[^0-9%]*)([0-9]+)%";
pub const PROGRESS_BYTES_RX: &str = r"([0-9]+(?:\.[0-9]+)?) ([KMGT]iB)";

pub fn progress_bytes(line: &str) -> Option<u64> {
    let mut best: Option<(usize, u64)> = None;
    for (unit, multiplier) in [
        ("KiB", 1024_u64),
        ("MiB", 1_048_576_u64),
        ("GiB", 1_073_741_824_u64),
        ("TiB", 1_099_511_627_776_u64),
    ] {
        let Some(pos) = line.find(unit) else {
            continue;
        };
        if pos == 0 || line.as_bytes()[pos - 1] != b' ' {
            continue;
        }
        let end = pos - 1;
        let start = line[..end]
            .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
            .map(|i| i + 1)
            .unwrap_or(0);
        let number = &line[start..end];
        let Ok(value) = number.parse::<f64>() else {
            continue;
        };
        let bytes = (value * multiplier as f64).round() as u64;
        if best.map_or(true, |(best_pos, _)| pos < best_pos) {
            best = Some((pos, bytes));
        }
    }
    best.map(|(_, bytes)| bytes)
}

pub fn parse_progress_line(line: Option<&str>) -> Option<FetchProgress> {
    let line = line?;
    let lower = line.to_ascii_lowercase();
    let phases = [
        "receiving",
        "resolving",
        "enumerating",
        "counting",
        "compressing",
    ];
    let mut best: Option<(usize, &str)> = None;
    for phase in phases {
        if let Some(pos) = lower.find(phase) {
            if best.map_or(true, |(best_pos, _)| pos < best_pos) {
                best = Some((pos, phase));
            }
        }
    }
    let (pos, phase) = best?;
    let rest = &lower[pos + phase.len()..];
    let percent_pos = rest.find('%')?;
    let digits_start = rest[..percent_pos]
        .rfind(|c: char| !c.is_ascii_digit())
        .map(|i| i + 1)
        .unwrap_or(0);
    let digits = &rest[digits_start..percent_pos];
    if digits.is_empty() {
        return None;
    }
    let percent = digits.parse::<u64>().ok()?;
    Some(FetchProgress {
        phase: phase.to_string(),
        percent: Some(percent),
        bytes: progress_bytes(line),
    })
}

fn find_executable_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let path = PathBuf::from(name);
        return path.is_file().then_some(path);
    }
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn spawn_and_wait(
    exe: &Path,
    args: &[String],
    cwd: &Path,
    kind: ErrorKind,
    operation: &str,
    environment: &[(String, String)],
    cancel: Option<&CancelToken>,
    on_line: Option<&(dyn Fn(&str) + Send + Sync)>,
) -> VaultResult<ProcessResult> {
    if cancel.map_or(false, CancelToken::is_cancelled) {
        return Err(state_error(ErrorKind::Cancelled, operation, "cancelled"));
    }

    let mut command = Command::new(exe);
    command
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in environment {
        command.env(key, value);
    }

    let mut child = command.spawn().map_err(|error| {
        state_error(
            kind,
            operation,
            format!("cannot run {}: {error}", exe.display()),
        )
    })?;
    let stdout = child.stdout.take().ok_or_else(|| {
        state_error(kind, operation, "cannot capture git stdout")
    })?;
    let stderr = child.stderr.take().ok_or_else(|| {
        state_error(kind, operation, "cannot capture git stderr")
    })?;

    let mut cancelled = false;
    let (stdout, stderr, status) = thread::scope(|scope| {
        let stdout_handle = scope.spawn(move || {
            let mut reader = stdout;
            let mut text = String::new();
            let _ = reader.read_to_string(&mut text);
            text
        });
        let stderr_handle = scope.spawn(move || {
            let mut reader = stderr;
            let mut bytes = Vec::new();
            let _ = reader.read_to_end(&mut bytes);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if let Some(callback) = on_line {
                for line in text.split(|c| c == '\n' || c == '\r') {
                    if !line.is_empty() {
                        callback(line);
                    }
                }
            }
            text
        });

        let status = loop {
            if !cancelled && cancel.map_or(false, CancelToken::is_cancelled) {
                let _ = child.kill();
                cancelled = true;
            }
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) => thread::sleep(Duration::from_millis(5)),
                Err(_) => break child.wait().ok(),
            }
        };

        let stdout = stdout_handle.join().unwrap_or_default();
        let stderr = stderr_handle.join().unwrap_or_default();
        (stdout, stderr, status)
    });

    if cancelled {
        return Err(state_error(ErrorKind::Cancelled, operation, "cancelled"));
    }

    Ok(ProcessResult {
        exit: status.and_then(|status| status.code()).unwrap_or(-1),
        stdout,
        stderr,
    })
}

fn vault_git(
    vault_root: &Path,
    argv: &[String],
    op: &str,
    kind: ErrorKind,
    operation: &str,
    run: &RunOptions,
    git_dir: GitDir,
) -> VaultResult<ProcessResult> {
    let git = find_executable_path("git").ok_or_else(|| {
        state_error(ErrorKind::Config, op, "git executable not found")
            .hint("install git so the package manager can fetch")
    })?;
    let flock = find_executable_path("flock").ok_or_else(|| {
        state_error(ErrorKind::Config, op, "flock executable not found")
            .hint("install flock so vault children are orphan-safe")
    })?;

    let mut git_argv = vec![
        "-c".to_string(),
        "protocol.ext.allow=never".to_string(),
    ];
    match git_dir {
        GitDir::Default => git_argv.push(format!("--git-dir={}", dir_string(vault_root))),
        GitDir::None => {}
        GitDir::Path(path) => git_argv.push(format!("--git-dir={}", dir_string(&path))),
    }
    git_argv.extend(argv.iter().cloned());

    let mut args = Vec::with_capacity(git_argv.len() + 2);
    args.push(dir_string(&vault_child_lock(vault_root)));
    args.push(dir_string(&git));
    args.extend(git_argv);

    let progress_wrapper = run.on_progress.as_ref().map(|callback| {
        let callback = Arc::clone(callback);
        move |line: &str| {
            if let Some(progress) = parse_progress_line(Some(line)) {
                callback(progress);
            }
        }
    });
    let line_callback = progress_wrapper
        .as_ref()
        .map(|callback| callback as &(dyn Fn(&str) + Send + Sync));

    spawn_and_wait(
        &flock,
        &args,
        &vault_cwd(vault_root),
        kind,
        operation,
        &vault_env(vault_root),
        run.cancel.as_ref(),
        line_callback,
    )
}

fn raise_git_failure(
    op: &str,
    vault_root: &Path,
    command: &str,
    result: &ProcessResult,
    kind: ErrorKind,
) -> StateError {
    state_error(kind, op, "git command failed")
        .field("vault", dir_string(vault_root))
        .field("command", command)
        .field("exit-code", result.exit.to_string())
        .field("stderr", result.stderr_lines().join("\n"))
}

fn vault_git_bang(
    vault_root: &Path,
    op: &str,
    _argv: &[&str],
    result: &ProcessResult,
    kind: ErrorKind,
    command: &str,
) -> VaultResult<()> {
    if result.exit != 0 {
        return Err(raise_git_failure(op, vault_root, command, result, kind));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Reading refs

fn vault_refmap(vault_root: &Path, namespace: &str) -> VaultResult<HashMap<String, String>> {
    let result = vault_git(
        vault_root,
        &[
            "for-each-ref".to_string(),
            "--format=%(refname)%00%(objectname)".to_string(),
            "--".to_string(),
            namespace.to_string(),
        ],
        "vault-refmap",
        ErrorKind::Internal,
        "list namespace refs",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-refmap",
        &["for-each-ref"],
        &result,
        ErrorKind::Internal,
        "for-each-ref",
    )?;

    let mut refs = HashMap::new();
    for line in result.stdout_lines() {
        if !line.contains('\0') {
            continue;
        }
        let parts: Vec<&str> = line.split('\0').collect();
        if parts.len() >= 2 {
            refs.insert(parts[0].to_string(), parts[1].to_string());
        }
    }
    Ok(refs)
}

fn tips_only(refmap: &HashMap<String, String>, namespace: &str) -> HashMap<String, String> {
    let heads = format!("{namespace}/heads/");
    let tags = format!("{namespace}/tags/");
    refmap
        .iter()
        .filter(|(reference, _)| reference.starts_with(&heads) || reference.starts_with(&tags))
        .map(|(reference, sha)| (reference.clone(), sha.clone()))
        .collect()
}

// ---------------------------------------------------------------------------
// Init

pub const VAULT_INIT_CONFIG: &[(&str, &str)] = &[
    ("core.logAllRefUpdates", "always"),
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
    ("gc.reflogExpire", "never"),
    ("gc.reflogExpireUnreachable", "never"),
    ("gc.pruneExpire", "never"),
    ("transfer.fsckObjects", "true"),
    ("fetch.prune", "false"),
    ("fetch.pruneTags", "false"),
];

pub fn vault_init(vault_root: &Path, run: &RunOptions) -> VaultResult<()> {
    let parent = vault_cwd(vault_root);
    if !parent.is_dir() {
        return Err(state_error(ErrorKind::Config, "vault-init", "vault parent missing")
            .field("parent", dir_string(&parent)));
    }

    let init_args = vec![
        "init".to_string(),
        "--bare".to_string(),
        "--template=".to_string(),
        "--".to_string(),
        dir_string(vault_root),
    ];
    let result = vault_git(
        vault_root,
        &init_args,
        "vault-init",
        ErrorKind::Config,
        "init bare vault",
        run,
        GitDir::None,
    )?;
    vault_git_bang(
        vault_root,
        "vault-init",
        &["init"],
        &result,
        ErrorKind::Config,
        "init",
    )?;

    for (key, value) in VAULT_INIT_CONFIG {
        let result = vault_git(
            vault_root,
            &[
                "config".to_string(),
                (*key).to_string(),
                (*value).to_string(),
            ],
            "vault-init",
            ErrorKind::Config,
            "configure vault",
            &RunOptions::default(),
            GitDir::Default,
        )?;
        vault_git_bang(
            vault_root,
            "vault-init",
            &["config"],
            &result,
            ErrorKind::Config,
            "config",
        )?;
    }

    let remotes = vault_git(
        vault_root,
        &[
            "config".to_string(),
            "--get-regexp".to_string(),
            "^remote\\.".to_string(),
        ],
        "vault-init",
        ErrorKind::Config,
        "check no remotes",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    if remotes.exit == 0 {
        return Err(state_error(ErrorKind::Config, "vault-init", "vault has remote config")
            .field("detail", remotes.stdout_lines().join("\n"))
            .hint("no remote.* config ever; URLs live in the manifest"));
    }
    Ok(())
}

fn ensure_vault(vault_root: &Path) -> VaultResult<()> {
    let result = vault_git(
        vault_root,
        &[
            "rev-parse".to_string(),
            "--is-bare-repository".to_string(),
        ],
        "ensure-vault",
        ErrorKind::Config,
        "check vault present",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    let lines = result.stdout_lines();
    if result.exit != 0 || lines.len() != 1 || lines[0] != "true" {
        return Err(state_error(ErrorKind::Config, "ensure-vault", "vault not initialized")
            .field("vault", dir_string(vault_root))
            .hint("run vault-init first"));
    }
    Ok(())
}

fn vault_assert_child_free(vault_root: &Path) -> VaultResult<()> {
    let flock = find_executable_path("flock").ok_or_else(|| {
        state_error(ErrorKind::Config, "vault-add", "flock executable not found")
            .hint("install flock so vault children are orphan-safe")
    })?;
    let true_exe = find_executable_path("true").ok_or_else(|| {
        state_error(ErrorKind::Config, "vault-add", "true executable not found")
            .hint("install coreutils so the lock probe can run")
    })?;

    let args = vec![
        "-n".to_string(),
        dir_string(&vault_child_lock(vault_root)),
        dir_string(&true_exe),
    ];
    let result = spawn_and_wait(
        &flock,
        &args,
        &vault_cwd(vault_root),
        ErrorKind::Config,
        "probe child lock",
        &vault_env(vault_root),
        None,
        None,
    )?;
    if result.exit != 0 {
        return Err(state_error(ErrorKind::Config, "vault-add", "vault needs verify")
            .field("vault", dir_string(vault_root))
            .hint("a git child may be orphaned; wait for it or run state vault verify"));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Writing refs

fn vault_set_ref(vault_root: &Path, reference: &str, sha: &str) -> VaultResult<()> {
    let result = vault_git(
        vault_root,
        &[
            "update-ref".to_string(),
            "--".to_string(),
            reference.to_string(),
            sha.to_string(),
        ],
        "vault-set-ref",
        ErrorKind::Internal,
        "write ref",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-set-ref",
        &["update-ref"],
        &result,
        ErrorKind::Internal,
        "update-ref",
    )
}

fn vault_delete_ref(vault_root: &Path, reference: &str) -> VaultResult<()> {
    let result = vault_git(
        vault_root,
        &[
            "update-ref".to_string(),
            "-d".to_string(),
            "--".to_string(),
            reference.to_string(),
        ],
        "vault-delete-ref",
        ErrorKind::Internal,
        "delete ref",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-delete-ref",
        &["update-ref"],
        &result,
        ErrorKind::Internal,
        "update-ref -d",
    )
}

fn vault_pack_refs(vault_root: &Path) -> VaultResult<()> {
    let result = vault_git(
        vault_root,
        &["pack-refs".to_string(), "--all".to_string()],
        "vault-pack-refs",
        ErrorKind::Internal,
        "pack refs",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-pack-refs",
        &["pack-refs"],
        &result,
        ErrorKind::Internal,
        "pack-refs --all",
    )
}

// ---------------------------------------------------------------------------
// Fetch

fn vault_fetch_run(
    vault_root: &Path,
    url: &str,
    namespace: &str,
    fsck_allow: &[String],
    run: &RunOptions,
    refspecs: Option<&[String]>,
) -> VaultResult<ProcessResult> {
    let mut argv = Vec::new();
    for id in fsck_allow {
        argv.push("-c".to_string());
        argv.push(format!("fsck.{id}=ignore"));
    }
    argv.extend([
        "fetch".to_string(),
        "--progress".to_string(),
        "--no-tags".to_string(),
        "--no-write-fetch-head".to_string(),
        "--".to_string(),
        url.to_string(),
    ]);
    match refspecs {
        Some(refspecs) => argv.extend(refspecs.iter().cloned()),
        None => {
            argv.push(format!("+refs/heads/*:{namespace}/heads/*"));
            argv.push(format!("+refs/tags/*:{namespace}/tags/*"));
        }
    }

    vault_git(
        vault_root,
        &argv,
        "vault-add",
        ErrorKind::Fetch,
        "fetch namespace",
        run,
        GitDir::Default,
    )
}

fn ref_collides(a: &str, b: &str) -> bool {
    a != b
        && (b.starts_with(&format!("{a}/")) || a.starts_with(&format!("{b}/")))
}

fn short_ref(reference: &str) -> Option<String> {
    let rest = reference.strip_prefix("refs/vault/")?;
    let slash = rest.find('/')?;
    let tail = &rest[slash + 1..];
    for group in ["heads", "tags"] {
        if let Some(name) = tail.strip_prefix(&format!("{group}/")) {
            return Some(format!("{group}/{name}"));
        }
    }
    None
}

fn vault_df_collisions(
    vault_root: &Path,
    namespace: &str,
    url: &str,
    before: &HashMap<String, String>,
) -> VaultResult<Vec<String>> {
    let advertised = vault_advertised(vault_root, url).unwrap_or_default();
    let heads = format!("{namespace}/heads/");
    let tags = format!("{namespace}/tags/");
    let ours: Vec<&String> = before
        .keys()
        .filter(|reference| reference.starts_with(&heads) || reference.starts_with(&tags))
        .collect();

    let mut collisions = Vec::new();
    for reference in ours {
        if let Some(short) = short_ref(reference) {
            if advertised
                .iter()
                .any(|advertised_ref| ref_collides(&short, advertised_ref))
            {
                collisions.push(reference.to_string());
            }
        }
    }
    Ok(collisions)
}

fn vault_rescue_ref(
    vault_root: &Path,
    namespace: &str,
    reference: &str,
    sha: &str,
    delete: bool,
) -> VaultResult<(String, String)> {
    let kind = if reference.starts_with(&format!("{namespace}/heads/")) {
        "heads"
    } else if reference.starts_with(&format!("{namespace}/tags/")) {
        "tags"
    } else {
        return Err(state_error(
            ErrorKind::Internal,
            "vault-rescue-ref",
            "ref outside heads/tags",
        )
        .field("ref", reference));
    };
    let short = &reference[namespace.len() + kind.len() + 2..];
    let superseded = format!("{namespace}/superseded/{sha}/{kind}/{short}");
    vault_set_ref(vault_root, &superseded, sha)?;
    if delete {
        vault_delete_ref(vault_root, reference)?;
    }
    let warning = format!(
        "moved stale {reference} under {superseded} (ref conflict)"
    );
    Ok((superseded, warning))
}

// ---------------------------------------------------------------------------
// Add

fn vault_resolve_head(vault_root: &Path, url: &str) -> VaultResult<String> {
    let result = vault_git(
        vault_root,
        &[
            "ls-remote".to_string(),
            "--".to_string(),
            url.to_string(),
            "HEAD".to_string(),
        ],
        "vault-add",
        ErrorKind::Fetch,
        "resolve remote HEAD",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-add",
        &["ls-remote"],
        &result,
        ErrorKind::Fetch,
        "ls-remote",
    )?;

    let lines = result.stdout_lines();
    if let Some(line) = lines.first() {
        if let Some((sha, rest)) = line.split_once('\t') {
            if rest == "HEAD" && !sha.is_empty() && sha.chars().all(|c| c.is_ascii_hexdigit()) {
                return Ok(sha.to_string());
            }
        }
    }
    Err(state_error(
        ErrorKind::Fetch,
        "vault-add",
        "empty remote or unresolvable HEAD",
    )
    .field("url", url))
}

fn vault_advertised(vault_root: &Path, url: &str) -> VaultResult<Vec<String>> {
    let result = vault_git(
        vault_root,
        &[
            "ls-remote".to_string(),
            "--heads".to_string(),
            "--tags".to_string(),
            "--".to_string(),
            url.to_string(),
        ],
        "vault-add",
        ErrorKind::Fetch,
        "list upstream refs",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-add",
        &["ls-remote"],
        &result,
        ErrorKind::Fetch,
        "ls-remote",
    )?;

    let mut refs = Vec::new();
    for line in result.stdout_lines() {
        if line.ends_with("^{}") {
            continue;
        }
        let Some((_, reference)) = line.split_once('\t') else {
            continue;
        };
        let Some(reference) = reference.strip_prefix("refs/") else {
            continue;
        };
        for group in ["heads", "tags"] {
            if let Some(name) = reference.strip_prefix(&format!("{group}/")) {
                refs.push(format!("{group}/{name}"));
                break;
            }
        }
    }
    Ok(refs)
}

fn vault_assert_reachable(
    vault_root: &Path,
    namespace: &str,
    pin: &str,
    url: &str,
) -> VaultResult<()> {
    let tips = tips_only(&vault_refmap(vault_root, namespace)?, namespace);
    let mut reachable = false;
    for tip in tips.values() {
        let result = vault_git(
            vault_root,
            &[
                "merge-base".to_string(),
                "--is-ancestor".to_string(),
                "--".to_string(),
                pin.to_string(),
                tip.clone(),
            ],
            "vault-add",
            ErrorKind::Fetch,
            "check pin reachability",
            &RunOptions::default(),
            GitDir::Default,
        )?;
        if result.exit == 0 {
            reachable = true;
            break;
        }
    }
    if !reachable {
        return Err(state_error(
            ErrorKind::Fetch,
            "vault-add",
            "pin not on any branch or tag",
        )
        .field("commit", pin)
        .field("url", url)
        .hint("upstream may have rewritten history, see D-013"));
    }
    Ok(())
}

fn vault_supersede_moves(
    vault_root: &Path,
    namespace: &str,
    before: &HashMap<String, String>,
) -> VaultResult<(Vec<String>, Vec<String>)> {
    let after = tips_only(&vault_refmap(vault_root, namespace)?, namespace);
    let mut superseded = Vec::new();
    let mut warnings = Vec::new();

    for (reference, new) in &after {
        let Some(old) = before.get(reference) else {
            continue;
        };
        if old == new {
            continue;
        }
        let fast_forward = vault_git(
            vault_root,
            &[
                "merge-base".to_string(),
                "--is-ancestor".to_string(),
                "--".to_string(),
                old.clone(),
                new.clone(),
            ],
            "vault-add",
            ErrorKind::Fetch,
            "check fast-forward",
            &RunOptions::default(),
            GitDir::Default,
        )?;
        if fast_forward.exit != 0 {
            let (superseded_ref, warning) =
                vault_rescue_ref(vault_root, namespace, reference, old, false)?;
            superseded.push(superseded_ref);
            warnings.push(format!("{warning} (non-fast-forward)"));
        }
    }
    superseded.reverse();
    warnings.reverse();
    Ok((superseded, warnings))
}

fn vault_add_rollback(
    vault_root: &Path,
    namespace: &str,
    before: &HashMap<String, String>,
) -> VaultResult<()> {
    let after = vault_refmap(vault_root, namespace)?;
    for reference in after.keys() {
        if !before.contains_key(reference) {
            vault_delete_ref(vault_root, reference)?;
        }
    }
    vault_pack_refs(vault_root)
}

fn vault_fetch_with_retry(
    vault_root: &Path,
    url: &str,
    namespace: &str,
    fsck_allow: &[String],
    run: &RunOptions,
    before: &HashMap<String, String>,
    refspecs: Option<&[String]>,
) -> VaultResult<Vec<String>> {
    let result = vault_fetch_run(
        vault_root,
        url,
        namespace,
        fsck_allow,
        run,
        refspecs,
    )?;
    let mut warnings = Vec::new();
    let fetch_failed = result.exit != 0;
    let collisions = if fetch_failed {
        vault_df_collisions(vault_root, namespace, url, before)?
    } else {
        Vec::new()
    };

    if !fetch_failed {
        return Ok(warnings);
    }
    if collisions.is_empty() {
        vault_git_bang(
            vault_root,
            "vault-fetch",
            &["fetch"],
            &result,
            ErrorKind::Fetch,
            "fetch",
        )?;
        return Ok(warnings);
    }

    for reference in collisions {
        let sha = before
            .get(&reference)
            .cloned()
            .ok_or_else(|| state_error(ErrorKind::Internal, "vault-fetch", "missing old ref"))?;
        let (_, warning) = vault_rescue_ref(vault_root, namespace, &reference, &sha, true)?;
        warnings.push(warning);
    }

    let retry = vault_fetch_run(vault_root, url, namespace, fsck_allow, run, None)?;
    if retry.exit != 0 {
        vault_git_bang(
            vault_root,
            "vault-fetch",
            &["fetch"],
            &retry,
            ErrorKind::Fetch,
            "fetch",
        )?;
    }
    warnings.push("retried fetch after ref rescue".to_string());
    Ok(warnings)
}

fn vault_gone_upstream(
    vault_root: &Path,
    url: &str,
    namespace: &str,
) -> VaultResult<Vec<String>> {
    let advertised = vault_advertised(vault_root, url)?;
    let tips = tips_only(&vault_refmap(vault_root, namespace)?, namespace);
    let mut ours = Vec::new();
    for reference in tips.keys() {
        if let Some(short) = short_ref(reference) {
            ours.push(short);
        }
    }
    let mut gone: Vec<String> = ours
        .into_iter()
        .filter(|reference| !advertised.contains(reference))
        .collect();
    gone.sort();
    Ok(gone)
}

fn vault_refresh_tail(
    vault_root: &Path,
    url: &str,
    namespace: &str,
    before: &HashMap<String, String>,
) -> VaultResult<(Vec<String>, Vec<String>, Vec<String>)> {
    let (superseded, warnings) = vault_supersede_moves(vault_root, namespace, before)?;
    let gone = vault_gone_upstream(vault_root, url, namespace)?;
    vault_pack_refs(vault_root)?;
    Ok((superseded, warnings, gone))
}

#[allow(clippy::too_many_arguments)]
fn vault_add_locked(
    vault_root: &Path,
    name: &str,
    url: &str,
    namespace: &str,
    pin: Option<&str>,
    run: &RunOptions,
    fsck_allow: &[String],
) -> VaultResult<VaultAddResult> {
    vault_assert_child_free(vault_root)?;
    let size_before = vault_size(vault_root)?;
    let before = vault_refmap(vault_root, namespace)?;

    let locked = (|| -> VaultResult<(Vec<String>, Vec<String>, String)> {
        let mut warnings =
            vault_fetch_with_retry(vault_root, url, namespace, fsck_allow, run, &before, None)?;
        let pin_value = match pin {
            Some(pin) => pin.to_string(),
            None => vault_resolve_head(vault_root, url)?,
        };
        if pin.is_none() {
            vault_set_ref(
                vault_root,
                &format!("{namespace}/remote-head"),
                &pin_value,
            )?;
        }
        vault_assert_reachable(vault_root, namespace, &pin_value, url)?;
        vault_set_ref(
            vault_root,
            &format!("{namespace}/pinned/{pin_value}"),
            &pin_value,
        )?;
        let (superseded, warnings2, gone_upstream) =
            vault_refresh_tail(vault_root, url, namespace, &before)?;
        let _ = superseded;
        warnings.extend(warnings2);
        Ok((gone_upstream, warnings, pin_value))
    })();

    let (gone_upstream, warnings, pin_value) = match locked {
        Ok(value) => value,
        Err(error) => {
            let _ = vault_add_rollback(vault_root, namespace, &before);
            return Err(error);
        }
    };

    let after = vault_refmap(vault_root, namespace)?;
    let mut created: Vec<String> = after
        .keys()
        .filter(|reference| !before.contains_key(*reference))
        .cloned()
        .collect();
    created.sort();
    let superseded_prefix = format!("{namespace}/superseded/");
    let superseded: Vec<String> = created
        .iter()
        .filter(|reference| reference.starts_with(&superseded_prefix))
        .cloned()
        .collect();
    let pin_source = if pin.is_some() {
        PinSource::Given
    } else {
        PinSource::RemoteHead
    };

    Ok(VaultAddResult {
        name: name.to_string(),
        namespace: namespace.to_string(),
        pin: pin_value,
        pin_source,
        refs_created: created,
        superseded,
        gone_upstream,
        warnings,
        size_before,
        size_after: vault_size(vault_root)?,
    })
}

fn validate_fsck_id(op: &str, id: &str) -> VaultResult<()> {
    let mut chars = id.chars();
    let valid = chars
        .next()
        .map(|first| first.is_ascii_alphabetic())
        .unwrap_or(false)
        && chars.all(|c| c.is_ascii_alphanumeric());
    if !valid {
        return Err(state_error(ErrorKind::Spec, op, "bad fsck message id")
            .field("value", id));
    }
    Ok(())
}

pub const RULE_COMMIT_PINNED: &str = "commit-pinned";

fn git_id(value: &str) -> bool {
    (value.len() == 40 || value.len() == 64)
        && value.chars().all(|c| c.is_ascii_hexdigit())
}

fn commit_pinned(value: &str) -> bool {
    git_id(value)
}

fn with_op<T>(
    _kind: &str,
    _name: &str,
    _description: &str,
    _how: &str,
    _inputs: &[&str],
    body: impl FnOnce() -> VaultResult<T>,
) -> VaultResult<T> {
    body()
}

fn step(_kind: &str, _name: &str, _detail: &str) {}

pub fn vault_add(
    vault_root: &Path,
    name: &str,
    url: &str,
    options: &VaultAddOptions,
) -> VaultResult<VaultAddResult> {
    let namespace = vault_namespace(name)?;
    check_git_url(url)?;
    if let Some(pin) = &options.pin {
        if !commit_pinned(pin) {
            return Err(state_error(ErrorKind::Spec, "vault-add", "not a commit id")
                .field("value", pin.as_str())
                .rule(RULE_COMMIT_PINNED));
        }
    }
    for id in &options.fsck_allow {
        validate_fsck_id("vault-add", id)?;
    }

    vault_assert_child_free(vault_root)?;

    with_op(
        "fetch",
        name,
        "a source is being fetched and pinned into the vault",
        &match &options.pin {
            Some(pin) => format!("pin {pin}"),
            None => "no pin".to_string(),
        },
        &[url],
        || {
            step(
                "vault",
                &format!("vault-add {name}"),
                "the source must be a real git URL, checked before any spawn",
            );
            ensure_vault(vault_root)?;
            step(
                "vault",
                "ensure-vault",
                "the bare repo must exist and be usable",
            );
            call_with_vault_lock(
                vault_root,
                options.holder.as_deref().unwrap_or("interactive"),
                &format!("add {name}"),
                || {
                    step(
                        "vault",
                        "lock",
                        "no other writer may hold the vault while this runs",
                    );
                    vault_add_locked(
                        vault_root,
                        name,
                        url,
                        &namespace,
                        options.pin.as_deref(),
                        &options.run,
                        &options.fsck_allow,
                    )
                },
            )
        },
    )
}

pub fn vault_fetch_namespace(
    vault_root: &Path,
    name: &str,
    url: &str,
    options: &VaultFetchOptions,
) -> VaultResult<VaultFetchResult> {
    let namespace = vault_namespace(name)?;
    check_git_url(url)?;
    for id in &options.fsck_allow {
        validate_fsck_id("vault-fetch-namespace", id)?;
    }
    vault_assert_child_free(vault_root)?;
    ensure_vault(vault_root)?;

    call_with_vault_lock(
        vault_root,
        options.holder.as_deref().unwrap_or("interactive"),
        &format!("fetch {name}"),
        || {
            let size_before = vault_size(vault_root)?;
            let before = vault_refmap(vault_root, &namespace)?;

            let locked = (|| -> VaultResult<(Vec<String>, Vec<String>, Vec<String>)> {
                let mut fetch_warnings = vault_fetch_with_retry(
                    vault_root,
                    url,
                    &namespace,
                    &options.fsck_allow,
                    &options.run,
                    &before,
                    None,
                )?;
                let (rescue_superseded, rescue_warnings, gone_upstream) =
                    vault_refresh_tail(vault_root, url, &namespace, &before)?;
                fetch_warnings.extend(rescue_warnings);
                Ok((gone_upstream, fetch_warnings, rescue_superseded))
            })();

            let (gone_upstream, warnings, superseded) = match locked {
                Ok(value) => value,
                Err(error) => {
                    let _ = vault_add_rollback(vault_root, &namespace, &before);
                    return Err(error);
                }
            };

            let after = vault_refmap(vault_root, &namespace)?;
            let mut created: Vec<String> = after
                .keys()
                .filter(|reference| !before.contains_key(*reference))
                .cloned()
                .collect();
            created.sort();

            Ok(VaultFetchResult {
                name: name.to_string(),
                namespace: namespace.clone(),
                refs_created: created,
                superseded,
                gone_upstream,
                warnings,
                size_before,
                size_after: vault_size(vault_root)?,
            })
        },
    )
}

pub fn vault_verify(vault_root: &Path, full: bool) -> VaultResult<()> {
    ensure_vault(vault_root)?;
    let argv = if full {
        vec!["fsck".to_string(), "--full".to_string()]
    } else {
        vec!["fsck".to_string(), "--connectivity-only".to_string()]
    };
    let result = vault_git(
        vault_root,
        &argv,
        "vault-verify",
        ErrorKind::Verify,
        "verify vault",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    if result.exit != 0 {
        return Err(state_error(ErrorKind::Verify, "vault-verify", "vault fsck failed")
            .field("vault", dir_string(vault_root))
            .field("detail", result.stderr_lines().join("\n")));
    }
    Ok(())
}

pub fn vault_gc(vault_root: &Path, options: &VaultGcOptions) -> VaultResult<()> {
    vault_assert_child_free(vault_root)?;
    ensure_vault(vault_root)?;
    call_with_vault_lock(
        vault_root,
        options.holder.as_deref().unwrap_or("interactive"),
        "gc vault",
        || {
            let result = vault_git(
                vault_root,
                &[
                    "-c".to_string(),
                    "pack.threads=1".to_string(),
                    "-c".to_string(),
                    "pack.windowMemory=256m".to_string(),
                    "gc".to_string(),
                    "--quiet".to_string(),
                ],
                "vault-gc",
                ErrorKind::Build,
                "collect vault garbage",
                &options.run,
                GitDir::Default,
            )?;
            if result.exit != 0 {
                return Err(state_error(ErrorKind::Build, "vault-gc", "vault gc failed")
                    .field("vault", dir_string(vault_root))
                    .field("detail", result.stderr_lines().join("\n")));
            }
            Ok(())
        },
    )
}

pub fn vault_export_commit(
    vault_root: &Path,
    name: &str,
    pin: &str,
    staging: &Path,
    run: &RunOptions,
) -> VaultResult<()> {
    let namespace = vault_namespace(name)?;
    if !git_id(pin) {
        return Err(state_error(
            ErrorKind::Spec,
            "vault-export-commit",
            "not a commit id",
        )
        .field("value", pin));
    }
    if !staging.is_dir() {
        return Err(state_error(
            ErrorKind::Config,
            "vault-export-commit",
            "staging dir missing",
        )
        .field("staging", dir_string(staging))
        .hint("create the empty staging dir first"));
    }
    if fs::read_dir(staging)
        .map_err(|error| {
            state_error(
                ErrorKind::Config,
                "vault-export-commit",
                format!("cannot read staging dir: {error}"),
            )
            .field("staging", dir_string(staging))
        })?
        .next()
        .is_some()
    {
        return Err(state_error(
            ErrorKind::Config,
            "vault-export-commit",
            "staging dir not empty",
        )
        .field("staging", dir_string(staging))
        .hint("export writes into an empty dir only"));
    }

    ensure_vault(vault_root)?;
    let present = vault_git(
        vault_root,
        &["cat-file".to_string(), "-e".to_string(), pin.to_string()],
        "vault-export-commit",
        ErrorKind::Verify,
        "check pin present",
        run,
        GitDir::Default,
    )?;
    if present.exit != 0 {
        return Err(state_error(
            ErrorKind::Verify,
            "vault-export-commit",
            "commit missing from vault",
        )
        .field("commit", pin)
        .field("namespace", namespace));
    }

    let tar = find_executable_path("tar").ok_or_else(|| {
        state_error(
            ErrorKind::Config,
            "vault-export-commit",
            "tar executable not found",
        )
        .hint("install tar so exports can unpack archives")
    })?;
    let parent = staging.parent().unwrap_or_else(|| Path::new("."));
    static GENSYM: AtomicU64 = AtomicU64::new(0);
    let tar_staging = parent.join(format!(
        ".tmp-export-{}-{}.tar",
        std::process::id(),
        GENSYM.fetch_add(1, Ordering::Relaxed)
    ));

    let outcome = (|| -> VaultResult<()> {
        let tree_result = vault_git(
            vault_root,
            &["ls-tree".to_string(), "-r".to_string(), pin.to_string()],
            "vault-export-commit",
            ErrorKind::Fetch,
            "list export tree",
            run,
            GitDir::Default,
        )?;
        vault_git_bang(
            vault_root,
            "vault-export-commit",
            &["ls-tree"],
            &tree_result,
            ErrorKind::Fetch,
            "ls-tree",
        )?;
        for line in tree_result.stdout_lines() {
            if line.starts_with("160000 ") {
                return Err(state_error(
                    ErrorKind::Fetch,
                    "vault-export-commit",
                    "submodules refused",
                )
                .field("commit", pin));
            }
        }

        let archive_result = vault_git(
            vault_root,
            &[
                "archive".to_string(),
                "--format=tar".to_string(),
                "--output".to_string(),
                dir_string(&tar_staging),
                pin.to_string(),
            ],
            "vault-export-commit",
            ErrorKind::Fetch,
            "write export archive",
            run,
            GitDir::Default,
        )?;
        vault_git_bang(
            vault_root,
            "vault-export-commit",
            &["archive"],
            &archive_result,
            ErrorKind::Fetch,
            "archive",
        )?;

        let progress_wrapper = run.on_progress.as_ref().map(|callback| {
            let callback = Arc::clone(callback);
            move |line: &str| {
                if let Some(progress) = parse_progress_line(Some(line)) {
                    callback(progress);
                }
            }
        });
        let line_callback = progress_wrapper
            .as_ref()
            .map(|callback| callback as &(dyn Fn(&str) + Send + Sync));
        let untar = spawn_and_wait(
            &tar,
            &[
                "-x".to_string(),
                "-f".to_string(),
                dir_string(&tar_staging),
                "-C".to_string(),
                dir_string(staging),
            ],
            parent,
            ErrorKind::Fetch,
            "unpack export tree",
            &vault_env(vault_root),
            run.cancel.as_ref(),
            line_callback,
        )?;
        if untar.exit != 0 {
            return Err(state_error(
                ErrorKind::Fetch,
                "vault-export-commit",
                "unpack failed",
            )
            .field("staging", dir_string(staging)));
        }
        Ok(())
    })();

    if tar_staging.exists() {
        let _ = fs::remove_file(&tar_staging);
    }
    if outcome.is_err() {
        if let Ok(entries) = fs::read_dir(staging) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let _ = fs::remove_dir_all(&path);
                } else {
                    let _ = fs::remove_file(&path);
                }
            }
        }
    }
    outcome
}

pub fn vault_list(vault_root: &Path) -> VaultResult<Vec<String>> {
    ensure_vault(vault_root)?;
    let result = vault_git(
        vault_root,
        &[
            "for-each-ref".to_string(),
            "--format=%(refname)".to_string(),
        ],
        "vault-list",
        ErrorKind::Internal,
        "list namespaces",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-list",
        &["for-each-ref"],
        &result,
        ErrorKind::Internal,
        "for-each-ref",
    )?;

    let mut names = BTreeSet::new();
    for line in result.stdout_lines() {
        if let Some(rest) = line.strip_prefix("refs/vault/") {
            if let Some(slash) = rest.find('/') {
                names.insert(rest[..slash].to_string());
            }
        }
    }
    Ok(names.into_iter().collect())
}

pub fn vault_size(vault_root: &Path) -> VaultResult<VaultSizeReport> {
    ensure_vault(vault_root)?;
    let result = vault_git(
        vault_root,
        &["count-objects".to_string(), "-v".to_string()],
        "vault-size",
        ErrorKind::Internal,
        "count objects",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-size",
        &["count-objects"],
        &result,
        ErrorKind::Internal,
        "count-objects -v",
    )?;

    let mut values: HashMap<String, u64> = HashMap::new();
    for line in result.stdout_lines() {
        let Some((key, value)) = line.split_once(": ") else {
            continue;
        };
        if let Ok(value) = value.parse::<u64>() {
            values.insert(key.to_string(), value);
        }
    }
    let get = |key: &str| values.get(key).copied().unwrap_or(0);

    let refs = vault_refmap(vault_root, "refs/vault")?;
    let packed_file = Path::new(&dir_string(vault_root)).join("packed-refs");
    let packed = if packed_file.is_file() {
        fs::read_to_string(&packed_file)
            .unwrap_or_default()
            .lines()
            .filter(|line| {
                let mut parts = line.split_whitespace();
                let Some(sha) = parts.next() else {
                    return false;
                };
                let Some(reference) = parts.next() else {
                    return false;
                };
                !sha.is_empty()
                    && sha.chars().all(|c| c.is_ascii_hexdigit())
                    && reference.starts_with("refs/vault/")
            })
            .count() as u64
    } else {
        0
    };
    let total = refs.len() as u64;

    Ok(VaultSizeReport {
        bytes: (get("size") + get("size-pack")) * 1024,
        objects: get("count") + get("in-pack"),
        loose_refs: total.saturating_sub(packed),
        packed_refs: packed,
    })
}

// ---------------------------------------------------------------------------
// Backup, restore, status (one namespace per call, resumable)

fn vault_large_blobs(vault_root: &Path, namespace: &str) -> VaultResult<Vec<String>> {
    let tips = vault_tip_shas(vault_root, namespace)?;
    let revs = if tips.is_empty() {
        None
    } else {
        Some(vault_rev_objects(vault_root, &tips)?)
    };

    let batch = vault_git(
        vault_root,
        &[
            "cat-file".to_string(),
            "--batch-check".to_string(),
            "--batch-all-objects".to_string(),
        ],
        "vault-large-blobs",
        ErrorKind::Internal,
        "size all objects",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-large-blobs",
        &["cat-file"],
        &batch,
        ErrorKind::Internal,
        "cat-file",
    )?;

    let reachable: HashSet<String> = match &revs {
        None => HashSet::new(),
        Some(revs) => revs
            .stdout_lines()
            .into_iter()
            .filter_map(|line| {
                let sha = line.split_whitespace().next()?;
                let after = &line[sha.len()..];
                (sha.len() == 40
                    && sha.chars().all(|c| c.is_ascii_hexdigit())
                    && (after.is_empty() || after.starts_with(' ')))
                .then(|| sha.to_string())
            })
            .collect(),
    };

    let mut big = Vec::new();
    for line in batch.stdout_lines() {
        if let Some(sha) = vault_big_line(&line, &reachable) {
            big.push(sha);
        }
    }
    Ok(big)
}

fn vault_tip_shas(vault_root: &Path, namespace: &str) -> VaultResult<Vec<String>> {
    let result = vault_git(
        vault_root,
        &[
            "for-each-ref".to_string(),
            "--format=%(objectname)".to_string(),
            "--".to_string(),
            namespace.to_string(),
        ],
        "vault-large-blobs",
        ErrorKind::Internal,
        "list namespace tips",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-large-blobs",
        &["for-each-ref"],
        &result,
        ErrorKind::Internal,
        "for-each-ref",
    )?;
    Ok(result.stdout_lines())
}

fn vault_rev_objects(
    vault_root: &Path,
    tips: &[String],
) -> VaultResult<ProcessResult> {
    if tips.is_empty() {
        return Err(state_error(
            ErrorKind::Internal,
            "vault-large-blobs",
            "no tips to rev-list",
        ));
    }
    let mut argv = vec!["rev-list".to_string(), "--objects".to_string()];
    argv.extend(tips.iter().cloned());
    let result = vault_git(
        vault_root,
        &argv,
        "vault-large-blobs",
        ErrorKind::Internal,
        "list namespace objects",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-large-blobs",
        &["rev-list"],
        &result,
        ErrorKind::Internal,
        "rev-list",
    )?;
    Ok(result)
}

fn vault_big_line(line: &str, reachable: &HashSet<String>) -> Option<String> {
    let mut parts = line.split_whitespace();
    let sha = parts.next()?;
    if parts.next()? != "blob" {
        return None;
    }
    let size = parts.next()?.parse::<u64>().ok()?;
    if size > 100_000_000
        && sha.chars().all(|c| c.is_ascii_hexdigit())
        && reachable.contains(sha)
    {
        Some(sha.to_string())
    } else {
        None
    }
}

pub fn vault_backup_push(
    vault_root: &Path,
    name: &str,
    remote_url: &str,
    options: &VaultBackupPushOptions,
) -> VaultResult<BackupPushResult> {
    let namespace = vault_namespace(name)?;
    check_git_url(remote_url)?;
    ensure_vault(vault_root)?;
    let big = vault_large_blobs(vault_root, &namespace)?;
    if !big.is_empty() && !options.allow_large {
        return Err(state_error(
            ErrorKind::Config,
            "vault-backup-push",
            "namespace holds large blobs",
        )
        .field("name", name)
        .field("blobs", big.join(" "))
        .hint("re-run with allow-large = true and record it in the manifest"));
    }

    vault_assert_child_free(vault_root)?;
    call_with_vault_lock(
        vault_root,
        options.holder.as_deref().unwrap_or("interactive"),
        &format!("backup {name}"),
        || {
            let existing = vault_refmap(vault_root, &namespace)?;
            let group_here = |group: &str| {
                let prefix = format!("{namespace}{group}/");
                existing.keys().any(|reference| reference.starts_with(&prefix))
            };

            let mut specs = Vec::new();
            if group_here("/heads") {
                specs.push(format!("+{namespace}/heads/*:{namespace}/heads/*"));
            }
            if group_here("/tags") {
                specs.push(format!("+{namespace}/tags/*:{namespace}/tags/*"));
            }
            if group_here("/pinned") {
                specs.push(format!("{namespace}/pinned/*:{namespace}/pinned/*"));
            }
            if group_here("/superseded") {
                specs.push(format!(
                    "{namespace}/superseded/*:{namespace}/superseded/*"
                ));
            }

            let mut argv = vec![
                "push".to_string(),
                "--progress".to_string(),
                "--".to_string(),
                remote_url.to_string(),
            ];
            argv.extend(specs.iter().cloned());
            let result = vault_git(
                vault_root,
                &argv,
                "vault-backup-push",
                ErrorKind::Fetch,
                "push namespace backup",
                &options.run,
                GitDir::Default,
            )?;
            if result.exit != 0 {
                return Err(state_error(
                    ErrorKind::Fetch,
                    "vault-backup-push",
                    "backup push failed",
                )
                .field("name", name)
                .field("detail", result.stderr_lines().join("\n")));
            }
            Ok(BackupPushResult {
                name: name.to_string(),
                ok: true,
                reason: None,
                pushed_refs: specs,
            })
        },
    )
}

pub fn vault_backup_status(
    vault_root: &Path,
    name: &str,
    remote_url: &str,
) -> VaultResult<Vec<BackupStatusEntry>> {
    let namespace = vault_namespace(name)?;
    check_git_url(remote_url)?;
    ensure_vault(vault_root)?;
    let local = vault_refmap(vault_root, &namespace)?;

    let result = vault_git(
        vault_root,
        &[
            "ls-remote".to_string(),
            "--".to_string(),
            remote_url.to_string(),
            format!("{namespace}/*"),
        ],
        "vault-backup-status",
        ErrorKind::Fetch,
        "list backup refs",
        &RunOptions::default(),
        GitDir::Default,
    )?;
    vault_git_bang(
        vault_root,
        "vault-backup-status",
        &["ls-remote"],
        &result,
        ErrorKind::Fetch,
        "ls-remote",
    )?;

    let mut remote = HashMap::new();
    for line in result.stdout_lines() {
        if line.ends_with("^{}") || !line.contains("\trefs/vault/") {
            continue;
        }
        let Some((sha, reference)) = line.split_once('\t') else {
            continue;
        };
        if sha.chars().all(|c| c.is_ascii_hexdigit()) {
            remote.insert(reference.to_string(), sha.to_string());
        }
    }

    let names: BTreeSet<String> = local
        .keys()
        .chain(remote.keys())
        .cloned()
        .collect();
    let mut entries = Vec::new();
    for reference in names {
        let local_sha = local.get(&reference).cloned();
        let backup_sha = remote.get(&reference).cloned();
        let state = if local_sha == backup_sha {
            BackupState::InSync
        } else if local_sha.is_none() {
            BackupState::BackupOnly
        } else if backup_sha.is_none() {
            BackupState::LocalOnly
        } else {
            BackupState::Diverged
        };
        entries.push(BackupStatusEntry {
            name: name.to_string(),
            r#ref: reference,
            local: local_sha,
            backup: backup_sha,
            state,
        });
    }
    Ok(entries)
}

pub fn vault_restore(
    vault_root: &Path,
    name: &str,
    backup_url: &str,
    options: &VaultRestoreOptions,
) -> VaultResult<RestoreResult> {
    let namespace = vault_namespace(name)?;
    check_git_url(backup_url)?;
    vault_assert_child_free(vault_root)?;
    ensure_vault(vault_root)?;

    call_with_vault_lock(
        vault_root,
        options.holder.as_deref().unwrap_or("interactive"),
        &format!("restore {name}"),
        || {
            let before = vault_refmap(vault_root, &namespace)?;
            let restored = (|| -> VaultResult<Vec<String>> {
                let specs = vec![
                    format!("+{namespace}/heads/*:{namespace}/heads/*"),
                    format!("+{namespace}/tags/*:{namespace}/tags/*"),
                    format!("{namespace}/pinned/*:{namespace}/pinned/*"),
                    format!("{namespace}/superseded/*:{namespace}/superseded/*"),
                ];
                let _warnings = vault_fetch_with_retry(
                    vault_root,
                    backup_url,
                    &namespace,
                    &[],
                    &options.run,
                    &before,
                    Some(&specs),
                )?;
                let (_superseded, _warnings2, _gone) =
                    vault_refresh_tail(vault_root, backup_url, &namespace, &before)?;
                let after = vault_refmap(vault_root, &namespace)?;
                let mut created: Vec<String> = after
                    .keys()
                    .filter(|reference| !before.contains_key(*reference))
                    .cloned()
                    .collect();
                created.sort();
                Ok(created)
            })();

            match restored {
                Ok(refs_restored) => Ok(RestoreResult {
                    name: name.to_string(),
                    ok: true,
                    reason: None,
                    refs_restored,
                }),
                Err(error) => {
                    let _ = vault_add_rollback(vault_root, &namespace, &before);
                    Err(error)
                }
            }
        },
    )
}

pub fn vault_status(
    vault_root: &Path,
    inventory_names: &[String],
) -> VaultResult<Vec<VaultDrift>> {
    ensure_vault(vault_root)?;
    let names = vault_list(vault_root)?;
    let name_set: HashSet<&String> = names.iter().collect();
    let inventory_set: HashSet<&String> = inventory_names.iter().collect();

    let mut drift = Vec::new();
    for name in inventory_names {
        if !name_set.contains(name) {
            drift.push(VaultDrift {
                kind: DriftKind::MissingNamespace,
                detail: format!("{name} has inventory but no refs"),
            });
        }
    }
    for name in &names {
        if !inventory_set.contains(name) {
            drift.push(VaultDrift {
                kind: DriftKind::UnlistedNamespace,
                detail: format!("{name} has refs but no inventory"),
            });
        }
    }
    Ok(drift)
}

// ---------------------------------------------------------------------------
// Process-wide helpers

thread_local! {
    static ALLOW_FILE_URLS: Cell<bool> = const { Cell::new(false) };
}

pub fn with_allow_file_urls<T>(allow: bool, body: impl FnOnce() -> T) -> T {
    ALLOW_FILE_URLS.with(|cell| {
        let previous = cell.replace(allow);
        let result = body();
        cell.set(previous);
        result
    })
}

pub fn check_git_url(url: &str) -> VaultResult<()> {
    let allow_file = ALLOW_FILE_URLS.with(Cell::get);
    let valid = if url.starts_with("file://") {
        allow_file
    } else if let Some((scheme, _)) = url.split_once("://") {
        matches!(scheme, "https" | "http" | "ssh" | "git")
    } else {
        url.split_once('@')
            .and_then(|(_, rest)| rest.split_once(':'))
            .map(|(host, path)| !host.is_empty() && !path.is_empty())
            .unwrap_or(false)
    };
    if !valid {
        return Err(state_error(
            ErrorKind::Spec,
            "check-git-url",
            "rejected git URL",
        )
        .field("url", url));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Try-lock writers

struct VaultLockGuard {
    path: PathBuf,
}

impl Drop for VaultLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn call_with_vault_lock<T>(
    vault_root: &Path,
    holder: &str,
    reason: &str,
    body: impl FnOnce() -> VaultResult<T>,
) -> VaultResult<T> {
    let lock_path = vault_root.join("vault.lock");
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock_path)
    {
        Ok(mut file) => {
            let _ = writeln!(file, "{holder}");
            let _guard = VaultLockGuard { path: lock_path };
            body()
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let current = fs::read_to_string(&lock_path)
                .unwrap_or_default()
                .trim()
                .to_string();
            Err(state_error(
                ErrorKind::Config,
                "call-with-vault-lock",
                format!("vault is locked for {reason}"),
            )
            .field("holder", current)
            .field("requested-by", holder))
        }
        Err(error) => Err(state_error(
            ErrorKind::Config,
            "call-with-vault-lock",
            format!("cannot create vault lock: {error}"),
        )
        .field("vault", dir_string(vault_root))),
    }
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = StateKind::from(error.kind.as_str());
        let fields = error.fields.clone();
        let hint = error.hint.clone();
        let message = error.to_string();
        ExnFailState::new(message, kind, fields, hint, Some(Box::new(error)))
    }
}
