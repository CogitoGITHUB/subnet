//! Block type registry.
//!
//! Discovers `*.blocktype` files next to a runfile, merges them with the
//! built-in block types and caches the result for later lookups.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

/// A block type described by a `.blocktype` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub kind: String,
    pub opaque: bool,
}

/// Something that can go wrong while loading or querying block types.
#[derive(Debug)]
pub enum RegisterError {
    /// A file or directory could not be read.
    Io(io::Error),
    /// A `.blocktype` file is missing a required field.
    MissingField { path: PathBuf, field: &'static str },
    /// A block name was required but is not registered.
    UnknownBlock { name: String, known: Vec<String> },
}

impl fmt::Display for RegisterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::MissingField { path, field } => {
                write!(f, "{}: missing required field {field:?}", path.display())
            }
            Self::UnknownBlock { name, known } => write!(
                f,
                "\"{name}\" is not a registered block name; use one of ({})",
                known.join(" ")
            ),
        }
    }
}

impl std::error::Error for RegisterError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::MissingField { .. } | Self::UnknownBlock { .. } => None,
        }
    }
}

impl From<io::Error> for RegisterError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// The result type used throughout the registry.
pub type RegisterResult<T> = Result<T, RegisterError>;

/// The meaning of a registered element: the `kind` its `.blocktype` file
/// declares, in words.
pub type ElementKind = String;

/// The meaning of an element: what it is, in words.
pub fn element_kind(element: &Element) -> ElementKind {
    element.kind.clone()
}

/// Whether the parser must leave this element's body alone.
pub fn element_opaque(element: &Element) -> bool {
    element.opaque
}

/// The block types shipped with the runfile.
static DEFAULT_DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    let here = Path::new(file!());
    let elements = here.parent().unwrap_or_else(|| Path::new("."));
    elements.join("../blocktypes")
});

/// The cached result of [`load_blocktypes_near`], if it found anything.
static ACTIVE: LazyLock<Mutex<Option<Vec<Element>>>> = LazyLock::new(|| Mutex::new(None));

fn active() -> MutexGuard<'static, Option<Vec<Element>>> {
    ACTIVE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn split_field(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    if key.is_empty()
        || !key
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
    {
        return None;
    }
    Some((key, value.trim()))
}

fn fields_of(path: &Path) -> RegisterResult<HashMap<String, String>> {
    let contents = fs::read_to_string(path)?;
    let mut fields = HashMap::new();
    for line in contents.lines() {
        if let Some((key, value)) = split_field(line) {
            fields.insert(key.to_owned(), value.to_owned());
        }
    }
    Ok(fields)
}

fn element_from(path: &Path) -> RegisterResult<Element> {
    let fields = fields_of(path)?;
    let name = fields
        .get("name")
        .cloned()
        .ok_or_else(|| RegisterError::MissingField {
            path: path.to_path_buf(),
            field: "name",
        })?;
    Ok(Element {
        name,
        kind: fields.get("kind").cloned().unwrap_or_default(),
        opaque: fields.get("opaque").is_some_and(|value| value == "yes"),
    })
}

fn elements_in(dir: &Path) -> RegisterResult<Vec<Element>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let is_blocktype = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".blocktype"));
        if is_blocktype {
            paths.push(path);
        }
    }
    paths.sort();
    paths.iter().map(|path| element_from(path)).collect()
}

fn complete_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn folder_near(file: &Path) -> Option<PathBuf> {
    let complete = complete_path(file);
    let mut dir = complete.parent();
    while let Some(current) = dir {
        let candidate = current.join(".runfile").join("blocktypes");
        if candidate.is_dir() {
            return Some(candidate);
        }
        dir = current.parent();
    }
    None
}

fn merged(found: Vec<Element>) -> RegisterResult<Vec<Element>> {
    let defaults = elements_in(DEFAULT_DIR.as_path())?;
    let found_names: Vec<String> = found.iter().map(|element| element.name.clone()).collect();
    let mut result = found;
    result.extend(
        defaults
            .into_iter()
            .filter(|element| !found_names.contains(&element.name)),
    );
    Ok(result)
}

/// Loads the block types found next to `file`, merges them with the defaults
/// and caches the result. Returns the folder that was searched, if any.
pub fn load_blocktypes_near(file: Option<&Path>) -> RegisterResult<Option<PathBuf>> {
    let folder = file.and_then(folder_near);
    let found = match folder.as_deref() {
        Some(dir) => Some(elements_in(dir)?),
        None => None,
    };
    let registered = match found {
        Some(found) if !found.is_empty() => Some(merged(found)?),
        _ => None,
    };
    *active() = registered;
    Ok(folder)
}

/// Returns the registered block types, loading the defaults if nothing has
/// been loaded near a runfile yet.
pub fn register() -> RegisterResult<Vec<Element>> {
    let cached = active().clone();
    if let Some(elements) = cached {
        return Ok(elements);
    }
    elements_in(DEFAULT_DIR.as_path())
}

/// Whether `name` is a registered block type.
pub fn known_name(name: &str) -> RegisterResult<bool> {
    Ok(register()?.iter().any(|element| element.name == name))
}

/// The registered block type called `name`, if there is one.
pub fn element_for(name: &str) -> RegisterResult<Option<Element>> {
    Ok(register()?.into_iter().find(|element| element.name == name))
}

/// The names of all registered block types.
pub fn element_names() -> RegisterResult<Vec<String>> {
    Ok(register()?
        .into_iter()
        .map(|element| element.name)
        .collect())
}

/// Fails unless `name` is a registered block type.
pub fn require_known(name: &str) -> RegisterResult<()> {
    if known_name(name)? {
        return Ok(());
    }
    Err(RegisterError::UnknownBlock {
        name: name.to_owned(),
        known: element_names()?,
    })
}

/// The registered block type called `name`, or the same refusal
/// [`require_known`] gives when there is none.
pub fn require_element(name: &str) -> RegisterResult<Element> {
    match element_for(name)? {
        Some(element) => Ok(element),
        None => Err(RegisterError::UnknownBlock {
            name: name.to_owned(),
            known: element_names()?,
        }),
    }
}
