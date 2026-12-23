//! spec-source.rs -- where a package comes from: the `(git URL COMMIT)`
//! pin and the two dependency lists, `deps` and `build-deps`.
//!
//! This module performs no I/O. The syntax arrives already read, so every
//! refusal can name a line.

use std::fmt;

/// A datum read from a spec file, together with the line it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Syntax {
    Symbol { value: String, line: usize },
    String { value: String, line: usize },
    Number { value: i64, line: usize },
    List { items: Vec<Syntax>, line: usize },
}

impl Syntax {
    /// The line this syntax came from.
    pub fn line(&self) -> usize {
        match self {
            Syntax::Symbol { line, .. }
            | Syntax::String { line, .. }
            | Syntax::Number { line, .. }
            | Syntax::List { line, .. } => *line,
        }
    }
}

/// The plain datum behind a piece of syntax.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Datum {
    Symbol(String),
    String(String),
    Number(i64),
    List(Vec<Datum>),
}

/// Where a package comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Local { path: String },
    Git { url: String, commit: String },
}

/// One dependency: a package name and the version required.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dep {
    pub name: String,
    pub version: String,
}

/// A refusal, carrying the line of the offending syntax.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for SourceError {}

fn fail(at: &Syntax, message: &str) -> SourceError {
    SourceError {
        line: at.line(),
        message: message.to_string(),
    }
}

fn syntax_to_list(value: &Syntax) -> Option<&[Syntax]> {
    match value {
        Syntax::List { items, .. } => Some(items),
        _ => None,
    }
}

fn syntax_to_datum(value: &Syntax) -> Datum {
    match value {
        Syntax::Symbol { value, .. } => Datum::Symbol(value.clone()),
        Syntax::String { value, .. } => Datum::String(value.clone()),
        Syntax::Number { value, .. } => Datum::Number(*value),
        Syntax::List { items, .. } => {
            Datum::List(items.iter().map(syntax_to_datum).collect())
        }
    }
}

fn is_symbol(value: &Syntax, expected: &str) -> bool {
    matches!(syntax_to_datum(value), Datum::Symbol(name) if name.as_str() == expected)
}

/// Extract the arguments of a field form such as `(source ...)` or
/// `(deps ...)`, requiring exactly `count` arguments.
fn field_args(form: &Syntax, count: usize, field: &str) -> Result<Vec<Syntax>, SourceError> {
    let items = syntax_to_list(form)
        .ok_or_else(|| fail(form, &format!("expected a ({field} ...) form")))?;
    let Some((head, args)) = items.split_first() else {
        return Err(fail(form, &format!("expected a ({field} ...) form")));
    };
    if !is_symbol(head, field) {
        return Err(fail(form, &format!("expected a ({field} ...) form")));
    }
    if args.len() != count {
        return Err(fail(
            form,
            &format!("{field} takes {count} argument(s)"),
        ));
    }
    Ok(args.to_vec())
}

// ---------------------------------------------------------------------------
// Field readers (each returns plain data for the struct)

/// Read the `source` field: either `(local PATH)` or `(git URL COMMIT)`.
pub fn read_source(form: &Syntax) -> Result<Source, SourceError> {
    if local_source_form(form)? {
        read_local_source(form)
    } else {
        read_git_source(form)
    }
}

fn local_source_form(form: &Syntax) -> Result<bool, SourceError> {
    let args = field_args(form, 1, "source")?;
    let Some(inner) = syntax_to_list(&args[0]) else {
        return Ok(false);
    };
    Ok(inner.len() == 2 && is_symbol(&inner[0], "local"))
}

fn read_local_source(form: &Syntax) -> Result<Source, SourceError> {
    let args = field_args(form, 1, "source")?;
    let inner = syntax_to_list(&args[0])
        .ok_or_else(|| fail(&args[0], "source must be (local PATH)"))?;
    if inner.len() != 2 {
        return Err(fail(&args[0], "source must be (local PATH)"));
    }

    let path_form = &inner[1];
    let path = match syntax_to_datum(path_form) {
        Datum::String(path) => path,
        _ => {
            return Err(fail(
                path_form,
                "local source must be a nonempty path string",
            ))
        }
    };
    if path.is_empty() {
        return Err(fail(
            path_form,
            "local source must be a nonempty path string",
        ));
    }

    Ok(local_source(path))
}

fn read_git_source(form: &Syntax) -> Result<Source, SourceError> {
    let args = field_args(form, 1, "source")?;
    let value = &args[0];
    let Some(inner) = syntax_to_list(value) else {
        return Err(fail(value, "source must be (git URL COMMIT)"));
    };
    if inner.len() != 3 || !is_symbol(&inner[0], "git") {
        return Err(fail(value, "source must be (git URL COMMIT)"));
    }

    Ok(source(
        convert_url(&inner[1])?,
        convert_commit(&inner[2])?,
    ))
}

/// Read the `deps` field: a list of `(NAME VERSION)` pairs.
pub fn read_deps(form: &Syntax) -> Result<Vec<Dep>, SourceError> {
    read_dep_list(form, "deps", "dep must be (NAME VERSION)")
}

/// Read the `build-deps` field: the same shape as `deps`, build-time only.
pub fn read_build_deps(form: &Syntax) -> Result<Vec<Dep>, SourceError> {
    read_dep_list(form, "build-deps", "build-dep must be (NAME VERSION)")
}

fn read_dep_list(
    form: &Syntax,
    field: &str,
    item_message: &str,
) -> Result<Vec<Dep>, SourceError> {
    let args = field_args(form, 1, field)?;
    let items = syntax_to_list(&args[0])
        .ok_or_else(|| fail(&args[0], &format!("{field} must be a list")))?;

    let mut deps = Vec::with_capacity(items.len());
    for item in items {
        let Some(pair) = syntax_to_list(item) else {
            return Err(fail(item, item_message));
        };
        if pair.len() != 2 {
            return Err(fail(item, item_message));
        }
        deps.push(dep(
            convert_name(&pair[0])?,
            convert_version(&pair[1])?,
        ));
    }
    Ok(deps)
}

// ---------------------------------------------------------------------------
// Value converters

fn convert_url(value: &Syntax) -> Result<String, SourceError> {
    convert_string(value, "source URL must be a string")
}

fn convert_commit(value: &Syntax) -> Result<String, SourceError> {
    convert_string(value, "source commit must be a string")
}

fn convert_name(value: &Syntax) -> Result<String, SourceError> {
    match syntax_to_datum(value) {
        Datum::Symbol(name) | Datum::String(name) => Ok(name),
        _ => Err(fail(value, "dependency name must be a symbol or string")),
    }
}

fn convert_version(value: &Syntax) -> Result<String, SourceError> {
    match syntax_to_datum(value) {
        Datum::String(version) => Ok(version),
        Datum::Number(version) => Ok(version.to_string()),
        _ => Err(fail(
            value,
            "dependency version must be a string or number",
        )),
    }
}

fn convert_string(value: &Syntax, message: &str) -> Result<String, SourceError> {
    match syntax_to_datum(value) {
        Datum::String(text) => Ok(text),
        _ => Err(fail(value, message)),
    }
}

// ---------------------------------------------------------------------------
// Struct constructors

fn local_source(path: String) -> Source {
    Source::Local { path }
}

fn source(url: String, commit: String) -> Source {
    Source::Git { url, commit }
}

fn dep(name: String, version: String) -> Dep {
    Dep { name, version }
}
