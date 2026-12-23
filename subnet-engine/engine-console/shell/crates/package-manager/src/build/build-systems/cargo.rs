//! build-systems/cargo.rs -- the cargo word: cargo with the step's
//! flags in the step dir. It builds the command only; the build
//! executor spawns it.

use std::path::{Path, PathBuf};

/// A build-step argument value.
///
/// Arguments arrive as a keyword/value sequence, e.g.
/// `("dir", Str("sub"))`, `("args", List([Str("--release")]))`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Value {
    /// No value at all.
    #[default]
    Null,
    /// A single string.
    Str(String),
    /// A list of values.
    List(Vec<Value>),
    /// Any other value, kept as its printed representation.
    Other(String),
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Value::Str(value.to_string())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Value::Str(value)
    }
}

impl From<Vec<Value>> for Value {
    fn from(value: Vec<Value>) -> Self {
        Value::List(value)
    }
}

/// The keyword/value argument sequence of a build step.
pub type Args = [(String, Value)];

/// Look up `key` in `args`, returning a clone of its value or `default`.
fn arg_val(args: &Args, key: &str, default: Value) -> Value {
    args.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.clone())
        .unwrap_or(default)
}

/// Coerce `value` to a string, using `fallback` for anything that is not one.
fn as_string(value: &Value, fallback: &str) -> String {
    match value {
        Value::Str(text) => text.clone(),
        Value::Other(text) => text.clone(),
        Value::Null | Value::List(_) => fallback.to_string(),
    }
}

/// Coerce `value` to a list of strings.
fn as_strings(value: &Value) -> Vec<String> {
    match value {
        Value::List(items) => items.iter().map(|item| as_string(item, "")).collect(),
        Value::Str(text) | Value::Other(text) => vec![text.clone()],
        Value::Null => Vec::new(),
    }
}

/// Resolve a build-system directory argument against the step directory,
/// falling back to the source directory when there is no step directory.
///
/// Absolute paths are kept as they are; `"."` (and the empty string) means
/// the step directory itself.
fn resolve_dir(_system: &str, dir: &str, work: &Path, source: &Path) -> PathBuf {
    let path = Path::new(dir);
    if path.is_absolute() {
        return path.to_path_buf();
    }

    let base = if work.as_os_str().is_empty() {
        source
    } else {
        work
    };

    if dir.is_empty() || path == Path::new(".") {
        base.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Build the cargo command for a step.
///
/// The program is always `"cargo"`; the flags come from `#:args` and the
/// directory from `#:dir` (default `"."`), resolved against `work` and
/// `source`.
fn cargo_command(args: &Args, work: &Path, source: &Path) -> (String, Vec<String>, PathBuf) {
    let dir = resolve_dir(
        "cargo",
        &as_string(&arg_val(args, "#:dir", Value::from(".")), "."),
        work,
        source,
    );
    let flags = as_strings(&arg_val(args, "#:args", Value::List(Vec::new())));
    ("cargo".to_string(), flags, dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(pairs: &[(&str, Value)]) -> Vec<(String, Value)> {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.clone()))
            .collect()
    }

    #[test]
    fn defaults_to_the_work_directory_without_flags() {
        let (program, flags, dir) =
            cargo_command(&[], Path::new("/work/step"), Path::new("/src"));

        assert_eq!(program, "cargo");
        assert!(flags.is_empty());
        assert_eq!(dir, PathBuf::from("/work/step"));
    }

    #[test]
    fn passes_flags_and_resolves_a_relative_directory() {
        let args = args(&[
            ("#:dir", Value::from("crate")),
            (
                "#:args",
                Value::List(vec![Value::from("--release"), Value::from("-j")]),
            ),
        ]);

        let (program, flags, dir) =
            cargo_command(&args, Path::new("/work/step"), Path::new("/src"));

        assert_eq!(program, "cargo");
        assert_eq!(flags, vec!["--release".to_string(), "-j".to_string()]);
        assert_eq!(dir, PathBuf::from("/work/step/crate"));
    }

    #[test]
    fn keeps_absolute_directories() {
        let args = args(&[("#:dir", Value::from("/elsewhere"))]);

        let (_, _, dir) = cargo_command(&args, Path::new("/work/step"), Path::new("/src"));

        assert_eq!(dir, PathBuf::from("/elsewhere"));
    }

    #[test]
    fn falls_back_to_the_source_directory_without_work() {
        let (_, _, dir) = cargo_command(&[], Path::new(""), Path::new("/src"));

        assert_eq!(dir, PathBuf::from("/src"));
    }
}
