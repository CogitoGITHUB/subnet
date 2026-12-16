//! build-systems/run.rs -- the run word: argv exactly as written, with
//! every `$PREFIX` expanded; the escape hatch for steps the vocabulary
//! cannot name. It builds the command only; the build executor spawns
//! it. The builder is named [`run_step_command`] so `process/run.rs`'s
//! spawn-and-wait (the spawner itself) stays unambiguous.

use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

/// A value an argument can hold: the Rust counterpart of the untyped
/// values Racket arguments carry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArgValue {
    /// A string value.
    Str(String),
    /// A filesystem path.
    Path(PathBuf),
    /// A boolean value.
    Bool(bool),
    /// An integer value.
    Int(i64),
    /// A list of values.
    List(Vec<ArgValue>),
}

impl ArgValue {
    /// Makes a string value.
    pub fn string(value: impl Into<String>) -> Self {
        ArgValue::Str(value.into())
    }

    /// Makes a path value.
    pub fn path(value: impl Into<PathBuf>) -> Self {
        ArgValue::Path(value.into())
    }
}

impl From<&str> for ArgValue {
    fn from(value: &str) -> Self {
        ArgValue::Str(value.to_owned())
    }
}

impl From<String> for ArgValue {
    fn from(value: String) -> Self {
        ArgValue::Str(value)
    }
}

impl From<PathBuf> for ArgValue {
    fn from(value: PathBuf) -> Self {
        ArgValue::Path(value)
    }
}

/// Keyword arguments passed to a build step, keyed by their `#:name`.
pub type Args = HashMap<String, ArgValue>;

/// An error raised by a build step, the Rust counterpart of the
/// state errors the package manager raises.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateError {
    /// The kind of error, such as `config`.
    pub kind: String,
    /// What was running, such as `execute-build-step`.
    pub context: String,
    /// The human-readable message.
    pub message: String,
    /// Extra structured fields describing the failure.
    pub fields: Vec<(String, String)>,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error in {}: {}", self.kind, self.context, self.message)?;
        if !self.fields.is_empty() {
            let fields = self
                .fields
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect::<Vec<_>>()
                .join(", ");
            write!(f, " ({fields})")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Looks up a keyword argument, falling back to `default`.
fn arg_val<'a>(args: &'a Args, key: &str, default: &'a ArgValue) -> &'a ArgValue {
    args.get(key).unwrap_or(default)
}

/// Renders a value as a string, or as `default` when it has no string
/// form.
fn as_string(value: &ArgValue, default: &str) -> String {
    match value {
        ArgValue::Str(s) => s.clone(),
        ArgValue::Path(p) => p.to_string_lossy().into_owned(),
        _ => default.to_owned(),
    }
}

/// Renders a single value as a string.
fn value_to_string(value: &ArgValue) -> String {
    match value {
        ArgValue::Str(s) => s.clone(),
        ArgValue::Path(p) => p.to_string_lossy().into_owned(),
        ArgValue::Bool(true) => "#t".to_owned(),
        ArgValue::Bool(false) => "#f".to_owned(),
        ArgValue::Int(n) => n.to_string(),
        ArgValue::List(items) => {
            let rendered = items
                .iter()
                .map(value_to_string)
                .collect::<Vec<_>>()
                .join(" ");
            format!("({rendered})")
        }
    }
}

/// Turns an argument value into a list of strings: a list becomes one
/// string per element, anything else becomes a one-element list.
fn as_strings(value: &ArgValue) -> Vec<String> {
    match value {
        ArgValue::List(items) => items.iter().map(value_to_string).collect(),
        other => vec![value_to_string(other)],
    }
}

/// Raises a state error by building it; callers return it as `Err`.
fn raise_state_error(
    kind: &str,
    context: &str,
    message: &str,
    fields: Vec<(String, String)>,
) -> StateError {
    StateError {
        kind: kind.to_owned(),
        context: context.to_owned(),
        message: message.to_owned(),
        fields,
    }
}

/// Resolves a step's `#:dir` against the build work directory, or the
/// source tree when there is no work directory, and cleans the result.
/// `kind` names the step the directory belongs to.
fn resolve_dir(_kind: &str, dir: &str, work: &Path, source: &Path) -> PathBuf {
    let path = Path::new(dir);
    if path.is_absolute() {
        return normalize(path);
    }
    let base = if work.as_os_str().is_empty() {
        source
    } else {
        work
    };
    normalize(&base.join(path))
}

/// Lexically removes `.` components and folds `..` into their parent.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Expands every `$PREFIX` in an argument to `prefix`.
fn expand_prefix(arg: &str, prefix: &str) -> String {
    arg.replace("$PREFIX", prefix)
}

/// Rewrites relative `--target-dir` arguments so they point into the
/// persistent cache next to the work directory's parent.
fn persist_target(argv: &[ArgValue], work: &Path) -> Vec<ArgValue> {
    let parent = work.parent().unwrap_or_else(|| Path::new(""));
    let name = work.file_name().unwrap_or_default();
    let grandparent = parent.parent().unwrap_or_else(|| Path::new(""));
    let root = grandparent.join("cache").join(name);

    let mut out = Vec::with_capacity(argv.len());
    let mut index = 0;
    while index < argv.len() {
        let item = &argv[index];
        if *item == ArgValue::Str("--target-dir".to_owned()) {
            if let Some(ArgValue::Str(next)) = argv.get(index + 1) {
                if Path::new(next).is_relative() {
                    out.push(item.clone());
                    out.push(ArgValue::Str(
                        root.join(next).to_string_lossy().into_owned(),
                    ));
                    index += 2;
                    continue;
                }
            }
        }
        out.push(item.clone());
        index += 1;
    }
    out
}

/// Builds the command for a `run` step: the program, its arguments and
/// the directory it runs in.
pub fn run_step_command(
    args: &Args,
    work: &Path,
    source: &Path,
    prefix: &str,
) -> Result<(String, Vec<String>, PathBuf), StateError> {
    let raw_argv = as_strings(arg_val(args, "#:argv", &ArgValue::List(Vec::new())));
    if raw_argv.is_empty() {
        return Err(raise_state_error(
            "config",
            "execute-build-step",
            "run needs #:argv",
            vec![("step".to_owned(), "run".to_owned())],
        ));
    }

    let dir_default = ArgValue::Str(".".to_owned());
    let dir = resolve_dir(
        "run",
        &as_string(arg_val(args, "#:dir", &dir_default), "."),
        work,
        source,
    );

    let mut argv = raw_argv
        .iter()
        .map(|arg| expand_prefix(arg, prefix))
        .collect::<Vec<_>>()
        .into_iter();
    let program = argv.next().expect("raw_argv is not empty");
    let arguments = argv.collect();
    Ok((program, arguments, dir))
}
