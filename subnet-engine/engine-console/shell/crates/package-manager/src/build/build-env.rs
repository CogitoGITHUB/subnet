//! build-env.rs -- the environment a build step runs in: its args as
//! data, where it may run, and the extras handed to spawn-and-wait (D-025,
//! SPEC-NEUTRAL section 5). LANG, a staging-fake HOME inside work, and
//! the three directory pointers; PATH and CC come from the parent; this
//! module never reads the environment itself, and no HOME, XDG or
//! find-system-path appears outside the tests. Relative step dirs
//! resolve under the work root first (the caller exports the source
//! tree there) and fall back to the source dir; absolute paths and ..
//! escapes refuse with kind 'config.
//!
//! The public contract for build-env lives on the facade
//! (build-plan); the helpers below are the internal API the
//! build-systems modules build commands from.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

// ---------------------------------------------------------------------------
// Errors

/// A state error, the nearest Rust equivalent of the error the Racket
/// module raises: a kind, the operation, a message and named fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: &'static str,
    pub context: &'static str,
    pub message: &'static str,
    pub fields: Vec<(String, String)>,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.context, self.message)?;
        for (name, value) in &self.fields {
            write!(f, " ({}: {})", name, value)?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Anything a path helper can fail with: a refused path or a filesystem
/// error while creating a directory.
#[derive(Debug)]
pub enum BuildEnvError {
    State(StateError),
    Io(io::Error),
}

impl From<StateError> for BuildEnvError {
    fn from(e: StateError) -> Self {
        BuildEnvError::State(e)
    }
}

impl From<io::Error> for BuildEnvError {
    fn from(e: io::Error) -> Self {
        BuildEnvError::Io(e)
    }
}

impl fmt::Display for BuildEnvError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildEnvError::State(e) => e.fmt(f),
            BuildEnvError::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for BuildEnvError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            BuildEnvError::State(e) => Some(e),
            BuildEnvError::Io(e) => Some(e),
        }
    }
}

// ---------------------------------------------------------------------------
// A spec argument is plain data: a keyword, a string or a list (of
// strings, or of two elements for a name/value pair).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Datum {
    Keyword(String),
    Str(String),
    List(Vec<Datum>),
}

impl fmt::Display for Datum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Datum::Keyword(k) => write!(f, "#:{}", k),
            Datum::Str(s) => f.write_str(s),
            Datum::List(items) => {
                f.write_str("(")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{}", item)?;
                }
                f.write_str(")")
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Environment (D-025, SPEC-NEUTRAL section 5): LANG, a staging-fake
// HOME inside work, and the three directory pointers. PATH reaches the
// child through run.rs's allowlist; callers add overrides via the env
// parameter.

/// `prefix`, `source`, `work` -> env extras for spawn-and-wait, as
/// ordered NAME/VALUE pairs.
pub fn build_env(
    prefix: &Path,
    source: &Path,
    work: &Path,
) -> io::Result<Vec<(String, String)>> {
    let home = work.join("fake-home");
    fs::create_dir_all(&home)?;
    // G-09: builds run without ambient network configuration. The proxy
    // variables are emptied (not merely dropped: an empty proxy means no
    // proxy to every tool that reads them), so a build cannot reach the
    // network through the user's proxy setup and cannot present ambient
    // proxy credentials. Blocking direct connections needs a sandbox state
    // does not have; that limit is stated in ENGINE.org, not hidden.
    let mut env = vec![
        ("LANG".to_string(), "C.UTF-8".to_string()),
        ("HOME".to_string(), home.to_string_lossy().into_owned()),
        ("PREFIX".to_string(), prefix.to_string_lossy().into_owned()),
        ("SRCDIR".to_string(), source.to_string_lossy().into_owned()),
        ("BUILDDIR".to_string(), work.to_string_lossy().into_owned()),
    ];
    for var in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"] {
        env.push((var.to_string(), String::new()));
    }
    Ok(env)
}

// ---------------------------------------------------------------------------
// Small datum helpers.

/// The value after `kw` in `args`, or `default`.
pub fn arg_val<'a>(args: &'a [Datum], kw: &str, default: &'a Datum) -> &'a Datum {
    for (i, arg) in args.iter().enumerate() {
        if let Datum::Keyword(k) = arg {
            if k == kw {
                return args.get(i + 1).unwrap_or(default);
            }
        }
    }
    default
}

/// A single string counts as a one-element list; a list keeps its strings.
pub fn as_strings(v: &Datum) -> Vec<String> {
    match v {
        Datum::Str(s) => vec![s.clone()],
        Datum::List(items) => items
            .iter()
            .filter_map(|item| match item {
                Datum::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `v` if it is a string, `default` otherwise.
pub fn as_string(v: &Datum, default: &str) -> String {
    match v {
        Datum::Str(s) => s.clone(),
        _ => default.to_string(),
    }
}

/// NAME=VALUE flags from pairs, or bare strings with `flag_prefix` added.
pub fn pairs_to_flags(v: &Datum, flag_prefix: &str) -> Vec<String> {
    let Datum::List(items) = v else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Datum::Str(s) => Some(if s.starts_with(flag_prefix) {
                s.clone()
            } else {
                format!("{}{}", flag_prefix, s)
            }),
            Datum::List(pair) if pair.len() == 2 => {
                Some(format!("{}{}={}", flag_prefix, pair[0], pair[1]))
            }
            _ => None,
        })
        .collect()
}

/// NAME=VALUE flags without a prefix.
pub fn vars_to_flags(v: &Datum) -> Vec<String> {
    let Datum::List(items) = v else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Datum::Str(s) => Some(s.clone()),
            Datum::List(pair) if pair.len() == 2 => Some(format!("{}={}", pair[0], pair[1])),
            _ => None,
        })
        .collect()
}

/// Every `$PREFIX` in `s` becomes the prefix path.
pub fn expand_prefix(s: &str, prefix: &str) -> String {
    s.replace("$PREFIX", prefix)
}

// ---------------------------------------------------------------------------
// Path discipline: work first, source as fallback; builddir always
// under work; absolute paths and .. escapes refuse (kind 'config).

/// Absolute or escaping paths never run.
pub fn check_confined(rel: &str, step_name: &str) -> Result<(), StateError> {
    let p = Path::new(rel);
    if p.is_absolute() || p.components().any(|c| c == Component::ParentDir) {
        return Err(StateError {
            kind: "config",
            context: "execute-build-step",
            message: "step path escapes the work root",
            fields: vec![
                ("step".to_string(), step_name.to_string()),
                ("path".to_string(), rel.to_string()),
            ],
        });
    }
    Ok(())
}

/// Work first, then source.
pub fn resolve_dir(
    step_name: &str,
    rel: &str,
    work: &Path,
    source: &Path,
) -> Result<PathBuf, StateError> {
    check_confined(rel, step_name)?;
    let w = work.join(rel);
    if w.exists() {
        Ok(w)
    } else {
        Ok(source.join(rel))
    }
}

/// Build outputs always live under work.
pub fn resolve_builddir(rel: &str, work: &Path, step_name: &str) -> Result<PathBuf, BuildEnvError> {
    check_confined(rel, step_name)?;
    let b = work.join(rel);
    fs::create_dir_all(&b)?;
    Ok(b)
}
