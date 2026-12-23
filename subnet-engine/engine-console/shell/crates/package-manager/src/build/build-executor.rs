//! build-executor -- the step EXECUTOR protocol: one word from the
//! closed vocabulary runs one step; the plural runs a recipe in order
//! and stops at the first failure; the host-tool preflight runs before
//! the first step. This is the one module in `build/` that SPAWNS: the
//! build-systems modules hand it an exe, argv and cwd, and [`spawn_build`]
//! runs them through the run machinery with kind `build` errors. Copy is
//! native and returns unit.

use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

// ---------------------------------------------------------------------------
// Errors. The executor raises state errors of two kinds: `config` when a
// step cannot start (missing tool, executable, directory or an escaping
// path) and `build` when the step ran and failed.

/// The kind of a state error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The step could not start; nothing was built.
    Config,
    /// The step started and failed.
    Build,
}

impl ErrorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorKind::Config => "config",
            ErrorKind::Build => "build",
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A structured state error: its kind, the function that raised it, a
/// human message and named fields (exe, step, directory, exit code...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: ErrorKind,
    pub function: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

impl StateError {
    /// The value of a named field, if it is present.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error in {}: {}", self.kind, self.function, self.message)?;
        for (name, value) in &self.fields {
            write!(f, "\n  {}: {}", name, value)?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// The executor's result type.
pub type StateResult<T> = Result<T, StateError>;

/// Build the error a raise would carry. Callers return it with `Err`.
pub fn raise_state_error(
    kind: ErrorKind,
    function: &'static str,
    message: impl Into<String>,
    fields: Vec<(&str, String)>,
) -> StateError {
    StateError {
        kind,
        function,
        message: message.into(),
        fields: fields
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
    }
}

/// Whether this is a `build` error.
pub fn build_error(error: &StateError) -> bool {
    error.kind == ErrorKind::Build
}

/// Whether this is a `config` error.
pub fn config_error(error: &StateError) -> bool {
    error.kind == ErrorKind::Config
}

// ---------------------------------------------------------------------------
// Build steps and their arguments.

/// One argument of a build step: a plain string, a keyword, or a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepArg {
    Str(String),
    Keyword(String),
    List(Vec<StepArg>),
}

impl StepArg {
    pub fn str(value: impl Into<String>) -> Self {
        StepArg::Str(value.into())
    }

    pub fn keyword(value: &str) -> Self {
        if value.starts_with("#:") {
            StepArg::Keyword(value.to_string())
        } else {
            StepArg::Keyword(format!("#:{}", value))
        }
    }

    pub fn list(items: Vec<StepArg>) -> Self {
        StepArg::List(items)
    }

    /// A list of plain strings, the common shape of `#:targets`,
    /// `#:args` and `#:argv`.
    pub fn strings(items: &[&str]) -> Self {
        StepArg::List(items.iter().map(|item| StepArg::str(*item)).collect())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            StepArg::Str(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_keyword(&self) -> Option<&str> {
        match self {
            StepArg::Keyword(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[StepArg]> {
        match self {
            StepArg::List(items) => Some(items),
            _ => None,
        }
    }
}

impl fmt::Display for StepArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StepArg::Str(value) => f.write_str(value),
            StepArg::Keyword(value) => f.write_str(value),
            StepArg::List(items) => {
                write!(f, "(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        write!(f, " ")?;
                    }
                    write!(f, "{}", item)?;
                }
                write!(f, ")")
            }
        }
    }
}

/// A named step with its argument list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildStep {
    pub name: String,
    pub args: Vec<StepArg>,
}

impl BuildStep {
    pub fn new(name: impl Into<String>, args: Vec<StepArg>) -> Self {
        BuildStep {
            name: name.into(),
            args,
        }
    }
}

pub fn build_step(name: &str, args: Vec<StepArg>) -> BuildStep {
    BuildStep::new(name, args)
}

pub fn build_step_name(step: &BuildStep) -> &str {
    &step.name
}

pub fn build_step_args(step: &BuildStep) -> &[StepArg] {
    &step.args
}

/// Keyword options and positional strings parsed out of a step's
/// arguments. A keyword consumes the next argument as its value.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StepOptions {
    positional: Vec<String>,
    options: Vec<(String, StepArg)>,
}

impl StepOptions {
    pub fn parse(args: &[StepArg]) -> Self {
        let mut parsed = StepOptions::default();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            match arg {
                StepArg::Keyword(keyword) => {
                    let key = keyword.trim_start_matches("#:").to_string();
                    let value = rest.next().cloned().unwrap_or(StepArg::List(Vec::new()));
                    parsed.options.push((key, value));
                }
                StepArg::Str(value) => parsed.positional.push(value.clone()),
                StepArg::List(items) => parsed.positional.extend(
                    items
                        .iter()
                        .filter_map(|item| item.as_str().map(str::to_string)),
                ),
            }
        }
        parsed
    }

    pub fn get(&self, key: &str) -> Option<&StepArg> {
        self.options
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(StepArg::as_str)
    }

    pub fn list(&self, key: &str) -> Option<&[StepArg]> {
        self.get(key).and_then(StepArg::as_list)
    }

    /// The strings of a list option, ignoring non-string elements.
    pub fn strings(&self, key: &str) -> Vec<String> {
        self.list(key)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn positional(&self) -> &[String] {
        &self.positional
    }
}

/// The plain string arguments of a step, keyword values included and
/// list elements not.
pub fn string_args(args: &[StepArg]) -> Vec<&str> {
    args.iter().filter_map(StepArg::as_str).collect()
}

/// The three roots a build step works with.
#[derive(Debug, Clone, Copy)]
pub struct BuildDirs<'a> {
    pub source: &'a Path,
    pub work: &'a Path,
    pub prefix: &'a Path,
}

/// Per-recipe options: environment overrides and the host tools the
/// recipe needs.
#[derive(Debug, Clone, Default)]
pub struct BuildOptions {
    pub env: Vec<(String, String)>,
    pub tools: Vec<String>,
}

// The closed list of step words (E-08).
#[allow(non_upper_case_globals)]
pub const valid_build_steps: &[&str] = &[
    "cmake-build",
    "cmake-configure",
    "cmake-install",
    "configure",
    "copy",
    "make",
    "make-info",
    "cargo",
    "run",
];

// ---------------------------------------------------------------------------
// One spawn. The build-systems modules build the command; this runs it
// and owns every spawn error: a missing exe or cwd is kind `config`, a
// nonzero exit is kind `build` with the tail.

/// Resolve a bare executable as the build sees it: a PATH override in
/// the step environment wins, so stubs beat ambient tools; otherwise
/// the ambient PATH is searched.
pub fn find_build_exe(exe: &str, extras: &[(String, String)]) -> Option<PathBuf> {
    match extras.iter().find(|(name, _)| name.as_str() == "PATH") {
        Some((_, search)) => {
            for dir in search.split(':') {
                let candidate = Path::new(dir).join(exe);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
            None
        }
        None => find_executable_path(exe),
    }
}

fn missing_exe(step_name: &str, exe: &str) -> StateError {
    raise_state_error(
        ErrorKind::Config,
        "execute_build_step",
        "step executable not found",
        vec![("exe", exe.to_string()), ("step", step_name.to_string())],
    )
}

/// Run one build command in `cwd`, with `extras` layered over the
/// ambient environment.
pub fn spawn_build(
    exe: &str,
    argv: &[String],
    cwd: &Path,
    step_name: &str,
    extras: &[(String, String)],
) -> StateResult<()> {
    let prog = if exe.contains('/') {
        let path = if Path::new(exe).is_absolute() {
            PathBuf::from(exe)
        } else {
            cwd.join(exe)
        };
        if path.is_file() {
            path
        } else {
            return Err(missing_exe(step_name, exe));
        }
    } else {
        match find_build_exe(exe, extras) {
            Some(path) => path,
            None => return Err(missing_exe(step_name, exe)),
        }
    };

    if !cwd.is_dir() {
        return Err(raise_state_error(
            ErrorKind::Config,
            "execute_build_step",
            "step directory missing",
            vec![
                ("step", step_name.to_string()),
                ("directory", cwd.to_string_lossy().into_owned()),
            ],
        ));
    }

    let result = spawn_and_wait(&prog, argv, cwd, ErrorKind::Build, step_name, extras)?;
    if result_exit(&result) != 0 {
        let command = std::iter::once(exe.to_string())
            .chain(argv.iter().cloned())
            .collect::<Vec<_>>()
            .join(" ");
        return Err(raise_state_error(
            ErrorKind::Build,
            "execute_build_step",
            "step failed",
            vec![
                ("step", step_name.to_string()),
                ("command", command),
                ("directory", cwd.to_string_lossy().into_owned()),
                ("exit-code", result_exit(&result).to_string()),
                ("stderr", result_stderr_lines(&result).join("\n")),
            ],
        ));
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Native copy: bytes move inside the work root, no process at all.

/// Copy SRC DST inside the work root. SRC is resolved from the source
/// root, DST must stay confined to the work root.
pub fn copy_step(
    args: &[StepArg],
    work: &Path,
    source: &Path,
    step_name: &str,
) -> StateResult<()> {
    let rels = string_args(args);
    if rels.len() != 2 {
        return Err(raise_state_error(
            ErrorKind::Config,
            "execute_build_step",
            "copy needs SRC DST",
            vec![("step", step_name.to_string())],
        ));
    }

    let src = resolve_dir("copy", rels[0], work, source)?;
    let dst_rel = rels[1];
    check_confined(dst_rel, "copy")?;
    let dst = work.join(dst_rel);

    if !(src.is_file() || src.is_dir()) {
        return Err(raise_state_error(
            ErrorKind::Config,
            "execute_build_step",
            "copy source missing",
            vec![
                ("step", step_name.to_string()),
                ("src", src.to_string_lossy().into_owned()),
            ],
        ));
    }

    let parent = dst
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(work);
    fs::create_dir_all(parent)
        .map_err(|error| io_error("execute_build_step", "cannot create directory", parent, error))?;

    if let Ok(metadata) = fs::symlink_metadata(&dst) {
        if metadata.is_dir() {
            fs::remove_dir_all(&dst).map_err(|error| {
                io_error("execute_build_step", "cannot remove directory", &dst, error)
            })?;
        } else {
            fs::remove_file(&dst).map_err(|error| {
                io_error("execute_build_step", "cannot remove file", &dst, error)
            })?;
        }
    }

    if src.is_dir() {
        copy_directory(&src, &dst, true)
            .map_err(|error| io_error("execute_build_step", "cannot copy directory", &src, error))
    } else {
        fs::copy(&src, &dst)
            .map(|_| ())
            .map_err(|error| io_error("execute_build_step", "cannot copy file", &src, error))
    }
}

// ---------------------------------------------------------------------------
// Entry points: one step dispatches on the step name; the plural runs a
// list in order and stops at the first failure.

/// Run one build step. `overrides` are added after the build environment.
pub fn execute_build_step(
    step: &BuildStep,
    dirs: &BuildDirs<'_>,
    overrides: &[(String, String)],
) -> StateResult<()> {
    let name = build_step_name(step).to_string();
    let args = build_step_args(step);
    let prefix = dirs.prefix.to_string_lossy().into_owned();
    let source = dirs.source.to_string_lossy().into_owned();
    let work = dirs.work.to_string_lossy().into_owned();
    let mut extras = build_env(&prefix, &source, &work);
    extras.extend(overrides.iter().cloned());

    let spawn_step = |exe: &str, argv: &[String], dir: &Path| -> StateResult<()> {
        spawn_build(exe, argv, dir, &name, &extras)
    };

    match name.as_str() {
        "copy" => copy_step(args, dirs.work, dirs.source, "copy"),
        "make" => {
            let (exe, argv, dir) = make_command(args, dirs.work, dirs.source);
            spawn_step(&exe, &argv, &dir)
        }
        "make-info" => {
            let (exe, argv, dir) = make_info_command(args, dirs.work, dirs.source);
            spawn_step(&exe, &argv, &dir)
        }
        "cmake-configure" => {
            let (exe, argv, dir) =
                cmake_configure_command(args, dirs.work, dirs.source, &prefix);
            spawn_step(&exe, &argv, &dir)
        }
        "cmake-build" => {
            let (exe, argv, dir) = cmake_build_command(args, dirs.work, dirs.source);
            spawn_step(&exe, &argv, &dir)
        }
        "cmake-install" => {
            let (exe, argv, dir) = cmake_install_command(args, dirs.work, dirs.source);
            spawn_step(&exe, &argv, &dir)
        }
        "configure" => {
            let (exe, argv, dir) = configure_command(args, dirs.work, dirs.source);
            spawn_step(&exe, &argv, &dir)
        }
        "cargo" => {
            let (exe, argv, dir) = cargo_command(args, dirs.work, dirs.source);
            spawn_step(&exe, &argv, &dir)
        }
        "run" => {
            let (exe, argv, dir) = run_step_command(args, dirs.work, dirs.source, &prefix);
            spawn_step(&exe, &argv, &dir)
        }
        other => Err(raise_state_error(
            ErrorKind::Config,
            "execute_build_step",
            format!(
                "unknown build step '{} (valid: {})",
                other,
                valid_build_steps.join(" ")
            ),
            vec![("step", other.to_string())],
        )),
    }
}

/// Host-tool preflight (E-25). Every tool an ecosystem names must
/// resolve on PATH BEFORE the first step runs, so a missing compiler
/// costs nothing instead of half a build. Raises kind `config` naming
/// the tool; nothing is spawned here.
pub fn require_host_tools<T: AsRef<str>>(tools: &[T]) -> StateResult<()> {
    for tool in tools {
        let tool = tool.as_ref();
        let available = find_executable_path(tool)
            .as_deref()
            .map(Path::is_file)
            .unwrap_or(false);
        if !available {
            return Err(raise_state_error(
                ErrorKind::Config,
                "require_host_tools",
                format!("required tool not on PATH: {}", tool),
                vec![
                    ("tool", tool.to_string()),
                    (
                        "hint",
                        format!("install {} or fix PATH before building", tool),
                    ),
                ],
            ));
        }
    }
    Ok(())
}

/// Run a whole recipe. This is the choke point every build and install
/// goes through, so one operation wraps the recipe and every entry in
/// it is narrated as one step.
pub fn execute_build_steps(
    steps: &[BuildStep],
    dirs: &BuildDirs<'_>,
    options: &BuildOptions,
) -> StateResult<()> {
    require_host_tools(&options.tools)?;

    let names: Vec<String> = steps
        .iter()
        .map(|step| build_step_name(step).to_string())
        .collect();
    let how = names.join(" ");

    with_op(
        "build",
        &format!("{} build step(s)", steps.len()),
        "the spec named these build steps and they must run in order",
        &how,
        &names,
        || -> StateResult<()> {
            for step_item in steps {
                let step_name = build_step_name(step_item);
                let step_how = build_step_args(step_item)
                    .iter()
                    .map(|arg| match arg {
                        StepArg::Keyword(keyword) => keyword.clone(),
                        other => format!("{}", other),
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                step(
                    "build",
                    step_name,
                    "the next step of this spec's build recipe",
                    &step_how,
                );
                execute_build_step(step_item, dirs, &options.env)?;
            }
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// Build environment and per-system commands. Each command constructor
// returns the executable, its argv and the directory it runs in.

/// An executable, its arguments and the directory it runs in.
pub type CommandSpec = (String, Vec<String>, PathBuf);

/// The environment a build step sees: the staging prefix and the two
/// roots, exported for makefiles and scripts. PATH is deliberately not
/// set, so a caller's override stays authoritative.
///
/// CARGO_TARGET_DIR is pinned to `work/target`: every build artifact of
/// every package stays inside the work dir the PM clones into, and the
/// deliver step (which resolves FROM against that same work dir) finds
/// it. The ambient value is overridden on purpose -- a shared dir
/// outside the PM (`$HOME/run-cargo-target`) is exactly the leak this
/// closes. A spec's own `--target-dir` still wins over it, and its
/// deliver lines name the same dir.
pub fn build_env(prefix: &str, source: &str, work: &str) -> Vec<(String, String)> {
    vec![
        ("PREFIX".to_string(), prefix.to_string()),
        ("SOURCE".to_string(), source.to_string()),
        ("WORK".to_string(), work.to_string()),
        ("DESTDIR".to_string(), prefix.to_string()),
        (
            "CARGO_TARGET_DIR".to_string(),
            Path::new(work).join("target").to_string_lossy().into_owned(),
        ),
    ]
}

pub fn make_command(args: &[StepArg], work: &Path, _source: &Path) -> CommandSpec {
    let options = StepOptions::parse(args);
    let dir = work.join(options.string("dir").unwrap_or("."));
    let mut argv = Vec::new();
    if let Some(file) = options.string("file") {
        argv.push("-f".to_string());
        argv.push(file.to_string());
    }
    argv.extend(options.strings("targets"));
    ("make".to_string(), argv, dir)
}

pub fn make_info_command(args: &[StepArg], work: &Path, source: &Path) -> CommandSpec {
    let has_targets = StepOptions::parse(args).list("targets").is_some();
    let (exe, mut argv, dir) = make_command(args, work, source);
    if !has_targets {
        argv.push("info".to_string());
    }
    (exe, argv, dir)
}

pub fn cmake_configure_command(
    args: &[StepArg],
    work: &Path,
    source: &Path,
    prefix: &str,
) -> CommandSpec {
    let options = StepOptions::parse(args);
    let srcdir = source.join(options.string("srcdir").unwrap_or("."));
    let builddir = work.join(options.string("builddir").unwrap_or("build"));
    let mut argv = vec![
        "-S".to_string(),
        srcdir.to_string_lossy().into_owned(),
        "-B".to_string(),
        builddir.to_string_lossy().into_owned(),
    ];
    if !prefix.is_empty() {
        argv.push(format!("-DCMAKE_INSTALL_PREFIX={}", prefix));
    }
    for define in options.list("defines").unwrap_or(&[]) {
        if let StepArg::List(pair) = define {
            if let [key, value, ..] = pair.as_slice() {
                if let (Some(key), Some(value)) = (key.as_str(), value.as_str()) {
                    argv.push(format!("-D{}={}", key, value));
                }
            }
        }
    }
    ("cmake".to_string(), argv, work.to_path_buf())
}

pub fn cmake_build_command(args: &[StepArg], work: &Path, _source: &Path) -> CommandSpec {
    let options = StepOptions::parse(args);
    let builddir = work.join(options.string("builddir").unwrap_or("build"));
    (
        "cmake".to_string(),
        vec![
            "--build".to_string(),
            builddir.to_string_lossy().into_owned(),
        ],
        work.to_path_buf(),
    )
}

pub fn cmake_install_command(args: &[StepArg], work: &Path, _source: &Path) -> CommandSpec {
    let options = StepOptions::parse(args);
    let builddir = work.join(options.string("builddir").unwrap_or("build"));
    (
        "cmake".to_string(),
        vec![
            "--install".to_string(),
            builddir.to_string_lossy().into_owned(),
        ],
        work.to_path_buf(),
    )
}

pub fn configure_command(args: &[StepArg], work: &Path, _source: &Path) -> CommandSpec {
    let options = StepOptions::parse(args);
    let dir = work.join(options.string("dir").unwrap_or("."));
    let mut argv = options.strings("args");
    argv.extend(options.positional().iter().cloned());
    ("./configure".to_string(), argv, dir)
}

pub fn cargo_command(args: &[StepArg], work: &Path, _source: &Path) -> CommandSpec {
    let options = StepOptions::parse(args);
    let dir = work.join(options.string("dir").unwrap_or("."));
    let mut argv = options.strings("args");
    argv.extend(options.positional().iter().cloned());
    ("cargo".to_string(), argv, dir)
}

pub fn run_step_command(
    args: &[StepArg],
    work: &Path,
    source: &Path,
    prefix: &str,
) -> CommandSpec {
    let options = StepOptions::parse(args);
    let dir = work.join(options.string("dir").unwrap_or("."));
    let mut argv = options.strings("argv");
    if argv.is_empty() {
        argv.extend(options.positional().iter().cloned());
    }
    let mut argv: Vec<String> = argv
        .iter()
        .map(|arg| expand_build_vars(arg, prefix, source, work))
        .collect();
    let exe = if argv.is_empty() {
        String::new()
    } else {
        argv.remove(0)
    };
    (exe, argv, dir)
}

/// Expand the build variables a run step may spell in its argv.
fn expand_build_vars(value: &str, prefix: &str, source: &Path, work: &Path) -> String {
    let source = source.to_string_lossy();
    let work = work.to_string_lossy();
    value
        .replace("${PREFIX}", prefix)
        .replace("$PREFIX", prefix)
        .replace("${SOURCE}", &source)
        .replace("$SOURCE", &source)
        .replace("${WORK}", &work)
        .replace("$WORK", &work)
}

// ---------------------------------------------------------------------------
// Paths: resolution and confinement.

/// Resolve a step-relative path. An absolute path is kept as is; a
/// relative one must stay inside the root it belongs to (the source
/// root for copy sources, the work root otherwise) and is joined to it.
pub fn resolve_dir(kind: &str, rel: &str, work: &Path, source: &Path) -> StateResult<PathBuf> {
    let path = Path::new(rel);
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    check_confined(rel, kind)?;
    let base = if kind == "copy" { source } else { work };
    Ok(base.join(path))
}

/// Reject a relative path that would escape its root through `..`, a
/// root or a prefix.
pub fn check_confined(rel: &str, kind: &str) -> StateResult<()> {
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(escapes_root(kind, rel));
    }
    let mut depth: i32 = 0;
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(_) => depth += 1,
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return Err(escapes_root(kind, rel));
                }
            }
            Component::RootDir | Component::Prefix(_) => return Err(escapes_root(kind, rel)),
        }
    }
    Ok(())
}

fn escapes_root(kind: &str, rel: &str) -> StateError {
    raise_state_error(
        ErrorKind::Config,
        "check_confined",
        "path escapes the work root",
        vec![("step", kind.to_string()), ("path", rel.to_string())],
    )
}

/// Search the ambient PATH for an executable.
pub fn find_executable_path(exe: &str) -> Option<PathBuf> {
    let path = Path::new(exe);
    if path.components().count() > 1 {
        return if is_executable_file(path) {
            Some(path.to_path_buf())
        } else {
            None
        };
    }
    let search = env::var_os("PATH")?;
    for dir in env::split_paths(&search) {
        let candidate = dir.join(exe);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn io_error(function: &'static str, action: &str, path: &Path, error: io::Error) -> StateError {
    raise_state_error(
        ErrorKind::Config,
        function,
        format!("{}: {}", action, error),
        vec![("path", path.to_string_lossy().into_owned())],
    )
}

// ---------------------------------------------------------------------------
// Files: a recursive copy that keeps permissions and, when asked, the
// modification times.

fn copy_directory(src: &Path, dst: &Path, keep_modify_seconds: bool) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_directory(&from, &to, keep_modify_seconds)?;
        } else if file_type.is_symlink() {
            copy_symlink(&from, &to)?;
            continue;
        } else {
            fs::copy(&from, &to)?;
        }
        if keep_modify_seconds {
            keep_modified_time(&from, &to);
        }
    }
    if let Ok(metadata) = fs::metadata(src) {
        let _ = fs::set_permissions(dst, metadata.permissions());
    }
    if keep_modify_seconds {
        keep_modified_time(src, dst);
    }
    Ok(())
}

fn copy_symlink(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let target = fs::read_link(from)?;
        std::os::unix::fs::symlink(target, to)
    }
    #[cfg(not(unix))]
    {
        fs::copy(from, to).map(|_| ())
    }
}

pub(crate) fn keep_modified_time(from: &Path, to: &Path) {
    let Ok(metadata) = fs::metadata(from) else {
        return;
    };
    let Ok(modified) = metadata.modified() else {
        return;
    };
    let times = fs::FileTimes::new().set_modified(modified);
    if let Ok(file) = fs::File::open(to) {
        let _ = file.set_times(times);
    }
}

// ---------------------------------------------------------------------------
// Running a process.

/// What a finished spawn left behind: its exit code and captured output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    exit: i32,
    stdout: String,
    stderr: String,
}

pub fn result_exit(result: &RunResult) -> i32 {
    result.exit
}

pub fn result_stdout(result: &RunResult) -> &str {
    &result.stdout
}

pub fn result_stderr(result: &RunResult) -> &str {
    &result.stderr
}

pub fn result_stdout_lines(result: &RunResult) -> Vec<&str> {
    result.stdout.lines().collect()
}

pub fn result_stderr_lines(result: &RunResult) -> Vec<&str> {
    result.stderr.lines().collect()
}

fn exit_code(status: &ExitStatus) -> i32 {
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

/// Spawn `prog` with `argv` in `cwd`, layering `env` over the ambient
/// environment, wait for it and capture its output.
pub fn spawn_and_wait(
    prog: &Path,
    argv: &[String],
    cwd: &Path,
    kind: ErrorKind,
    operation: &str,
    env: &[(String, String)],
) -> StateResult<RunResult> {
    let output = Command::new(prog)
        .args(argv)
        .current_dir(cwd)
        .envs(env.iter().map(|(key, value)| (key.as_str(), value.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output();

    match output {
        Ok(output) => Ok(RunResult {
            exit: exit_code(&output.status),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }),
        Err(error) => Err(raise_state_error(
            kind,
            "spawn_and_wait",
            format!("could not run {}: {}", prog.display(), error),
            vec![
                ("operation", operation.to_string()),
                ("command", prog.display().to_string()),
            ],
        )),
    }
}

// ---------------------------------------------------------------------------
// Narration: an operation wraps a recipe and each entry in it is a step.
// Output goes to stderr when narration is enabled.

static NARRATION_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_narration(enabled: bool) {
    NARRATION_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn narration_enabled() -> bool {
    NARRATION_ENABLED.load(Ordering::Relaxed)
}

/// Run `operation` inside a narrated scope.
pub fn with_op<T>(
    kind: &str,
    name: &str,
    why: &str,
    how: &str,
    inputs: &[String],
    operation: impl FnOnce() -> T,
) -> T {
    if narration_enabled() {
        eprintln!("{}: {} -- {}", kind, name, why);
        if !how.is_empty() {
            eprintln!("  how: {}", how);
        }
        if !inputs.is_empty() {
            eprintln!("  inputs: {}", inputs.join(" "));
        }
    }
    operation()
}

/// Narrate one step of an operation.
pub fn step(kind: &str, name: &str, why: &str, how: &str) {
    if narration_enabled() {
        eprintln!("  {} {}: {} ({})", kind, name, why, how);
    }
}

// ---------------------------------------------------------------------------
// Tests: synthetic fixtures under one temp root, never the real home.

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn write_fixture(path: &Path, content: &str) {
        fs::write(path, content).unwrap();
    }

    fn make_executable(path: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(path).unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(path, permissions).unwrap();
        }
        #[cfg(not(unix))]
        {
            let _ = path;
        }
    }

    fn write_stub(path: &Path, content: &str) {
        write_fixture(path, content);
        make_executable(path);
    }

    fn stub_env(bin: &Path) -> Vec<(String, String)> {
        vec![(
            "PATH".to_string(),
            format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )]
    }

    fn build_dirs<'a>(source: &'a Path, work: &'a Path, prefix: &'a Path) -> BuildDirs<'a> {
        BuildDirs {
            source,
            work,
            prefix,
        }
    }

    fn expect_error<T>(result: StateResult<T>) -> StateError {
        match result {
            Ok(_) => panic!("expected a state error"),
            Err(error) => error,
        }
    }

    #[test]
    fn executor_runs_the_vocabulary() {
        let test_root =
            std::env::temp_dir().join(format!("state-build-test-{}", std::process::id()));
        if test_root.is_dir() {
            fs::remove_dir_all(&test_root).unwrap();
        }
        fs::create_dir_all(&test_root).unwrap();
        let prefix_dir = test_root.join("prefix");
        fs::create_dir_all(&prefix_dir).unwrap();

        // copy moves bytes inside the work root.
        let work_copy = test_root.join("w-copy");
        fs::create_dir_all(&work_copy).unwrap();
        write_fixture(&work_copy.join("a.txt"), "alpha");
        execute_build_step(
            &build_step("copy", vec![StepArg::str("a.txt"), StepArg::str("b.txt")]),
            &build_dirs(&work_copy, &work_copy, &prefix_dir),
            &[],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(work_copy.join("b.txt")).unwrap(),
            "alpha"
        );

        // make runs the all target with real make.
        let work_make = test_root.join("w-make");
        fs::create_dir_all(&work_make).unwrap();
        write_fixture(&work_make.join("makefile"), "all:\n\tprintf built > out.txt\n");
        execute_build_step(
            &build_step(
                "make",
                vec![
                    StepArg::keyword("dir"),
                    StepArg::str("."),
                    StepArg::keyword("file"),
                    StepArg::str("makefile"),
                    StepArg::keyword("targets"),
                    StepArg::strings(&["all"]),
                ],
            ),
            &build_dirs(&work_make, &work_make, &prefix_dir),
            &[],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(work_make.join("out.txt")).unwrap(),
            "built"
        );

        // make-info runs its own target word through the same make.
        let work_info = test_root.join("w-info");
        fs::create_dir_all(&work_info).unwrap();
        write_fixture(&work_info.join("makefile"), "info:\n\tprintf docs > info.txt\n");
        execute_build_step(
            &build_step(
                "make-info",
                vec![
                    StepArg::keyword("dir"),
                    StepArg::str("."),
                    StepArg::keyword("targets"),
                    StepArg::strings(&["info"]),
                ],
            ),
            &build_dirs(&work_info, &work_info, &prefix_dir),
            &[],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(work_info.join("info.txt")).unwrap(),
            "docs"
        );

        // run executes argv without a shell; sh -c spells shell work.
        let work_run = test_root.join("w-run");
        fs::create_dir_all(&work_run).unwrap();
        execute_build_step(
            &build_step(
                "run",
                vec![
                    StepArg::keyword("argv"),
                    StepArg::strings(&["sh", "-c", "printf ran > ran.txt"]),
                    StepArg::keyword("dir"),
                    StepArg::str("."),
                ],
            ),
            &build_dirs(&work_run, &work_run, &prefix_dir),
            &[],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(work_run.join("ran.txt")).unwrap(),
            "ran"
        );

        // run expands $PREFIX to the staging prefix before spawning.
        let work_prefix = test_root.join("w-pfx");
        fs::create_dir_all(&work_prefix).unwrap();
        execute_build_step(
            &build_step(
                "run",
                vec![
                    StepArg::keyword("argv"),
                    StepArg::strings(&["sh", "-c", "printf hi > \"$PREFIX/hit.txt\""]),
                    StepArg::keyword("dir"),
                    StepArg::str("."),
                ],
            ),
            &build_dirs(&work_prefix, &work_prefix, &prefix_dir),
            &[],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(prefix_dir.join("hit.txt")).unwrap(),
            "hi"
        );

        // configure runs the dir's own script with its args.
        let work_configure = test_root.join("w-cfg");
        fs::create_dir_all(&work_configure).unwrap();
        write_stub(
            &work_configure.join("configure"),
            "#!/bin/sh\nprintf ok > configured.txt\n",
        );
        execute_build_step(
            &build_step(
                "configure",
                vec![
                    StepArg::keyword("dir"),
                    StepArg::str("."),
                    StepArg::keyword("args"),
                    StepArg::strings(&["--flag"]),
                ],
            ),
            &build_dirs(&work_configure, &work_configure, &prefix_dir),
            &[],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(work_configure.join("configured.txt")).unwrap(),
            "ok"
        );

        // Stub bin for the words whose tools may be missing: synthetic
        // sh scripts, first on PATH for these calls.
        let stub_bin = test_root.join("bin");
        fs::create_dir_all(&stub_bin).unwrap();
        write_stub(
            &stub_bin.join("cmake"),
            "#!/bin/sh\n\
             echo \"$@\" >> cmake.log\n\
             if printf '%s' \" $* \" | grep -q ' --install '; then\n\
               mkdir -p \"$PREFIX\"\n\
               printf ok > \"$PREFIX/cmake-installed.txt\"\n\
             fi\n\
             printf x >> cmake.count\n",
        );
        write_stub(
            &stub_bin.join("cargo"),
            "#!/bin/sh\necho \"$@\" > cargo-args.txt\nprintf ok > cargo-ran.txt\n",
        );
        let extras = stub_env(&stub_bin);

        // cargo passes its args through in the step dir.
        let work_cargo = test_root.join("w-cargo");
        fs::create_dir_all(&work_cargo).unwrap();
        execute_build_step(
            &build_step(
                "cargo",
                vec![
                    StepArg::keyword("dir"),
                    StepArg::str("."),
                    StepArg::keyword("args"),
                    StepArg::strings(&["build"]),
                ],
            ),
            &build_dirs(&work_cargo, &work_cargo, &prefix_dir),
            &extras,
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(work_cargo.join("cargo-ran.txt")).unwrap(),
            "ok"
        );

        // The three cmake words each reach the stub with distinct argv.
        let work_cmake = test_root.join("w-cmake");
        fs::create_dir_all(&work_cmake).unwrap();
        execute_build_steps(
            &[
                build_step(
                    "cmake-configure",
                    vec![
                        StepArg::keyword("srcdir"),
                        StepArg::str("."),
                        StepArg::keyword("builddir"),
                        StepArg::str("build"),
                        StepArg::keyword("defines"),
                        StepArg::list(vec![StepArg::strings(&["FLAG_A", "OFF"])]),
                    ],
                ),
                build_step(
                    "cmake-build",
                    vec![StepArg::keyword("builddir"), StepArg::str("build")],
                ),
                build_step(
                    "cmake-install",
                    vec![StepArg::keyword("builddir"), StepArg::str("build")],
                ),
            ],
            &build_dirs(&work_cmake, &work_cmake, &prefix_dir),
            &BuildOptions {
                env: extras.clone(),
                tools: Vec::new(),
            },
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(work_cmake.join("cmake.log"))
                .unwrap()
                .lines()
                .count(),
            3
        );
        assert_eq!(
            fs::read_to_string(prefix_dir.join("cmake-installed.txt")).unwrap(),
            "ok"
        );

        // The plural runs a list in order and stops at failure: copy
        // lands, then the bad run raises kind build.
        let work_seq = test_root.join("w-seq");
        fs::create_dir_all(&work_seq).unwrap();
        write_fixture(&work_seq.join("s.txt"), "s");
        let error = expect_error(execute_build_steps(
            &[
                build_step("copy", vec![StepArg::str("s.txt"), StepArg::str("d.txt")]),
                build_step(
                    "run",
                    vec![
                        StepArg::keyword("argv"),
                        StepArg::strings(&["sh", "-c", "exit 3"]),
                        StepArg::keyword("dir"),
                        StepArg::str("."),
                    ],
                ),
            ],
            &build_dirs(&work_seq, &work_seq, &prefix_dir),
            &BuildOptions::default(),
        ));
        assert!(build_error(&error));
        assert_eq!(
            fs::read_to_string(work_seq.join("d.txt")).unwrap(),
            "s"
        );

        // Outside the closed vocabulary is kind config, never silent.
        let error = expect_error(execute_build_step(
            &build_step("frobnicate", vec![]),
            &build_dirs(&work_seq, &work_seq, &prefix_dir),
            &[],
        ));
        assert!(config_error(&error));

        // Host-tool preflight (E-25): a missing tool refuses with kind
        // config BEFORE any step runs, and sh (always present) passes.
        let error = expect_error(require_host_tools(&["sh", "state-no-such-tool-xyz"]));
        assert!(config_error(&error));
        assert!(require_host_tools(&["sh"]).is_ok());

        // The preflight runs before step one: a copy that would succeed
        // still refuses when the tool list is unsatisfiable.
        let error = expect_error(execute_build_steps(
            &[build_step(
                "copy",
                vec![StepArg::str("a.txt"), StepArg::str("z.txt")],
            )],
            &build_dirs(&work_copy, &work_copy, &prefix_dir),
            &BuildOptions {
                env: Vec::new(),
                tools: vec!["state-no-such-tool-xyz".to_string()],
            },
        ));
        assert!(config_error(&error));
        assert!(!work_copy.join("z.txt").exists());

        fs::remove_dir_all(&test_root).unwrap();
    }
}
