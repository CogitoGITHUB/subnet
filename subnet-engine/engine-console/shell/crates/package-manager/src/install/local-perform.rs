//! local_perform.rs -- the real-effects backend: interprets plans inside a prefix.
//! Every install path resolves inside the prefix (F-7); file writes are
//! atomic (F-3); removes are idempotent (F-6). Stops at first failure.
//! Fetch establishes sources (clone/fetch plus pin); extract materializes
//! a previously pinned commit using the commit context. Run steps and
//! staging live wherever the plan says; only install paths are confined.

use std::env;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::build::build_executor::keep_modified_time;
use crate::store::local_source_pin::local_source_folder_is_skipped;

// ---------------------------------------------------------------------------
// Constants supplied by neighbouring policy/store modules

#[allow(non_upper_case_globals)]
pub const rule_path_escape: &str = "path-escape";
#[allow(non_upper_case_globals)]
pub const rule_symlink_target: &str = "symlink-target";

const STORE_INCOMPLETE_MARKER: &str = ".runpm-incomplete";
static ATOMIC_WRITE_COUNTER: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// Errors

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
    Install,
    Build,
    Internal,
}

#[derive(Debug, Clone)]
pub struct StateError {
    pub kind: ErrorKind,
    pub operation: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
    pub rule: Option<&'static str>,
    pub cause: Option<String>,
}

impl StateError {
    fn new(kind: ErrorKind, operation: &'static str, message: impl Into<String>) -> Self {
        StateError {
            kind,
            operation,
            message: message.into(),
            fields: Vec::new(),
            hint: None,
            rule: None,
            cause: None,
        }
    }

    fn with_cause(mut self, cause: impl Into<String>) -> Self {
        self.cause = Some(cause.into());
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.operation, self.message)?;
        if !self.fields.is_empty() {
            let fields = self
                .fields
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect::<Vec<_>>()
                .join(", ");
            write!(f, " [{fields}]")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        if let Some(rule) = self.rule {
            write!(f, " (rule: {rule})")?;
        }
        if let Some(cause) = &self.cause {
            write!(f, ": {cause}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

impl From<io::Error> for StateError {
    fn from(error: io::Error) -> Self {
        let message = error.to_string();
        StateError {
            kind: ErrorKind::Install,
            operation: "local-perform!",
            message: message.clone(),
            fields: Vec::new(),
            hint: None,
            rule: None,
            cause: Some(message),
        }
    }
}

enum LocalError {
    Io(io::Error),
    State(StateError),
}

impl From<io::Error> for LocalError {
    fn from(error: io::Error) -> Self {
        LocalError::Io(error)
    }
}

impl From<StateError> for LocalError {
    fn from(error: StateError) -> Self {
        LocalError::State(error)
    }
}

fn field(key: &str, value: impl ToString) -> (String, String) {
    (key.to_string(), value.to_string())
}

fn raise_state_error<T>(
    kind: ErrorKind,
    operation: &'static str,
    message: impl Into<String>,
    fields: Vec<(String, String)>,
    hint: Option<String>,
    rule: Option<&'static str>,
) -> Result<T, StateError> {
    Err(StateError {
        kind,
        operation,
        message: message.into(),
        fields,
        hint,
        rule,
        cause: None,
    })
}

// ---------------------------------------------------------------------------
// Plan and action data

#[derive(Debug, Clone)]
pub struct FetchAction {
    pub dest: PathBuf,
    pub url: String,
    pub commit: String,
}

#[derive(Debug, Clone)]
pub struct ExtractAction {
    pub dest: PathBuf,
    pub src: PathBuf,
}

#[derive(Debug, Clone)]
pub struct RunStepAction {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct InstallFileAction {
    pub dest: PathBuf,
    pub src: PathBuf,
    pub mode: u32,
}

#[derive(Debug, Clone)]
pub struct WriteFileAction {
    pub path: PathBuf,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct SymlinkAction {
    pub link: PathBuf,
    pub target: String,
}

#[derive(Debug, Clone)]
pub struct RemovePathAction {
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ExportAction {
    pub dest: PathBuf,
    pub package: String,
    pub pin: String,
}

#[derive(Debug, Clone)]
pub struct CheckAction {
    pub argv: Vec<String>,
    pub cwd: PathBuf,
}

#[derive(Debug, Clone)]
pub struct MarkIncompleteAction {
    pub dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ClearIncompleteAction {
    pub dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct SetCurrentAction {
    pub target: PathBuf,
    pub link: PathBuf,
}

#[derive(Debug, Clone)]
pub enum Action {
    Fetch(FetchAction),
    Extract(ExtractAction),
    RunStep(RunStepAction),
    InstallFile(InstallFileAction),
    WriteFile(WriteFileAction),
    Symlink(SymlinkAction),
    RemovePath(RemovePathAction),
    Export(ExportAction),
    Check(CheckAction),
    MarkIncomplete(MarkIncompleteAction),
    ClearIncomplete(ClearIncompleteAction),
    SetCurrent(SetCurrentAction),
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub actions: Vec<Action>,
}

// ---------------------------------------------------------------------------
// Confinement and error shaping

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn simplify_path(path: &Path) -> PathBuf {
    let mut rooted = false;
    let mut parts: Vec<std::ffi::OsString> = Vec::new();

    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                parts.push(prefix.as_os_str().to_os_string());
            }
            Component::RootDir => rooted = true,
            Component::CurDir => {}
            Component::ParentDir => {
                let can_pop = parts
                    .last()
                    .map(|part| part.as_os_str() != std::ffi::OsStr::new(".."))
                    .unwrap_or(false);
                if can_pop {
                    parts.pop();
                } else if !rooted {
                    parts.push(std::ffi::OsString::from(".."));
                }
            }
            Component::Normal(name) => parts.push(name.to_os_string()),
        }
    }

    let mut result = PathBuf::new();
    if rooted {
        result.push(Path::new("/"));
    }
    for part in parts {
        result.push(part);
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

// path-string -> path, absolute simplified (relative resolves at cwd)
fn absolute_path(path: &Path) -> io::Result<PathBuf> {
    let complete = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()?.join(path)
    };
    Ok(simplify_path(&complete))
}

fn path_contained(prefix: &str, absolute: &str) -> bool {
    Path::new(absolute).starts_with(Path::new(prefix))
}

fn symlink_target_ok(prefix: &str, resolved: &str, exists: bool) -> bool {
    exists && path_contained(prefix, resolved)
}

// path-string string path-string -> path, inside prefix or config error
fn confine(prefix: &Path, what: &str, path: &Path) -> Result<PathBuf, StateError> {
    let prefix_path = absolute_path(prefix)?;
    let absolute = absolute_path(path)?;
    let prefix_text = path_text(&prefix_path);
    let absolute_text = path_text(&absolute);

    if path_contained(&prefix_text, &absolute_text) {
        Ok(absolute)
    } else {
        raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "path escapes the prefix",
            vec![
                field("field", what),
                field("path", absolute_text),
                field("prefix", prefix_text),
            ],
            None,
            Some(rule_path_escape),
        )
    }
}

// string (listof pair) (-> any) -> any, raw faults become install errors
fn with_install_errors<T, F>(what: &str, fields: Vec<(String, String)>, thunk: F) -> Result<T, StateError>
where
    F: FnOnce() -> Result<T, LocalError>,
{
    match thunk() {
        Ok(value) => Ok(value),
        Err(LocalError::Io(error)) => {
            let cause = error.to_string();
            Err(StateError {
                kind: ErrorKind::Install,
                operation: "local-perform!",
                message: what.to_string(),
                fields,
                hint: None,
                rule: None,
                cause: Some(cause),
            })
        }
        Err(LocalError::State(error)) => Err(error),
    }
}

// (or/c path-string #f) action -> path-string, prefix or config error
fn need_prefix<'a, A>(prefix: Option<&'a Path>, _action: &A) -> Result<&'a Path, StateError> {
    match prefix {
        Some(prefix) => Ok(prefix),
        None => raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "prefix not configured",
            Vec::new(),
            Some("pass #:prefix for install actions".to_string()),
            None,
        ),
    }
}

// ---------------------------------------------------------------------------
// Path helpers

fn file_exists(path: &Path) -> bool {
    fs::metadata(path).map(|metadata| metadata.is_file()).unwrap_or(false)
}

fn directory_exists(path: &Path) -> bool {
    fs::metadata(path)
        .map(|metadata| metadata.is_dir())
        .unwrap_or(false)
}

fn link_exists(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
}

fn nonempty_parent(path: &Path) -> Option<&Path> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
}

fn resolve_fully(path: &Path) -> Option<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir().ok()?.join(path)
    };

    if let Ok(resolved) = fs::canonicalize(&absolute) {
        return Some(resolved);
    }

    let mut current = absolute;
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();

    loop {
        match fs::canonicalize(&current) {
            Ok(mut resolved) => {
                for part in suffix.iter().rev() {
                    resolved.push(part);
                }
                return Some(resolved);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let name = current.file_name()?.to_os_string();
                suffix.push(name);
                current = current.parent()?.to_path_buf();
            }
            Err(_) => return None,
        }
    }
}

// ---------------------------------------------------------------------------
// Subprocess helpers

fn executable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(metadata) => {
            metadata.is_file() && (metadata.permissions().mode() & 0o111) != 0
        }
        Err(_) => false,
    }
}

fn find_executable_path(program: &str) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.is_absolute() || program.contains('/') {
        return executable_file(path).then(|| path.to_path_buf());
    }

    let search_path = env::var_os("PATH")?;
    for directory in env::split_paths(&search_path) {
        let candidate = directory.join(program);
        if executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

struct RunResult {
    exit: i32,
    stderr_lines: Vec<String>,
}

fn spawn_and_wait(
    executable: &Path,
    arguments: &[String],
    cwd: &Path,
    kind: ErrorKind,
    operation: &str,
) -> Result<RunResult, StateError> {
    let mut child = Command::new(executable)
        .args(arguments)
        .current_dir(cwd)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            StateError::new(
                kind,
                "local-perform!",
                format!("cannot start {operation}: {error}"),
            )
            .with_cause(error.to_string())
        })?;

    let mut stderr_text = String::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_string(&mut stderr_text);
    }

    let status = child.wait().map_err(|error| {
        StateError::new(
            kind,
            "local-perform!",
            format!("cannot wait for {operation}: {error}"),
        )
        .with_cause(error.to_string())
    })?;

    Ok(RunResult {
        exit: status.code().unwrap_or(-1),
        stderr_lines: stderr_text.lines().map(str::to_string).collect(),
    })
}

fn run_git(arguments: Vec<std::ffi::OsString>, what: &str) -> Result<Output, StateError> {
    let command_text = arguments
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");

    let output = Command::new("git")
        .args(&arguments)
        .output()
        .map_err(|error| {
            StateError::new(ErrorKind::Build, "local-perform!", format!("git failed: {error}"))
                .with_cause(error.to_string())
        })?;

    if output.status.success() {
        Ok(output)
    } else {
        raise_state_error(
            ErrorKind::Build,
            "local-perform!",
            what,
            vec![
                field("command", command_text),
                field("exit-code", output.status.code().unwrap_or(-1)),
                field(
                    "stderr",
                    String::from_utf8_lossy(&output.stderr).trim().to_string(),
                ),
            ],
            None,
            None,
        )
    }
}

// ---------------------------------------------------------------------------
// Source actions (vault paths ride in the plan as data, A-3)

fn git_fetch_mirror(mirror: &Path) -> Result<(), StateError> {
    run_git(
        vec![
            "-C".into(),
            mirror.as_os_str().to_os_string(),
            "fetch".into(),
            "--prune".into(),
            "--tags".into(),
            "origin".into(),
        ],
        "git fetch failed",
    )?;
    Ok(())
}

fn git_clone_mirror(url: &str, destination: &Path) -> Result<(), StateError> {
    run_git(
        vec![
            "clone".into(),
            "--mirror".into(),
            url.into(),
            destination.as_os_str().to_os_string(),
        ],
        "git clone failed",
    )?;
    Ok(())
}

fn git_pin_commit(mirror: &Path, commit: &str) -> Result<(), StateError> {
    let commit_object = format!("{commit}^{{commit}}");
    run_git(
        vec![
            "-C".into(),
            mirror.as_os_str().to_os_string(),
            "cat-file".into(),
            "-e".into(),
            commit_object.into(),
        ],
        "git pin failed",
    )?;
    run_git(
        vec![
            "-C".into(),
            mirror.as_os_str().to_os_string(),
            "update-ref".into(),
            "refs/runpm/pinned".into(),
            commit.into(),
        ],
        "git pin failed",
    )?;
    Ok(())
}

fn git_archive_extract(
    repository: &Path,
    treeish: &str,
    paths: &[&str],
    destination: &Path,
    strip_components: bool,
) -> Result<(), StateError> {
    fs::create_dir_all(destination)?;

    let mut archive_command = Command::new("git");
    archive_command
        .arg("-C")
        .arg(repository)
        .args(["archive", "--format=tar", treeish]);
    if !paths.is_empty() {
        archive_command.arg("--");
        for path in paths {
            archive_command.arg(path);
        }
    }

    let archive_output = archive_command.output().map_err(|error| {
        StateError::new(
            ErrorKind::Install,
            "local-perform!",
            format!("cannot start git archive: {error}"),
        )
        .with_cause(error.to_string())
    })?;

    if !archive_output.status.success() {
        return raise_state_error(
            ErrorKind::Install,
            "local-perform!",
            "git archive failed",
            vec![
                field(
                    "command",
                    format!("git -C {} archive {}", path_text(repository), treeish),
                ),
                field("exit-code", archive_output.status.code().unwrap_or(-1)),
                field(
                    "stderr",
                    String::from_utf8_lossy(&archive_output.stderr)
                        .trim()
                        .to_string(),
                ),
            ],
            None,
            None,
        );
    }

    let mut tar_command = Command::new("tar");
    tar_command.arg("-x").arg("-C").arg(destination);
    if strip_components {
        tar_command.arg("--strip-components=1");
    }
    tar_command
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::piped());

    let mut tar = tar_command.spawn().map_err(|error| {
        StateError::new(
            ErrorKind::Install,
            "local-perform!",
            format!("cannot start tar: {error}"),
        )
        .with_cause(error.to_string())
    })?;

    if let Some(mut stdin) = tar.stdin.take() {
        stdin.write_all(&archive_output.stdout)?;
    }

    let tar_output = tar.wait_with_output()?;
    if !tar_output.status.success() {
        return raise_state_error(
            ErrorKind::Install,
            "local-perform!",
            "tar extraction failed",
            vec![
                field("destination", path_text(destination)),
                field("exit-code", tar_output.status.code().unwrap_or(-1)),
                field(
                    "stderr",
                    String::from_utf8_lossy(&tar_output.stderr)
                        .trim()
                        .to_string(),
                ),
            ],
            None,
            None,
        );
    }

    Ok(())
}

fn git_export_commit(source: &Path, commit: &str, staging: &Path) -> Result<(), StateError> {
    git_archive_extract(source, commit, &[], staging, false)
}

fn vault_export_commit(
    vault_git: &Path,
    package: &str,
    pin: &str,
    destination: &Path,
) -> Result<(), StateError> {
    git_archive_extract(vault_git, pin, &[package], destination, true)
}

// fetch-action -> void, clone-or-fetch the mirror plus pin (F-2, D-012)
fn perform_fetch(action: &FetchAction) -> Result<(), StateError> {
    let mirror = &action.dest;

    if fs::symlink_metadata(mirror).is_ok() {
        git_fetch_mirror(mirror)?;
    } else {
        if let Some(parent) = nonempty_parent(mirror) {
            if !directory_exists(parent) {
                fs::create_dir_all(parent)?;
            }
        }
        git_clone_mirror(&action.url, mirror)?;
    }

    git_pin_commit(mirror, &action.commit)
}

// extract-action (or/c string #f) -> void, pin plus export to staging
fn perform_extract(action: &ExtractAction, commit: Option<&str>) -> Result<(), StateError> {
    let commit = match commit {
        Some(commit) => commit,
        None => {
            return raise_state_error(
                ErrorKind::Config,
                "local-perform!",
                "extract needs a pin",
                vec![field("action", "extract")],
                Some("pass #:commit from the lockfile pin".to_string()),
                None,
            )
        }
    };

    let staging = &action.dest;
    if !directory_exists(staging) {
        with_install_errors(
            "cannot prepare staging",
            vec![field("staging", path_text(staging))],
            || {
                fs::create_dir_all(staging)?;
                Ok(())
            },
        )?;
    }

    git_export_commit(&action.src, commit, staging)
}

fn link_persist_target(argv: &[String], cwd: &Path) -> Result<(), StateError> {
    let cwd_text = path_text(cwd);

    let mut work_match: Option<usize> = None;
    for (index, _) in cwd_text.match_indices("/work/") {
        let rest = &cwd_text[index + 6..];
        if !rest.is_empty() && !rest.starts_with('/') {
            work_match = Some(index);
        }
    }

    let Some(work_index) = work_match else {
        return Ok(());
    };

    let work_root = &cwd_text[..work_index];
    let work_name = cwd_text[work_index + 6..]
        .split('/')
        .next()
        .unwrap_or_default();

    if !directory_exists(cwd) {
        return Ok(());
    }

    let mut index = 0;
    while index + 1 < argv.len() {
        if argv[index] == "--target-dir" {
            let relative = &argv[index + 1];
            let relative_path = Path::new(relative.as_str());
            if !relative.is_empty() && relative_path.is_relative() {
                let destination = Path::new(work_root)
                    .join("cache")
                    .join(work_name)
                    .join(relative_path);
                let link = cwd.join(relative_path);

                fs::create_dir_all(&destination)?;
                if let Some(parent) = nonempty_parent(&link) {
                    fs::create_dir_all(parent)?;
                }

                if link_exists(&link) {
                    fs::remove_file(&link)?;
                }

                if directory_exists(&link) && !link_exists(&link) {
                    fs::remove_dir_all(&link)?;
                }

                if !directory_exists(&link) && !file_exists(&link) {
                    symlink(&destination, &link)?;
                }
            }
        }
        index += 1;
    }

    Ok(())
}

// run-step-action -> void, exact argv through the runner (F-2, E-8)
fn perform_run_step(action: &RunStepAction) -> Result<(), StateError> {
    let argv = &action.argv;
    if argv.is_empty() {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "step has no command",
            vec![field("step", &action.name)],
            None,
            None,
        );
    }

    link_persist_target(argv, &action.cwd)?;

    let Some(executable) = find_executable_path(&argv[0]) else {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "step executable not found",
            vec![field("exe", &argv[0]), field("step", &action.name)],
            None,
            None,
        );
    };

    if !directory_exists(&action.cwd) {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "step directory missing",
            vec![
                field("step", &action.name),
                field("directory", path_text(&action.cwd)),
            ],
            None,
            None,
        );
    }

    let result = spawn_and_wait(
        &executable,
        &argv[1..],
        &action.cwd,
        ErrorKind::Build,
        &action.name,
    )?;

    if result.exit != 0 {
        return raise_state_error(
            ErrorKind::Build,
            "local-perform!",
            "step failed",
            vec![
                field("step", &action.name),
                field("command", argv.join(" ")),
                field("directory", path_text(&action.cwd)),
                field("exit-code", result.exit.to_string()),
                field("stderr", result.stderr_lines.join("\n")),
            ],
            None,
            None,
        );
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Install actions (all paths confined; F-7, F-10)

// install-file-action path-string -> void, confined copy plus mode
fn perform_install_file(action: &InstallFileAction, prefix: &Path) -> Result<(), StateError> {
    let destination = confine(prefix, "dest", &action.dest)?;
    let source = &action.src;

    with_install_errors(
        "install copy failed",
        vec![
            field("src", path_text(source)),
            field("dest", path_text(&destination)),
        ],
        || {
            let parent = nonempty_parent(&destination).unwrap_or(Path::new("."));
            if !directory_exists(parent) {
                fs::create_dir_all(parent)?;
            }

            if link_exists(&destination) {
                fs::remove_file(&destination)?;
            }
            if file_exists(&destination) {
                fs::remove_file(&destination)?;
            }

            if directory_exists(source) {
                copy_local_folder(source, &destination)?;
            } else {
                fs::copy(source, &destination)?;
            }

            fs::set_permissions(&destination, fs::Permissions::from_mode(action.mode))?;
            Ok(())
        },
    )?;

    Ok(())
}

fn call_with_atomic_output_file<F>(destination: &Path, write: F) -> io::Result<()>
where
    F: FnOnce(&mut File, &Path) -> io::Result<()>,
{
    let parent = nonempty_parent(destination).unwrap_or(Path::new("."));
    let name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let sequence = ATOMIC_WRITE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".{name}.tmp-{}-{sequence}", std::process::id()));

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;

    let result = write(&mut file, &temporary)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all());
    drop(file);

    match result {
        Ok(()) => fs::rename(&temporary, destination),
        Err(error) => {
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

// write-file-action path-string -> void, confined atomic write (F-3)
fn perform_write_file(action: &WriteFileAction, prefix: &Path) -> Result<(), StateError> {
    let destination = confine(prefix, "path", &action.path)?;

    with_install_errors(
        "install write failed",
        vec![field("path", path_text(&destination))],
        || {
            let parent = nonempty_parent(&destination).unwrap_or(Path::new("."));
            if !directory_exists(parent) {
                fs::create_dir_all(parent)?;
            }

            call_with_atomic_output_file(&destination, |output, _temporary| {
                output.write_all(action.content.as_bytes())
            })?;

            Ok(())
        },
    )?;

    Ok(())
}

// symlink-action path-string -> void, confined link, resolved inside
fn perform_symlink(action: &SymlinkAction, prefix: &Path) -> Result<(), StateError> {
    let link = confine(prefix, "link", &action.link)?;
    let raw_target = &action.target;
    let link_directory = nonempty_parent(&link).unwrap_or(Path::new("."));

    let absolute_target = if raw_target.starts_with('/') {
        PathBuf::from(raw_target.as_str())
    } else {
        link_directory.join(raw_target)
    };

    let prefix_text = path_text(&absolute_path(prefix)?);
    let resolved = resolve_fully(&absolute_target);

    let target_ok = resolved
        .as_ref()
        .map(|resolved| {
            symlink_target_ok(
                &prefix_text,
                &path_text(resolved),
                file_exists(resolved) || directory_exists(resolved),
            )
        })
        .unwrap_or(false);

    let Some(resolved) = resolved else {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "symlink loop detected",
            vec![field("link", path_text(&link))],
            None,
            Some(rule_symlink_target),
        );
    };

    if !file_exists(&resolved) && !directory_exists(&resolved) {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "dangling symlink",
            vec![
                field("link", path_text(&link)),
                field("target", raw_target),
            ],
            None,
            Some(rule_symlink_target),
        );
    }

    if !target_ok {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "symlink escapes the prefix",
            vec![
                field("link", path_text(&link)),
                field("target", raw_target),
            ],
            None,
            None,
        );
    }

    with_install_errors(
        "install symlink failed",
        vec![
            field("link", path_text(&link)),
            field("target", raw_target),
        ],
        || {
            if link_exists(&link) {
                fs::remove_file(&link)?;
            } else if file_exists(&link) || directory_exists(&link) {
                raise_state_error::<()>(
                    ErrorKind::Config,
                    "local-perform!",
                    "link path occupied",
                    vec![field("link", path_text(&link))],
                    None,
                    None,
                )?;
            }

            symlink(raw_target, &link)?;
            Ok(())
        },
    )?;

    Ok(())
}

// remove-path-action path-string -> void, confined idempotent remove
fn perform_remove_path(action: &RemovePathAction, prefix: &Path) -> Result<(), StateError> {
    let target = confine(prefix, "path", &action.path)?;
    let prefix_text = path_text(&absolute_path(prefix)?);

    if path_text(&target) == prefix_text {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "refuses the prefix itself",
            vec![field("path", path_text(&target))],
            None,
            None,
        );
    }

    with_install_errors(
        "install remove failed",
        vec![field("path", path_text(&target))],
        || {
            match fs::symlink_metadata(&target) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        fs::remove_file(&target)?;
                    } else {
                        fs::remove_dir_all(&target)?;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            Ok(())
        },
    )?;

    Ok(())
}

// ---------------------------------------------------------------------------
// E-11 actions (state shaping plus check; all reused, none silent)

// export-action (or/c path-string #f) -> void, vault pin to staging.
fn perform_export(action: &ExportAction, vault: Option<&Path>) -> Result<(), StateError> {
    if let Some(vault) = vault {
        let vault_text = path_text(vault);
        if let Some(local) = vault_text.strip_prefix("local:") {
            return copy_local_folder(Path::new(local), &action.dest);
        }
    }

    perform_vault_export(action, vault)
}

fn copy_local_folder(source_folder: &Path, destination: &Path) -> Result<(), StateError> {
    fn io_here(what: &str, path: &Path, error: std::io::Error) -> StateError {
        StateError {
            kind: ErrorKind::Install,
            operation: "local-perform!",
            message: format!("{} {}", what, path.display()),
            fields: vec![field("path", path.display())],
            hint: None,
            rule: None,
            cause: Some(error.to_string()),
        }
    }

    fn walk(from: &Path, to: &Path) -> Result<(), StateError> {
        fs::create_dir_all(to).map_err(|e| io_here("cannot create", to, e))?;

        let entries = fs::read_dir(from).map_err(|e| io_here("cannot list", from, e))?;
        for entry in entries {
            let entry = entry.map_err(|e| io_here("cannot list", from, e))?;
            let name = entry.file_name();
            let source_path = from.join(&name);
            let target_path = to.join(&name);
            let name_text = name.to_string_lossy();

            if local_source_folder_is_skipped(name_text.as_ref()) {
                continue;
            }

            let metadata = fs::symlink_metadata(&source_path)
                .map_err(|e| io_here("cannot stat", &source_path, e))?;
            if metadata.file_type().is_symlink() {
                let resolved = resolve_fully(&source_path).unwrap_or_else(|| source_path.clone());
                symlink(&resolved, &target_path)
                    .map_err(|e| io_here("cannot link", &target_path, e))?;
            } else if metadata.is_dir() {
                walk(&source_path, &target_path)?;
            } else if metadata.is_file() {
                if fs::symlink_metadata(&target_path).is_ok() {
                    fs::remove_file(&target_path)
                        .map_err(|e| io_here("cannot remove", &target_path, e))?;
                }
                fs::copy(&source_path, &target_path)
                    .map_err(|e| io_here("cannot copy", &source_path, e))?;
                keep_modified_time(&source_path, &target_path);
            }
        }
        keep_modified_time(from, to);

        Ok(())
    }

    walk(source_folder, destination)
}

fn perform_vault_export(action: &ExportAction, vault: Option<&Path>) -> Result<(), StateError> {
    let Some(vault_git) = vault else {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "export needs a vault",
            vec![field("action", "export")],
            Some("pass #:vault holding vault.git".to_string()),
            None,
        );
    };

    vault_export_commit(vault_git, &action.package, &action.pin, &action.dest)
}

// check-action -> void, exact argv in cwd, exit 0 required.
fn perform_check(action: &CheckAction) -> Result<(), StateError> {
    let argv = &action.argv;
    if argv.is_empty() {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "check has no command",
            vec![field("step", "check")],
            None,
            None,
        );
    }

    let cwd = &action.cwd;
    let executable_text = &argv[0];

    let executable = if executable_text.contains('/') {
        let path = if Path::new(executable_text.as_str()).is_absolute() {
            PathBuf::from(executable_text)
        } else {
            cwd.join(executable_text)
        };
        if file_exists(&path) {
            path
        } else {
            return raise_state_error(
                ErrorKind::Config,
                "local-perform!",
                "check executable not found",
                vec![
                    field("exe", executable_text),
                    field("step", "check"),
                ],
                None,
                None,
            );
        }
    } else {
        match find_executable_path(executable_text) {
            Some(path) => path,
            None => {
                return raise_state_error(
                    ErrorKind::Config,
                    "local-perform!",
                    "check executable not found",
                    vec![
                        field("exe", executable_text),
                        field("step", "check"),
                    ],
                    None,
                    None,
                )
            }
        }
    };

    if !directory_exists(cwd) {
        return raise_state_error(
            ErrorKind::Config,
            "local-perform!",
            "check directory missing",
            vec![
                field("step", "check"),
                field("directory", path_text(cwd)),
            ],
            None,
            None,
        );
    }

    let result = spawn_and_wait(
        &executable,
        &argv[1..],
        cwd,
        ErrorKind::Build,
        "check",
    )?;

    if result.exit != 0 {
        return raise_state_error(
            ErrorKind::Build,
            "local-perform!",
            "check failed",
            vec![
                field("step", "check"),
                field("command", argv.join(" ")),
                field("directory", path_text(cwd)),
                field("exit-code", result.exit.to_string()),
                field("stderr", result.stderr_lines.join("\n")),
            ],
            None,
            None,
        );
    }

    Ok(())
}

fn mark_store_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join(STORE_INCOMPLETE_MARKER), b"incomplete\n")
}

fn clear_store_marker(dir: &Path) -> io::Result<()> {
    match fs::remove_file(dir.join(STORE_INCOMPLETE_MARKER)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn swap_link(target: &Path, link: &Path) -> io::Result<()> {
    let parent = nonempty_parent(link).unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;

    let name = link
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "link".to_string());
    let temporary = parent.join(format!(
        ".{name}.tmp-{}-{}",
        std::process::id(),
        ATOMIC_WRITE_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));

    match fs::symlink_metadata(&temporary) {
        Ok(metadata) => {
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                fs::remove_dir_all(&temporary)?;
            } else {
                fs::remove_file(&temporary)?;
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    symlink(target, &temporary)?;

    if let Ok(metadata) = fs::symlink_metadata(link) {
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            fs::remove_dir_all(link)?;
        }
    }

    fs::rename(&temporary, link)
}

// mark-incomplete-action -> void, the marker appears (store owns it)
fn perform_mark(action: &MarkIncompleteAction) -> Result<(), StateError> {
    with_install_errors(
        "cannot mark incomplete",
        vec![field("dir", path_text(&action.dir))],
        || {
            mark_store_dir(&action.dir)?;
            Ok(())
        },
    )?;
    Ok(())
}

// clear-incomplete-action -> void, the marker goes (store owns it)
fn perform_clear(action: &ClearIncompleteAction) -> Result<(), StateError> {
    with_install_errors(
        "cannot clear incomplete",
        vec![field("dir", path_text(&action.dir))],
        || {
            clear_store_marker(&action.dir)?;
            Ok(())
        },
    )?;
    Ok(())
}

// set-current-action -> void, atomic flip (store owns it)
fn perform_set_current(action: &SetCurrentAction) -> Result<(), StateError> {
    with_install_errors(
        "cannot flip current",
        vec![
            field("target", path_text(&action.target)),
            field("link", path_text(&action.link)),
        ],
        || {
            swap_link(&action.target, &action.link)?;
            Ok(())
        },
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Entry point (A-3: the executor is a dumb interpreter)

// action (or/c path-string #f) (or/c string #f) (or/c path-string #f)
// -> void; vault answers export-action, commit answers extract-action
pub fn perform_action(
    action: &Action,
    prefix: Option<&Path>,
    commit: Option<&str>,
    vault: Option<&Path>,
) -> Result<(), StateError> {
    match action {
        Action::Fetch(action) => perform_fetch(action),
        Action::Export(action) => perform_export(action, vault),
        Action::Check(action) => perform_check(action),
        Action::MarkIncomplete(action) => perform_mark(action),
        Action::ClearIncomplete(action) => perform_clear(action),
        Action::SetCurrent(action) => perform_set_current(action),
        Action::Extract(action) => perform_extract(action, commit),
        Action::RunStep(action) => perform_run_step(action),
        Action::InstallFile(action) => {
            perform_install_file(action, need_prefix(prefix, action)?)
        }
        Action::WriteFile(action) => perform_write_file(action, need_prefix(prefix, action)?),
        Action::Symlink(action) => perform_symlink(action, need_prefix(prefix, action)?),
        Action::RemovePath(action) => {
            perform_remove_path(action, need_prefix(prefix, action)?)
        }
    }
}

fn as_text<P: AsRef<Path>>(value: P) -> String {
    path_text(value.as_ref())
}

fn with_op<T, F>(
    _op: &str,
    _subject: &str,
    _description: &str,
    _how: Option<String>,
    _inputs: Vec<String>,
    thunk: F,
) -> Result<T, StateError>
where
    F: FnOnce() -> Result<T, StateError>,
{
    thunk()
}

fn step(_op: &str, _label: &str, _description: &str) {}

// plan -> void, interprets every action in order (stops at failure)
pub fn local_perform(
    plan: &Plan,
    prefix: Option<&Path>,
    commit: Option<&str>,
    vault: Option<&Path>,
) -> Result<(), StateError> {
    let subject = match prefix {
        Some(prefix) => as_text(prefix),
        None => "(no prefix)".to_string(),
    };
    let how = match commit {
        Some(commit) => format!("commit {commit}"),
        None => "no commit given".to_string(),
    };
    let inputs = vec![plan.actions.len().to_string()];

    with_op(
        "install",
        &subject,
        "the plan's actions are performed against this machine",
        Some(how),
        inputs,
        || {
            for action in &plan.actions {
                step(
                    "install",
                    &format!("action {action:?}"),
                    "the next action of the plan, performed for real",
                );
                perform_action(action, prefix, commit, vault)?;
            }
            Ok(())
        },
    )
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = match error.kind {
            ErrorKind::Config => StateKind::Config,
            ErrorKind::Install => StateKind::Install,
            ErrorKind::Build => StateKind::Build,
            ErrorKind::Internal => StateKind::Internal,
        };
        let fields = error.fields.clone();
        let hint = error.hint.clone();
        let message = error.to_string();
        ExnFailState::new(message, kind, fields, hint, Some(Box::new(error)))
    }
}

impl From<&crate::spec::plan_actions::Action> for Action {
    fn from(action: &crate::spec::plan_actions::Action) -> Self {
        use crate::spec::plan_actions::Action as PlanAction;
        match action {
            PlanAction::Fetch(a) => Action::Fetch(FetchAction {
                dest: PathBuf::from(&a.dest),
                url: a.url.clone(),
                commit: a.commit.clone(),
            }),
            PlanAction::Extract(a) => Action::Extract(ExtractAction {
                dest: PathBuf::from(&a.dest),
                src: PathBuf::from(&a.src),
            }),
            PlanAction::RunStep(a) => Action::RunStep(RunStepAction {
                argv: a.argv.clone(),
                cwd: PathBuf::from(&a.cwd),
                name: a.name.clone(),
            }),
            PlanAction::InstallFile(a) => Action::InstallFile(InstallFileAction {
                dest: PathBuf::from(&a.dest),
                src: PathBuf::from(&a.src),
                mode: a.mode,
            }),
            PlanAction::WriteFile(a) => Action::WriteFile(WriteFileAction {
                path: PathBuf::from(&a.path),
                content: a.content.clone(),
            }),
            PlanAction::Symlink(a) => Action::Symlink(SymlinkAction {
                link: PathBuf::from(&a.link),
                target: a.target.clone(),
            }),
            PlanAction::RemovePath(a) => Action::RemovePath(RemovePathAction {
                path: PathBuf::from(&a.path),
            }),
            PlanAction::Export(a) => Action::Export(ExportAction {
                dest: PathBuf::from(&a.dest),
                package: a.package.clone(),
                pin: a.pin.clone(),
            }),
            PlanAction::Check(a) => Action::Check(CheckAction {
                argv: a.argv.clone(),
                cwd: PathBuf::from(&a.cwd),
            }),
            PlanAction::MarkIncomplete(a) => Action::MarkIncomplete(MarkIncompleteAction {
                dir: PathBuf::from(&a.dir),
            }),
            PlanAction::ClearIncomplete(a) => Action::ClearIncomplete(ClearIncompleteAction {
                dir: PathBuf::from(&a.dir),
            }),
            PlanAction::SetCurrent(a) => Action::SetCurrent(SetCurrentAction {
                target: PathBuf::from(&a.target),
                link: PathBuf::from(&a.link),
            }),
        }
    }
}
