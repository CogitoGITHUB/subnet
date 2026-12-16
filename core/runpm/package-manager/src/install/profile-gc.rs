//! profile-gc.rs -- reclaiming space (G-05, DEFAULT: last 5, holds and
//! the live link are absolute): keep the newest KEEP generations, the
//! live one the profile link points at, and any generation owning a
//! currently held package; delete the rest and say exactly what went
//! and why. Generations without pruning are a disk bomb, but a pruner
//! that eats the live tree is worse.
//!
//! A profile root holds numbered generation directories
//! (`generation-<N>`), a `profile` link pointing at the live one, and a
//! `holds` file naming the packages that must survive pruning. Each
//! generation lists the packages it owns in an `owners` file.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The default number of newest generations to keep (G-05).
pub const DEFAULT_KEEP: usize = 5;

/// The operations narration knows about.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Op {
    /// Pruning the generations of a profile.
    Gc,
}

impl Op {
    /// The operation's name as it appears in narration.
    pub fn as_str(self) -> &'static str {
        match self {
            Op::Gc => "gc",
        }
    }
}

/// One generation of a profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Generation {
    /// Directory holding the generation.
    pub path: PathBuf,
    /// Monotonic number ordering the generation; higher is newer.
    pub number: u64,
}

/// A package kept alive on purpose, so the generations owning it are
/// never pruned.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hold {
    /// Name of the held package.
    pub name: String,
}

/// What one pruning pass did.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GcReport {
    /// Generations left alone, oldest first.
    pub kept: Vec<PathBuf>,
    /// Generations that were deleted, oldest first.
    pub deleted: Vec<PathBuf>,
}

/// Prunes the generations of `profile_root`, keeping the newest `keep`
/// ones, the live generation the `profile` link points at, and every
/// generation that owns a currently held package.
pub fn profile_gc<P: AsRef<Path>>(profile_root: P, keep: usize) -> io::Result<GcReport> {
    let profile_root = profile_root.as_ref();
    with_op(
        Op::Gc,
        &path_to_string(profile_root),
        &format!("generations past {keep} go, the live and held stay"),
        || {
            let generations: Vec<PathBuf> = profile_generations(profile_root)?
                .into_iter()
                .map(|generation| generation.path)
                .collect();
            let live: Option<String> = fs::canonicalize(profile_root.join("profile"))
                .ok()
                .map(|path| path_to_string(&path));
            let held_names: Vec<String> = read_holds(profile_root)?
                .into_iter()
                .map(|hold| hold.name)
                .collect();
            step(
                Op::Gc,
                "survey",
                "every generation is measured against keep, live and held",
            );

            let keeper = |generation: &Path, index: usize| -> io::Result<bool> {
                if index < keep {
                    return Ok(true);
                }
                if let Some(live) = live.as_deref() {
                    if path_to_string(generation) == live {
                        return Ok(true);
                    }
                }
                Ok(generation_owner_names(generation)?
                    .iter()
                    .any(|name| held_names.contains(name)))
            };

            let mut kept = Vec::new();
            let mut doomed = Vec::new();
            for (index, generation) in generations.iter().rev().enumerate() {
                if keeper(generation, index)? {
                    kept.push(generation.clone());
                } else {
                    doomed.push(generation.clone());
                }
            }
            kept.reverse();
            doomed.reverse();

            for generation in &doomed {
                step(
                    Op::Gc,
                    &file_name(generation),
                    "past keep, neither live nor holding a held package",
                );
                delete_directory_files(generation)?;
            }
            for generation in &kept {
                skip(
                    Op::Gc,
                    &file_name(generation),
                    "within keep, or live, or holding a held package",
                );
            }
            Ok(GcReport {
                kept,
                deleted: doomed,
            })
        },
    )
}

/// [`profile_gc`] keeping the default of [`DEFAULT_KEEP`] generations.
pub fn profile_gc_default<P: AsRef<Path>>(profile_root: P) -> io::Result<GcReport> {
    profile_gc(profile_root, DEFAULT_KEEP)
}

/// Runs `body` as one narrated operation: the operation and what it is
/// about to do are announced first, then the body narrates its steps.
pub fn with_op<T>(op: Op, detail: &str, description: &str, body: impl FnOnce() -> T) -> T {
    eprintln!("{}: {} -- {}", op.as_str(), detail, description);
    body()
}

/// Narrates one step of `op` that is about to happen.
pub fn step(op: Op, name: &str, message: &str) {
    eprintln!("{}: {}: {}", op.as_str(), name, message);
}

/// Narrates one thing `op` left alone, and why.
pub fn skip(op: Op, name: &str, message: &str) {
    eprintln!("{}: skip {}: {}", op.as_str(), name, message);
}

/// The generations of the profile at `profile_root`, oldest first.
///
/// A generation is a directory named `generation-<N>` directly under
/// the profile root; its number orders it.
pub fn profile_generations(profile_root: &Path) -> io::Result<Vec<Generation>> {
    let mut generations = Vec::new();
    for entry in fs::read_dir(profile_root)? {
        let entry = entry?;
        let Some(number) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix("generation-"))
            .and_then(|number| number.parse::<u64>().ok())
        else {
            continue;
        };
        let path = entry.path();
        if path.is_dir() {
            generations.push(Generation { path, number });
        }
    }
    generations.sort_by_key(|generation| generation.number);
    Ok(generations)
}

/// The packages `generation` owns, one per line in its `owners` file.
pub fn generation_owner_names(generation: &Path) -> io::Result<Vec<String>> {
    read_lines(&generation.join("owners"))
}

/// The packages currently held, from `<profile-root>/holds`, one name
/// per line.
pub fn read_holds(profile_root: &Path) -> io::Result<Vec<Hold>> {
    Ok(read_lines(&profile_root.join("holds"))?
        .into_iter()
        .map(|name| Hold { name })
        .collect())
}

/// Deletes `path` and, if it is a directory, everything below it.
fn delete_directory_files(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// The non-empty lines of `path`; an absent file holds nothing.
fn read_lines(path: &Path) -> io::Result<Vec<String>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The last element of `path` as a string, for narration.
fn file_name(path: &Path) -> String {
    match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path_to_string(path),
    }
}

/// `path` as a displayable string; non-UTF-8 bytes are replaced.
fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
