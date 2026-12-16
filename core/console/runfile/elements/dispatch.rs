//! One job: a name and its body reach the right meaning.
//!
//! Dispatch is the only door from a name to a meaning. It looks the name up in
//! `register` and refuses anything unregistered; it never guesses, and it never
//! creates a meaning of its own.

use crate::literals::name_of;
use crate::register::{
    element_kind, element_opaque, known_name, require_element, ElementKind, RegisterResult,
};

/// The result of dispatching one line of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineMeaning {
    /// The line is not a block line.
    None,
    /// The line names something the register does not know.
    Unknown,
    /// The line names a registered element.
    Meaning(ElementKind),
}

/// A block after its name has been resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dispatch {
    pub name: String,
    pub meaning: ElementKind,
    pub opaque: bool,
    pub body: Vec<String>,
}

/// Returns the registered meaning of `name`, and refuses when the name is not
/// registered, through `register::require_element`.
///
/// The caller is a stage, so the error names the file's problem and what to do.
pub fn meaning_of(name: &str) -> RegisterResult<ElementKind> {
    Ok(element_kind(&require_element(name)?))
}

/// Says whether the parser must not read this block's body as runfile.
///
/// Only code blocks are opaque (rule D).
pub fn opaque(name: &str) -> RegisterResult<bool> {
    Ok(element_opaque(&require_element(name)?))
}

/// Takes the name and the body lines and returns the registered meaning.
///
/// The body is handed back untouched: this area reads names, it never rewrites
/// text.
pub fn dispatch(name: &str, body_lines: Vec<String>) -> RegisterResult<Dispatch> {
    Ok(Dispatch {
        name: name.to_owned(),
        meaning: meaning_of(name)?,
        opaque: opaque(name)?,
        body: body_lines,
    })
}

/// Dispatches one line of a file: it says which meaning the line carries, if
/// any.
///
/// A line that is not a block line gets [`LineMeaning::None`] and is left
/// alone, because content belongs to the block that is open, not to the
/// vocabulary.
pub fn dispatch_line(line: &str) -> RegisterResult<LineMeaning> {
    let Some(name) = name_of(line) else {
        return Ok(LineMeaning::None);
    };
    if known_name(name)? {
        Ok(LineMeaning::Meaning(meaning_of(name)?))
    } else {
        Ok(LineMeaning::Unknown)
    }
}
