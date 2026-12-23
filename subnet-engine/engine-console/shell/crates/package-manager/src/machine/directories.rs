//! The scope seam (D-029): the one place in non-test Rust code that reads
//! `HOME` or `XDG_*` (the other is `scripts/env.nu` on the Nu side). Every
//! module resolves roots through here; nothing else reads `XDG_*` or `HOME`
//! from the environment for directories.
//!
//! v1 ships user scope only. A second scope with its own store, lock,
//! manifest, profile and root-owned roots is deferred with MappingOS; asking
//! for it now raises a `config` error naming the deferral, never silently
//! half-working. Roots carried here are config, cache and data only:
//! store/profile layout is owned by E-07/E-13, not by this seam.

use std::collections::HashSet;
use std::fmt;
use std::path::{Component, Path, PathBuf};

// ---------------------------------------------------------------------------
// Errors

/// What a caller can do about a [`StateError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// A bug in the program's own inputs; nothing the user can fix.
    Internal,
    /// The configuration asked for something that is not supported.
    Config,
}

impl ErrorKind {
    fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Internal => "internal",
            ErrorKind::Config => "config",
        }
    }
}

/// A structured error: the kind, the context it was raised in, a message,
/// named fields and an optional hint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: ErrorKind,
    pub context: &'static str,
    pub message: String,
    pub fields: Vec<(&'static str, String)>,
    pub hint: Option<String>,
}

impl StateError {
    pub fn new(kind: ErrorKind, context: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            context,
            message: message.into(),
            fields: Vec::new(),
            hint: None,
        }
    }

    pub fn with_field(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.fields.push((name, value.into()));
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} error in {}: {}",
            self.kind.as_str(),
            self.context,
            self.message
        )?;
        for (name, value) in &self.fields {
            write!(f, "\n  {name}: {value}")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, "\n  hint: {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

// ---------------------------------------------------------------------------
// The checkout

/// The checkout directory (the repository root), resolved from THIS FILE's
/// location rather than the cwd.
///
/// A test run may set the cwd to a subdirectory, so a path built from
/// `current_dir()` cannot be trusted to name the checkout. A path that
/// claims not to depend on the cwd has to be built from something that is
/// not the cwd.
///
/// Three ups, not one: `src/machine` -> `src` -> `package-manager` -> the
/// repo root. One up lands on `package-manager/src`, where nothing lives.
#[allow(dead_code)]
fn checkout_dir() -> PathBuf {
    let source = Path::new(file!());
    let absolute = if source.is_absolute() {
        source.to_path_buf()
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(source)
    };
    let machine = absolute
        .parent()
        .expect("a source file always has a parent directory");
    normalize(&machine.join("..").join("..").join(".."))
}

/// Lexically resolve `.` and `..` components without touching the
/// filesystem.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(component);
                }
            }
            other => out.push(other),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Roots (D-029: store, profile, state, config, cache come from one scope;
// this struct carries the three this seam resolves, all as paths)

/// The roots one scope resolves.
///
/// The Racket guard checked that each field is a path; here the field type
/// makes that a compile-time invariant, so construction cannot fail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    /// `XDG_CONFIG_HOME` or `~/.config`.
    pub config: PathBuf,
    /// `XDG_CACHE_HOME` or `~/.cache`.
    pub cache: PathBuf,
    /// `XDG_DATA_HOME` or `~/.local/share` (D-005 state home).
    pub data: PathBuf,
}

impl Roots {
    pub fn new(config: PathBuf, cache: PathBuf, data: PathBuf) -> Self {
        Self {
            config,
            cache,
            data,
        }
    }
}

/// `var`'s value verbatim when it is set and not blank, else `HOME` joined
/// with `fallback_dir`.
///
/// Blank counts as unset, like the Nu side (env.nu trims too). The XDG value
/// is the directory itself (XDG spec), never joined with anything; only the
/// `HOME` fallback appends the leaf name. Every branch yields a path.
pub fn xdg_or_home(var: &str, fallback_dir: &str) -> PathBuf {
    if let Some(raw) = std::env::var_os(var) {
        let raw = raw.to_string_lossy();
        let raw = raw.trim();
        if !raw.is_empty() {
            return PathBuf::from(raw);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = home.to_string_lossy();
        let home = home.trim();
        if !home.is_empty() {
            return PathBuf::from(home).join(fallback_dir);
        }
    }
    home_dir().join(fallback_dir)
}

/// The user's home directory, as std resolves it (`HOME`, else the password
/// database on Unix).
fn home_dir() -> PathBuf {
    #[allow(deprecated)]
    let home = std::env::home_dir();
    home.unwrap_or_else(|| PathBuf::from("/"))
}

/// The scopes v1 names. User scope is the only one implemented (D-029).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    User,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::User => "user",
        }
    }
}

/// Anything that names a scope: the enum, or the string the CLI passes.
pub trait ScopeName {
    fn scope_name(&self) -> &str;
}

impl ScopeName for Scope {
    fn scope_name(&self) -> &str {
        self.as_str()
    }
}

impl ScopeName for str {
    fn scope_name(&self) -> &str {
        self
    }
}

impl ScopeName for &str {
    fn scope_name(&self) -> &str {
        self
    }
}

impl ScopeName for String {
    fn scope_name(&self) -> &str {
        self
    }
}

impl ScopeName for &String {
    fn scope_name(&self) -> &str {
        self
    }
}

/// `scope`'s roots: user scope today, the single seam (D-029).
pub fn scope_roots(scope: impl ScopeName) -> Result<Roots, StateError> {
    match scope.scope_name() {
        "user" => Ok(Roots::new(
            xdg_or_home("XDG_CONFIG_HOME", ".config"),
            xdg_or_home("XDG_CACHE_HOME", ".cache"),
            xdg_or_home("XDG_DATA_HOME", ".local/share"),
        )),
        other => Err(
            StateError::new(ErrorKind::Config, "scope-roots", "system scope deferred")
                .with_field("scope", other)
                .with_hint("v1 ships user scope only (D-029)"),
        ),
    }
}

/// Anything holding resolved roots, or the `Result` scope_roots returns.
pub trait RootsSource {
    fn roots(&self) -> &Roots;
}

impl RootsSource for Roots {
    fn roots(&self) -> &Roots {
        self
    }
}

impl RootsSource for Result<Roots, StateError> {
    fn roots(&self) -> &Roots {
        self.as_ref()
            .expect("the user scope always resolves its roots")
    }
}

impl RootsSource for &Result<Roots, StateError> {
    fn roots(&self) -> &Roots {
        self.as_ref()
            .expect("the user scope always resolves its roots")
    }
}

/// The data root of a scope's roots: the state home (D-005).
pub fn roots_data(roots: impl RootsSource) -> PathBuf {
    roots.roots().data.clone()
}

/// The cache root of a scope's roots.
pub fn roots_cache(roots: impl RootsSource) -> PathBuf {
    roots.roots().cache.clone()
}

// ---------------------------------------------------------------------------
// Spec discovery (G-06). Channels are gone, so this contract answers
// "where do .rktd sets live?" in one place. The order is the policy:
// explicit directories first, in the caller's order, then the config tree,
// then the local vault side of the data tree. There is no fourth source and
// especially no network: this function builds local paths only, so
// discovery can never fetch. Nothing calls it yet -- the CLI still takes an
// explicit DIR -- and that is recorded here rather than hidden: the wiring
// waits on the command set coming off "not executable yet".

/// The spec search order for `explicit` directories: duplicates removed,
/// order kept (first occurrence wins).
pub fn spec_search_roots(explicit: &[PathBuf]) -> Result<Vec<PathBuf>, StateError> {
    let r = scope_roots("user")?;
    let mut candidates: Vec<PathBuf> = explicit.to_vec();
    candidates.push(r.config.join("state").join("specs"));
    candidates.push(r.data.join("state").join("specs"));

    let mut seen = HashSet::new();
    let mut unique = Vec::with_capacity(candidates.len());
    for p in candidates {
        if seen.insert(p.clone()) {
            unique.push(p);
        }
    }
    Ok(unique)
}
