//! local_source_pin.rs -- turns a (local PATH) source into a plain source:
//! url local:/absolute/folder, commit = the tree fingerprint of the folder.
//! Relative paths are taken from the directory state runs in.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Component, Path, PathBuf};

/// Folder names left out of the fingerprint and of the copy.
pub const LOCAL_SOURCE_SKIPPED_FOLDERS: &[&str] = &["compiled", "target", ".git", "node_modules"];

/// A plain source: where a package comes from and which commit to check out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub url: String,
    pub commit: String,
}

impl Source {
    pub fn new(url: impl Into<String>, commit: impl Into<String>) -> Self {
        Source {
            url: url.into(),
            commit: commit.into(),
        }
    }
}

/// A source that is just a folder on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalSource {
    pub path: String,
}

impl LocalSource {
    pub fn new(path: impl Into<String>) -> Self {
        LocalSource { path: path.into() }
    }
}

/// What a [`Spec`] points at: a local folder or a plain source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecSource {
    Local(LocalSource),
    Plain(Source),
}

/// A package specification. Only its source is rewritten here; the rest of
/// the spec travels along unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    pub source: SpecSource,
}

/// Turns `text` into an absolute folder with `.` and `..` simplified away.
fn absolute_folder(text: &str) -> String {
    let path = Path::new(text);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        match std::env::current_dir() {
            Ok(directory) => directory.join(path),
            Err(_) => path.to_path_buf(),
        }
    };
    simplify(&absolute).to_string_lossy().into_owned()
}

/// Removes `.` components and resolves `..` lexically, without touching the
/// filesystem or following symbolic links.
fn simplify(path: &Path) -> PathBuf {
    let mut simplified = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !simplified.pop() && !simplified.has_root() {
                    simplified.push(component.as_os_str());
                }
            }
            other => simplified.push(other.as_os_str()),
        }
    }
    simplified
}

/// Pins one specification: a local source becomes `local:<absolute folder>`
/// with the folder's tree fingerprint as commit; other sources are kept.
/// A spec that can name a local folder and take a pinned plain source.
/// Both the minimal spec here and the full one in spec::spec answer it, so
/// callers keep one pinning function.
pub trait LocalPinnable {
    fn local_path(&self) -> Option<&str>;
    fn set_pinned_source(&mut self, url: String, commit: String);
}

impl LocalPinnable for Spec {
    fn local_path(&self) -> Option<&str> {
        match &self.source {
            SpecSource::Local(found) => Some(&found.path),
            SpecSource::Plain(_) => None,
        }
    }

    fn set_pinned_source(&mut self, url: String, commit: String) {
        self.source = SpecSource::Plain(Source::new(url, commit));
    }
}

impl LocalPinnable for crate::spec::spec::Spec {
    fn local_path(&self) -> Option<&str> {
        match self.source() {
            crate::spec::spec::SpecSource::Local(found) => Some(found.path()),
            _ => None,
        }
    }

    fn set_pinned_source(&mut self, url: String, commit: String) {
        if let Ok(source) = crate::spec::spec::Source::new(url, commit) {
            let replacement = self.clone().with_source(crate::spec::spec::SpecSource::Git(source));
            *self = replacement;
        }
    }
}

/// Pins every local source of `specifications`, leaving git sources untouched.
pub fn pin_local_sources<T: LocalPinnable>(specifications: Vec<T>) -> Vec<T> {
    specifications
        .into_iter()
        .map(|mut specification| {
            if let Some(path) = specification.local_path().map(str::to_string) {
                let folder = absolute_folder(&path);
                specification.set_pinned_source(
                    format!("local:{folder}"),
                    tree_hash(&folder, LOCAL_SOURCE_SKIPPED_FOLDERS),
                );
            }
            specification
        })
        .collect()
}

/// The fingerprint of a folder's tree: each file's name and content in name
/// order, with `skipped_folders` left out.
fn tree_hash(folder: &str, skipped_folders: &[&str]) -> String {
    let mut hasher = DefaultHasher::new();
    hash_folder(Path::new(folder), skipped_folders, &mut hasher);
    format!("{:016x}", hasher.finish())
}

fn hash_folder(folder: &Path, skipped_folders: &[&str], hasher: &mut DefaultHasher) {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    let mut entries: Vec<fs::DirEntry> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if skipped_folders.iter().any(|skipped| *skipped == name.as_ref()) {
            continue;
        }
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        name.hash(hasher);
        let path = entry.path();
        if metadata.is_dir() {
            hash_folder(&path, skipped_folders, hasher);
        } else if metadata.is_file() {
            if let Ok(content) = fs::read(&path) {
                content.hash(hasher);
            }
        }
    }
}
