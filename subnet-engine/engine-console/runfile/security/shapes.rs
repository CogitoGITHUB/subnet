//! One job: the total predicates — the shapes a value may be refused for.
//!
//! Every predicate below is pure: it reads a value, answers a question about
//! its shape, and stops. No clock, no disk, no environment, and no panic — a
//! refusal is `errors`' to make, never this module's.
//!
//! The four path questions are the ones `literate/targets` already asks in its
//! own door (writable-path) and `generation/write` asks once more for the
//! document itself. They are asked in one place so every door may ask them the
//! same way.

use std::path::Path;

/// A place inside a file: the whole file, or a heading or block within it.
///
/// The Racket source uses the symbol `file` or a pair whose car is `heading`
/// or `block`; this is the nearest Rust shape for that value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The whole file.
    File,
    /// A heading inside a file.
    Heading(String),
    /// A block inside a file.
    Block(String),
}

// The convention every predicate here follows: it answers whether the value
// is refused, so `true` refuses and `false` lets the value through.
// `output_safe` below is the one exception and says so: it answers the
// writer's question, may this be written, which is the opposite way round.

/// Answers whether a path, trimmed, is empty: a value that names nothing at
/// all. A target must name one file, and this is the case where it names none.
pub fn path_names_no_file(path: &str) -> bool {
    path.trim().is_empty()
}

/// Answers whether a path ends in `/`, which is how a written target says
/// "a directory". A target is one file and never a place.
pub fn path_is_a_directory(path: &str) -> bool {
    path.trim().ends_with('/')
}

/// Answers whether any segment of a path is `..`, which is a path leaving the
/// one directory the document owns.
pub fn path_climbs_out(path: &str) -> bool {
    path.trim().split('/').any(|segment| segment == "..")
}

/// Answers whether a path names a place on the machine by its own root, so a
/// target reaches anywhere at all. A target is written beside the document.
pub fn path_is_absolute(path: &str) -> bool {
    Path::new(path.trim()).is_absolute()
}

/// The total predicate a writer asks before it writes: the path names one
/// file, it is relative, and it does not climb out. Two questions it cannot
/// answer are rules beside it: whether the target is the document itself, and
/// whether an earlier run of this document sent it.
pub fn output_safe(path: &str) -> bool {
    !path_names_no_file(path)
        && !path_is_a_directory(path)
        && !path_climbs_out(path)
        && !path_is_absolute(path)
}

/// Answers whether a target and the document are one file written two ways.
///
/// It compares the two paths once simplified and asks no device and no inode:
/// the case that costs the source is a target naming the document, and that is
/// a question about spelling, not about the disk.
pub fn target_names_the_document(target: &str, document_path: &str) -> bool {
    simplify_path(target) == simplify_path(document_path)
}

/// Lexically simplifies a path the way `simplify-path` does: drops `.` and
/// empty segments, folds `..` against a preceding ordinary segment, and keeps
/// leading `..` only in a relative path.
fn simplify_path(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut segments: Vec<&str> = Vec::new();

    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if let Some(&last) = segments.last() {
                    if last != ".." {
                        segments.pop();
                        continue;
                    }
                }
                if !absolute {
                    segments.push("..");
                }
            }
            ordinary => segments.push(ordinary),
        }
    }

    let joined = segments.join("/");
    if absolute {
        format!("/{joined}")
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

/// Answers whether a target's place is a heading or a block rather than the
/// whole file. A place names a spot inside a file somebody else wrote, and
/// this build does not splice into one: it loads the chunk in place and writes
/// nothing.
pub fn place_not_writable(place: &Place) -> bool {
    !matches!(place, Place::File)
}

/// Answers whether a declaration name has to be read out of a body the parser
/// does not read as runfile, because no registered rule covers it.
///
/// The registered declaration list is a second argument on purpose: it lives
/// above this area, and a predicate that asked for it itself would break the
/// one-way dependency.
pub fn opaque_body_reached(name: &str, registered_declarations: &[&str]) -> bool {
    !registered_declarations.contains(&name)
}

/// A write-facing predicate: one of the questions a writer passes on its way
/// to a byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteFacingPredicate {
    PathNamesNoFile,
    PathIsADirectory,
    PathClimbsOut,
    PathIsAbsolute,
    TargetNamesTheDocument,
    PlaceNotWritable,
}

impl WriteFacingPredicate {
    /// Asks this predicate about a write: the target path, the document being
    /// run, and the place the target names.
    pub fn evaluate(&self, path: &str, document_path: &str, place: &Place) -> bool {
        match self {
            WriteFacingPredicate::PathNamesNoFile => path_names_no_file(path),
            WriteFacingPredicate::PathIsADirectory => path_is_a_directory(path),
            WriteFacingPredicate::PathClimbsOut => path_climbs_out(path),
            WriteFacingPredicate::PathIsAbsolute => path_is_absolute(path),
            WriteFacingPredicate::TargetNamesTheDocument => {
                target_names_the_document(path, document_path)
            }
            WriteFacingPredicate::PlaceNotWritable => place_not_writable(place),
        }
    }
}

/// The predicates a writer passes on its way to a byte: refusing one of these
/// stops a write that would otherwise have happened.
///
/// `security` reads it to answer `state_changing` and nothing else does.
#[allow(non_upper_case_globals)]
pub const write_facing_predicates: &[WriteFacingPredicate] = &[
    WriteFacingPredicate::PathNamesNoFile,
    WriteFacingPredicate::PathIsADirectory,
    WriteFacingPredicate::PathClimbsOut,
    WriteFacingPredicate::PathIsAbsolute,
    WriteFacingPredicate::TargetNamesTheDocument,
    WriteFacingPredicate::PlaceNotWritable,
];
