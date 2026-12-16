//! resolve.rs -- exact-version dependency resolution. Pure, no I/O.
//!
//! Deterministic ordered walk: dependencies first, first listing wins,
//! shared deps emitted once. Versions match by equality only (D-007).

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

// ---------------------------------------------------------------------------
// Package types

/// A package version.
///
/// Versions compare by equality only (D-007): there is no ordering between
/// versions and no range matching.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version(String);

impl Version {
    /// Build a version from its textual form.
    pub fn new(text: impl Into<String>) -> Self {
        Version(text.into())
    }

    /// The version as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether a required version is met by `provided`.
    ///
    /// Exact match only: a dependency on `1.2` is satisfied by `1.2` and
    /// nothing else.
    pub fn matches(&self, provided: &Version) -> bool {
        self == provided
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Version {
    fn from(text: &str) -> Self {
        Version(text.to_string())
    }
}

impl From<String> for Version {
    fn from(text: String) -> Self {
        Version(text)
    }
}

/// A dependency: the package name and the exact version required.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dep {
    pub name: String,
    pub version: Version,
}

impl Dep {
    pub fn new(name: impl Into<String>, version: impl Into<Version>) -> Self {
        Dep {
            name: name.into(),
            version: version.into(),
        }
    }
}

/// A package spec: name, version and dependencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub name: String,
    pub version: Version,
    pub deps: Vec<Dep>,
}

impl Spec {
    pub fn new(name: impl Into<String>, version: impl Into<Version>, deps: Vec<Dep>) -> Self {
        Spec {
            name: name.into(),
            version: version.into(),
            deps,
        }
    }
}

// ---------------------------------------------------------------------------
// Errors

/// A resolution failure, raised with kind and code `resolve`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// No spec in the available set provides the dependency.
    UnsatisfiableDependency {
        package: String,
        dep: String,
        hint: String,
    },
    /// A dependency chain leads back to a package already being visited.
    DependencyCycle { chain: String },
}

impl ResolveError {
    /// Error kind reported for resolution failures.
    pub const KIND: &'static str = "resolve";
    /// Error code reported for resolution failures.
    pub const CODE: &'static str = "resolve";

    /// The short error message.
    pub fn message(&self) -> &'static str {
        match self {
            ResolveError::UnsatisfiableDependency { .. } => "unsatisfiable dependency",
            ResolveError::DependencyCycle { .. } => "dependency cycle",
        }
    }

    /// The structured fields attached to the error.
    pub fn fields(&self) -> Vec<(&'static str, &str)> {
        match self {
            ResolveError::UnsatisfiableDependency { package, dep, .. } => {
                vec![("package", package.as_str()), ("dep", dep.as_str())]
            }
            ResolveError::DependencyCycle { chain } => vec![("chain", chain.as_str())],
        }
    }

    /// The hint shown with the error, when there is one.
    pub fn hint(&self) -> Option<&str> {
        match self {
            ResolveError::UnsatisfiableDependency { hint, .. } => Some(hint.as_str()),
            ResolveError::DependencyCycle { .. } => None,
        }
    }
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl Error for ResolveError {}

// ---------------------------------------------------------------------------
// Lookup

/// Identity of a spec for dedupe and cycle reports: name and version.
fn spec_key(s: &Spec) -> (String, String) {
    (s.name.clone(), s.version.to_string())
}

/// `"name version"`, for messages.
fn spec_label(s: &Spec) -> String {
    format!("{} {}", s.name, s.version)
}

/// `"name version"`, for messages.
fn dep_label(d: &Dep) -> String {
    format!("{} {}", d.name, d.version)
}

/// The first spec in `available` that provides `name` at `ver`.
fn find_provider<'a>(available: &'a [Spec], name: &str, ver: &Version) -> Option<&'a Spec> {
    available
        .iter()
        .find(|s| s.name == name && ver.matches(&s.version))
}

/// The provider of `d`, or an `UnsatisfiableDependency` error.
fn require_dep<'a>(
    available: &'a [Spec],
    dependent: &Spec,
    d: &Dep,
) -> Result<&'a Spec, ResolveError> {
    match find_provider(available, &d.name, &d.version) {
        Some(found) => Ok(found),
        None => Err(ResolveError::UnsatisfiableDependency {
            package: spec_label(dependent),
            dep: dep_label(d),
            hint: format!("no spec provides {}", dep_label(d)),
        }),
    }
}

// ---------------------------------------------------------------------------
// Ordered walk

/// Resolve `roots` against `available`, dependencies first.
///
/// Each package appears once, and the order is deterministic: a package is
/// emitted only after everything it depends on. When several specs in
/// `available` provide the same dependency, the first listing wins.
pub fn resolve<'a>(
    available: &'a [Spec],
    roots: &'a [Spec],
) -> Result<Vec<&'a Spec>, ResolveError> {
    let mut done: HashSet<(String, String)> = HashSet::new();
    let mut visiting: Vec<(String, String)> = Vec::new();
    let mut ordered: Vec<&'a Spec> = Vec::new();

    for r in roots {
        visit(r, available, &mut done, &mut visiting, &mut ordered)?;
    }

    ordered.reverse();
    Ok(ordered)
}

fn visit<'a>(
    s: &'a Spec,
    available: &'a [Spec],
    done: &mut HashSet<(String, String)>,
    visiting: &mut Vec<(String, String)>,
    ordered: &mut Vec<&'a Spec>,
) -> Result<(), ResolveError> {
    let key = spec_key(s);

    if done.contains(&key) {
        return Ok(());
    }

    if visiting.contains(&key) {
        let mut chain: Vec<String> = visiting
            .iter()
            .map(|k| format!("{} {}", k.0, k.1))
            .collect();
        chain.push(format!("{} {}", key.0, key.1));
        return Err(ResolveError::DependencyCycle {
            chain: chain.join(" -> "),
        });
    }

    visiting.push(key.clone());
    for d in &s.deps {
        let provider = require_dep(available, s, d)?;
        visit(provider, available, done, visiting, ordered)?;
    }
    visiting.pop();
    done.insert(key);
    ordered.push(s);

    Ok(())
}
