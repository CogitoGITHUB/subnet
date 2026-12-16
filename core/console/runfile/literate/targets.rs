//! One job: targets as data — where a chunk may go, and the door that says no.
//!
//! A target is written after `into:`, in one of three forms:
//!
//! ```text
//! into: docs/example.run
//! into: docs/example.run at title The tree
//! into: docs/example.run at block literate
//! ```
//!
//! The three places are the ones the README names: the whole file, a title, or
//! a block, with title the recommended default and a block the override. A path
//! that itself holds `" at "` is read as the first form, and this file says so
//! rather than counting the spaces and deciding.
//!
//! A target is a path and a place. That is all it is: nothing here reads the
//! file, and nothing here writes. Whether the place can be produced is the
//! question the scan step reports on, and what is written is generation's job.
//!
//! Narration: none, and deliberately so. Reading a line of the page the caller
//! already holds is a walk and not a block (the discipline the diagnostics
//! collector sets). A target that may not be written is refused with an error,
//! and an error is not silence. There is no wait either: this file touches no
//! disk, so nothing in it can block.

use std::error::Error;
use std::fmt;
use std::path::Path;

/// A target: the path as written, and the place inside that file.
///
/// The place is [`Place::File`] for the whole file, or a title or block whose
/// name is written there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub path: String,
    pub place: Place,
}

/// The place inside a target file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The whole file.
    File,
    /// A title inside the file.
    Title(String),
    /// A block inside the file.
    Block(String),
}

/// An error while reading or checking a target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetError {
    pub area: &'static str,
    pub file: &'static str,
    pub message: String,
}

impl fmt::Display for TargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file, self.message)
    }
}

impl Error for TargetError {}

fn raise_err(
    area: &'static str,
    file: &'static str,
    message: impl Into<String>,
) -> TargetError {
    TargetError {
        area,
        file,
        message: message.into(),
    }
}

/// The part of a chunk a target reads: the value written after `into:`.
pub trait ChunkInto {
    fn chunk_into(&self) -> Option<&str>;
}

/// The word that separates the path from the place.
///
/// It is named here so that no other file decides where the split happens.
#[allow(non_upper_case_globals)]
const at_word: &str = " at ";

/// Reads the target a chunk declares, or `None` when the chunk declares none.
///
/// A chunk with no target is a chunk that loads in place; that is a case of its
/// own, not a missing value.
pub fn target_of_chunk<C: ChunkInto + ?Sized>(c: &C) -> Result<Option<Target>, TargetError> {
    match c.chunk_into() {
        Some(value) => target_of_value(value).map(Some),
        None => Ok(None),
    }
}

/// Reads one written `into:` value.
///
/// The first `" at "` separates the path from the place; a second one is
/// refused instead of guessed at.
fn target_of_value(value: &str) -> Result<Target, TargetError> {
    let parts: Vec<&str> = value.split(at_word).collect();
    match parts.as_slice() {
        [] => Err(raise_err(
            "targets",
            "targets.rs",
            "an into: line reads as nothing; write a path after into:",
        )),
        [path] => Ok(Target {
            path: writable_path(path, value)?,
            place: Place::File,
        }),
        [path, tail] => {
            let place = place_of(tail).ok_or_else(|| {
                raise_err(
                    "targets",
                    "targets.rs",
                    format!(
                        "the place \"{tail}\" is not a place; write \"at title NAME\" or \"at block NAME\" after the path"
                    ),
                )
            })?;
            Ok(Target {
                path: writable_path(path, value)?,
                place,
            })
        }
        _ => Err(raise_err(
            "targets",
            "targets.rs",
            format!(
                "\"{at_word}\" holds \"{value}\" twice; the place is read only up to the first one"
            ),
        )),
    }
}

/// Reads what follows `" at "`: a word and a name.
///
/// The name may hold spaces — a title is a phrase — so only the first word is
/// the place.
fn place_of(tail: &str) -> Option<Place> {
    let trimmed = tail.trim();
    if let Some(name) = trimmed.strip_prefix("title ") {
        Some(Place::Title(name.trim().to_string()))
    } else if let Some(name) = trimmed.strip_prefix("block ") {
        Some(Place::Block(name.trim().to_string()))
    } else {
        None
    }
}

/// The target door.
///
/// A target is content in a document and a document may arrive from an agent,
/// so the path is checked before anything is written: it must name a file, it
/// must be relative, and it may not climb out of the document's own directory
/// with `".."`.
///
/// This is the small door this area owns while the security module does not
/// exist. That area is where the total predicates belong (output safety and
/// state changing), it is named in the README and it lands later; when it
/// does, these four refusals are replaced by its answers, not added to.
pub fn writable_path(path: &str, written: &str) -> Result<String, TargetError> {
    let clean = path.trim();
    if clean.is_empty() {
        return Err(raise_err(
            "targets",
            "targets.rs",
            format!("the target \"{written}\" names no file; write the path after into:"),
        ));
    }
    if clean.ends_with('/') {
        return Err(raise_err(
            "targets",
            "targets.rs",
            format!("the target \"{written}\" names a directory; a target is one file"),
        ));
    }
    if clean.split('/').any(|seg| seg == "..") {
        return Err(raise_err(
            "targets",
            "targets.rs",
            format!(
                "the target \"{written}\" climbs out with \"..\"; a target is written inside the document's own directory"
            ),
        ));
    }
    if Path::new(clean).is_absolute() {
        return Err(raise_err(
            "targets",
            "targets.rs",
            format!(
                "the target \"{written}\" is an absolute path; a target is written beside the document, not anywhere on the machine"
            ),
        ));
    }
    Ok(clean.to_string())
}

/// The target as the document wrote it, for a message.
///
/// A reader must be able to match the line on the page with the line on screen.
pub fn target_label(t: &Target) -> String {
    match &t.place {
        Place::File => format!("{}, the whole file", t.path),
        Place::Title(name) => format!("{} at title \"{}\"", t.path, name),
        Place::Block(name) => format!("{} at block \"{}\"", t.path, name),
    }
}

/// The place as a word and a name, for the content hash.
///
/// Sending a chunk to a title is a different act from sending it to a block, so
/// the two may never share a hash.
pub fn target_place_word(t: &Target) -> String {
    match &t.place {
        Place::File => "whole file".to_string(),
        Place::Title(name) => format!("title {name}"),
        Place::Block(name) => format!("block {name}"),
    }
}

/// Says whether this run may write the target.
///
/// A chunk sent into a whole file replaces that file's content, which is a file
/// runfile owns from then on. A title or a block place names a place inside a
/// file somebody else wrote, and this run does not splice into it yet.
///
/// That gap is named rather than hidden. The README recommends title as the
/// default and a block as the override, and it is a skeleton page: the exact
/// design is still the owner's. The scan step reports every target of this kind
/// as a finding, and a run that meets one loads the chunk in place and writes
/// nothing for it, saying so.
pub fn whole_file_target(t: &Target) -> bool {
    matches!(&t.place, Place::File)
}
