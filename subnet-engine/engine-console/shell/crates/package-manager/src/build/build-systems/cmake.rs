//! build-systems/cmake.rs -- the three cmake words: configure a source
//! tree into a build dir, build targets in it, install from it. Each
//! builds a command and hands back exe, argv and cwd; the build executor
//! spawns it.

use std::path::{Component, Path, PathBuf};

/// A value passed through a build system's keyword arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Int(i64),
    Bool(bool),
    Null,
    List(Vec<Value>),
    /// A list of key/value pairs, as `#:defines` takes.
    Pairs(Vec<(String, String)>),
}

impl Value {
    /// A string value.
    pub fn str(value: impl Into<String>) -> Self {
        Value::Str(value.into())
    }

    /// An empty list value.
    pub fn empty_list() -> Self {
        Value::List(Vec::new())
    }
}

/// Keyword arguments, in order, as `#:name value` pairs.
pub type Args = Vec<(String, Value)>;

/// The command a cmake word builds: executable, arguments and directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub exe: String,
    pub argv: Vec<String>,
    pub cwd: PathBuf,
}

/// The value for `key` in `args`, or `default` when it is absent.
fn arg_val<'a>(args: &'a Args, key: &str, default: &'a Value) -> &'a Value {
    args.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
        .unwrap_or(default)
}

/// `v` when it is a string, `default` otherwise.
fn as_string(v: &Value, default: &str) -> String {
    match v {
        Value::Str(s) => s.clone(),
        _ => default.to_string(),
    }
}

/// The strings held in a list value; anything else yields no strings.
fn as_strings(v: &Value) -> Vec<String> {
    match v {
        Value::List(items) => items
            .iter()
            .filter_map(|item| match item {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Reject a path that is absolute or climbs out of its directory with `..`.
fn check_confined(rel: &str, ctx: &str) -> Result<(), String> {
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(format!("{ctx}: {rel:?} must be a relative path"));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(format!("{ctx}: {rel:?} escapes its directory"));
    }
    Ok(())
}

/// Resolve a build directory relative to `work`, confined to it.
fn resolve_builddir(rel: &str, work: &Path, ctx: &str) -> Result<PathBuf, String> {
    check_confined(rel, ctx)?;
    Ok(work.join(rel))
}

/// `-DKEY=VALUE` for every pair in `v`.
fn pairs_to_flags(v: &Value, prefix: &str) -> Vec<String> {
    match v {
        Value::Pairs(pairs) => pairs
            .iter()
            .map(|(key, value)| format!("{prefix}{key}={value}"))
            .collect(),
        _ => Vec::new(),
    }
}

/// A path as the string to hand to a subprocess.
fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Configure a source tree into a build dir:
/// `args work source prefix -> Command`.
pub fn cmake_configure_command(
    args: &Args,
    work: &Path,
    source: &Path,
    prefix: &Path,
) -> Result<Command, String> {
    let src_rel = as_string(arg_val(args, "srcdir", &Value::str(".")), ".");
    check_confined(&src_rel, "cmake-configure")?;
    let candidate = source.join(&src_rel);
    let src = if candidate.is_dir() {
        candidate
    } else {
        work.join(&src_rel)
    };

    let bld_rel = as_string(arg_val(args, "builddir", &Value::str("build")), "build");
    let bld = resolve_builddir(&bld_rel, work, "cmake-configure")?;

    let mut argv = vec![
        "-S".to_string(),
        path_string(&src),
        "-B".to_string(),
        path_string(&bld),
    ];
    argv.extend(pairs_to_flags(
        arg_val(args, "defines", &Value::empty_list()),
        "-D",
    ));
    argv.push(format!("-DCMAKE_INSTALL_PREFIX={}", path_string(prefix)));

    Ok(Command {
        exe: "cmake".to_string(),
        argv,
        cwd: work.to_path_buf(),
    })
}

/// Build targets in a build dir: `args work source -> Command`.
pub fn cmake_build_command(args: &Args, work: &Path, _source: &Path) -> Result<Command, String> {
    let bld_rel = as_string(arg_val(args, "builddir", &Value::str("build")), "build");
    let bld = resolve_builddir(&bld_rel, work, "cmake-build")?;

    let jobs = arg_val(args, "jobs", &Value::Bool(false));
    let job_flags: Vec<String> = match jobs {
        Value::Int(n) => vec!["-j".to_string(), n.to_string()],
        Value::Str(s) => vec!["-j".to_string(), s.clone()],
        _ => vec![
            "-j".to_string(),
            std::thread::available_parallelism()
                .map_or(1, |n| n.get())
                .to_string(),
        ],
    };

    let targets = as_strings(arg_val(args, "targets", &Value::empty_list()));

    let mut argv = vec!["--build".to_string(), path_string(&bld)];
    argv.extend(job_flags);
    for target in targets {
        argv.push("--target".to_string());
        argv.push(target);
    }

    Ok(Command {
        exe: "cmake".to_string(),
        argv,
        cwd: work.to_path_buf(),
    })
}

/// Install from a build dir: `args work source -> Command`.
pub fn cmake_install_command(args: &Args, work: &Path, _source: &Path) -> Result<Command, String> {
    let bld_rel = as_string(arg_val(args, "builddir", &Value::str("build")), "build");
    check_confined(&bld_rel, "cmake-install")?;
    let bld = work.join(&bld_rel);

    Ok(Command {
        exe: "cmake".to_string(),
        argv: vec!["--install".to_string(), path_string(&bld)],
        cwd: work.to_path_buf(),
    })
}
