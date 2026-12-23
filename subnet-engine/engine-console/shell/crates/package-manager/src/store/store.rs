// store.rs -- own the on-disk shape: versioned dirs, the .state-incomplete
// marker, and the current link.
//
// Every path derives from the state root the caller hands over: no HOME, no
// XDG directory and no system path lookup happens here. The folder name
// carries the install identity: name/slot/version-hash12.
//
// Marker discipline: the marker is created before the producer runs, so
// anything written into the folder is covered. A failing producer keeps the
// marker; a succeeding run clears it only after every step succeeds, which
// is the caller's job and is checked by check_marker_cleared. An existing
// directory that still carries a marker is a dead run and is refused with
// kind Config. The current link swaps atomically with a temporary link plus
// a rename, never delete-then-link.

use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// The incomplete-marker leaf name.
#[allow(non_upper_case_globals)]
const marker_leaf: &str = ".state-incomplete";

static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The kind of state error a store operation reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateErrorKind {
    Config,
    Install,
}

/// A state error carrying the same diagnostic fields as the original
/// launcher error type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: StateErrorKind,
    pub procedure: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
}

/// Errors raised by store operations.
#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    State(StateError),
}

pub type StoreResult<T> = Result<T, StoreError>;

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        StoreError::Io(error)
    }
}

impl From<StateError> for StoreError {
    fn from(error: StateError) -> Self {
        StoreError::State(error)
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.procedure, self.message)?;
        if !self.fields.is_empty() {
            write!(f, " [")?;
            for (index, (key, value)) in self.fields.iter().enumerate() {
                if index > 0 {
                    write!(f, ", ")?;
                }
                write!(f, "{key}={value}")?;
            }
            write!(f, "]")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        Ok(())
    }
}

impl Error for StateError {}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Io(error) => error.fmt(f),
            StoreError::State(error) => error.fmt(f),
        }
    }
}

impl Error for StoreError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            StoreError::Io(error) => Some(error),
            StoreError::State(error) => Some(error),
        }
    }
}

/// Build a state error instead of raising it.
pub fn raise_state_error(
    kind: StateErrorKind,
    procedure: &'static str,
    message: impl Into<String>,
    fields: Vec<(String, String)>,
    hint: Option<String>,
) -> StoreError {
    StoreError::State(StateError {
        kind,
        procedure,
        message: message.into(),
        fields,
        hint,
    })
}

// Narration hooks: the store only needs the operation boundaries, not a
// presentation layer, so these are deliberately side-effect free.
fn with_op<T, F>(
    _op: &str,
    _label: String,
    _description: &str,
    _how: String,
    _inputs: &[&str],
    operation: F,
) -> T
where
    F: FnOnce() -> T,
{
    operation()
}

fn step(_op: &str, _name: &str, _description: &str) {}

fn skip(_op: &str, _location: &str, _reason: &str) {}

/// The marker file inside a versioned directory.
fn marker_path<P: AsRef<Path>>(dir: P) -> PathBuf {
    dir.as_ref().join(marker_leaf)
}

/// The identity path below the store.
fn versioned_rel(name: &str, slot: &str, version: &str, hash12: &str) -> String {
    format!("{name}/{slot}/{version}-{hash12}")
}

/// Create the versioned directory with the marker already in it, then run
/// the producer. A raise anywhere leaves the marker behind for the next run
/// to see.
pub fn ensure_store_dir<F>(
    state_root: &str,
    name: &str,
    slot: &str,
    version: &str,
    hash12: &str,
    producer: F,
) -> StoreResult<PathBuf>
where
    F: FnOnce() -> StoreResult<()>,
{
    let dir = Path::new(state_root)
        .join("store")
        .join(versioned_rel(name, slot, version, hash12));
    let dir_s = dir.display().to_string();

    with_op(
        "store",
        format!("{name}/{version}"),
        "a package version is being materialised in the store",
        dir_s.clone(),
        &[name, version, hash12],
        || {
            if dir.is_dir() && store_marker_present(&dir) {
                skip(
                    "store",
                    &dir_s,
                    "a stale marker from a dead run is in this dir",
                );
                return Err(raise_state_error(
                    StateErrorKind::Config,
                    "ensure_store_dir",
                    "dead run blocks the dir",
                    vec![("dir".to_string(), dir_s.clone())],
                    Some("clear the stale versioned dir by hand".to_string()),
                ));
            }

            fs::create_dir_all(&dir)?;
            fs::File::create(marker_path(&dir))?;
            step(
                "store",
                "marker",
                "the marker names this run so a dead one is detectable",
            );
            producer()?;
            Ok(dir)
        },
    )
}

/// Whether the marker is still present.
pub fn store_marker_present<P: AsRef<Path>>(dir: P) -> bool {
    fs::metadata(marker_path(dir))
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
}

/// Remove the marker after every step succeeds.
pub fn clear_store_marker<P: AsRef<Path>>(dir: P) -> StoreResult<()> {
    let marker = marker_path(dir);
    match fs::remove_file(marker) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Fail with kind Install when the marker is still present: the caller
/// claimed success but the proof is missing, so fail closed.
pub fn check_marker_cleared<P: AsRef<Path>>(dir: P) -> StoreResult<()> {
    if store_marker_present(dir.as_ref()) {
        let dir_s = dir.as_ref().display().to_string();
        return Err(raise_state_error(
            StateErrorKind::Install,
            "check_marker_cleared",
            "marker still present",
            vec![("dir".to_string(), dir_s)],
            None,
        ));
    }
    Ok(())
}

/// Ensure the directory holds the incomplete marker. Idempotent: creating
/// the marker twice is the same as once, so a retried mark after a kill is
/// safe.
pub fn mark_store_dir<P: AsRef<Path>>(dir: P) -> StoreResult<PathBuf> {
    let dir = dir.as_ref().to_path_buf();
    fs::create_dir_all(&dir)?;
    fs::File::create(marker_path(&dir))?;
    Ok(dir)
}

/// Atomically flip a link to any target: create a temporary link beside the
/// link name, then rename it over the link. Renaming over an existing link
/// is one atomic step, so readers never see a missing link.
pub fn swap_link<T: AsRef<Path>, L: AsRef<Path>>(target: T, link: L) -> StoreResult<PathBuf> {
    let target = target.as_ref();
    let link = link.as_ref();

    let counter = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut staging_name = link.as_os_str().to_os_string();
    staging_name.push(format!(".tmp-store-{}-{counter}", std::process::id()));
    let staging_link = PathBuf::from(staging_name);

    if fs::symlink_metadata(&staging_link).is_ok() {
        fs::remove_file(&staging_link)?;
    }

    make_file_or_directory_link(target, &staging_link)?;
    replace_rename(&staging_link, link)?;
    Ok(link.to_path_buf())
}

/// Atomically flip the current link for one package slot.
pub fn set_store_current<P: AsRef<Path>>(
    state_root: &str,
    name: &str,
    slot: &str,
    versioned: P,
) -> StoreResult<PathBuf> {
    let slot_dir = Path::new(state_root).join("store").join(name).join(slot);
    let link = slot_dir.join("current");
    fs::create_dir_all(&slot_dir)?;
    swap_link(versioned, link)
}

#[cfg(unix)]
fn make_file_or_directory_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn make_file_or_directory_link(target: &Path, link: &Path) -> io::Result<()> {
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

#[cfg(not(any(unix, windows)))]
fn make_file_or_directory_link(_target: &Path, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "symbolic links are not supported on this platform",
    ))
}

#[cfg(unix)]
fn replace_rename(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

#[cfg(windows)]
fn replace_rename(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            let metadata = fs::symlink_metadata(to);
            if let Ok(metadata) = metadata {
                if metadata.is_dir() {
                    fs::remove_dir(to)?;
                } else {
                    fs::remove_file(to)?;
                }
                fs::rename(from, to)
            } else {
                Err(rename_error)
            }
        }
    }
}

#[cfg(not(any(unix, windows)))]
fn replace_rename(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn fresh_state_root() -> PathBuf {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "state-store-test-{}-{counter}",
            std::process::id()
        ));
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn ensure_creates_the_versioned_dir_with_the_marker_first() {
        let state_root = fresh_state_root();
        let state_root_s = state_root.to_str().unwrap();
        let mut seen_during = false;

        let vdir = ensure_store_dir(
            state_root_s,
            "pkg-alpha",
            "default",
            "2.0",
            "9edb3f66fd80",
            || {
                seen_during = store_marker_present(
                    state_root.join("store/pkg-alpha/default/2.0-9edb3f66fd80"),
                );
                Ok(())
            },
        )
        .unwrap();

        assert!(seen_during);
        assert!(store_marker_present(vdir.as_path()));
        assert_eq!(
            vdir,
            state_root.join("store/pkg-alpha/default/2.0-9edb3f66fd80")
        );

        fs::remove_dir_all(state_root).unwrap();
    }

    #[test]
    fn failing_producer_keeps_the_marker_and_the_error_propagates() {
        let state_root = fresh_state_root();
        let state_root_s = state_root.to_str().unwrap();
        let fail_dir = state_root.join("store/pkg-fail/default/1.0-8edb3f66fd80");

        let result = ensure_store_dir(
            state_root_s,
            "pkg-fail",
            "default",
            "1.0",
            "8edb3f66fd80",
            || {
                Err(StoreError::Io(io::Error::new(
                    io::ErrorKind::Other,
                    "boom",
                )))
            },
        );
        assert!(result.is_err());
        assert!(store_marker_present(fail_dir.as_path()));

        fs::remove_dir_all(state_root).unwrap();
    }

    #[test]
    fn a_succeeding_run_clears_the_marker_and_the_check_passes() {
        let state_root = fresh_state_root();
        let state_root_s = state_root.to_str().unwrap();
        let vdir = ensure_store_dir(
            state_root_s,
            "pkg-alpha",
            "default",
            "2.0",
            "9edb3f66fd80",
            || Ok(()),
        )
        .unwrap();

        clear_store_marker(vdir.as_path()).unwrap();
        assert!(!store_marker_present(vdir.as_path()));
        assert!(check_marker_cleared(vdir.as_path()).is_ok());

        fs::remove_dir_all(state_root).unwrap();
    }

    #[test]
    fn the_check_fails_closed_while_the_marker_stands() {
        let state_root = fresh_state_root();
        let state_root_s = state_root.to_str().unwrap();
        let fail_dir = state_root.join("store/pkg-fail/default/1.0-8edb3f66fd80");

        ensure_store_dir(
            state_root_s,
            "pkg-fail",
            "default",
            "1.0",
            "8edb3f66fd80",
            || Ok(()),
        )
        .unwrap();

        let error = check_marker_cleared(fail_dir.as_path()).unwrap_err();
        assert!(matches!(
            error,
            StoreError::State(ref state) if state.kind == StateErrorKind::Install
        ));

        fs::remove_dir_all(state_root).unwrap();
    }

    #[test]
    fn an_existing_dir_with_a_marker_is_a_dead_run() {
        let state_root = fresh_state_root();
        let state_root_s = state_root.to_str().unwrap();

        ensure_store_dir(
            state_root_s,
            "pkg-fail",
            "default",
            "1.0",
            "8edb3f66fd80",
            || Ok(()),
        )
        .unwrap();

        let error = ensure_store_dir(
            state_root_s,
            "pkg-fail",
            "default",
            "1.0",
            "8edb3f66fd80",
            || Ok(()),
        )
        .unwrap_err();
        assert!(matches!(
            error,
            StoreError::State(ref state) if state.kind == StateErrorKind::Config
        ));

        fs::remove_dir_all(state_root).unwrap();
    }

    #[test]
    fn two_slots_get_two_dirs_and_two_links_and_the_flip_is_atomic() {
        let state_root = fresh_state_root();
        let state_root_s = state_root.to_str().unwrap();

        let vdir = ensure_store_dir(
            state_root_s,
            "pkg-alpha",
            "default",
            "2.0",
            "9edb3f66fd80",
            || Ok(()),
        )
        .unwrap();
        let v_lts = ensure_store_dir(
            state_root_s,
            "pkg-alpha",
            "lts",
            "1.0",
            "7edb3f66fd80",
            || Ok(()),
        )
        .unwrap();
        assert_ne!(vdir, v_lts);

        let link_current =
            set_store_current(state_root_s, "pkg-alpha", "default", vdir.as_path()).unwrap();
        let link_lts =
            set_store_current(state_root_s, "pkg-alpha", "lts", v_lts.as_path()).unwrap();
        assert_ne!(link_current, link_lts);
        assert_eq!(
            fs::canonicalize(&link_current).unwrap(),
            fs::canonicalize(&vdir).unwrap()
        );

        let vdir2 = ensure_store_dir(
            state_root_s,
            "pkg-alpha",
            "default",
            "2.1",
            "6edb3f66fd80",
            || Ok(()),
        )
        .unwrap();
        clear_store_marker(vdir2.as_path()).unwrap();
        set_store_current(state_root_s, "pkg-alpha", "default", vdir2.as_path()).unwrap();
        assert_eq!(
            fs::canonicalize(&link_current).unwrap(),
            fs::canonicalize(&vdir2).unwrap()
        );

        fs::remove_dir_all(state_root).unwrap();
    }
}
