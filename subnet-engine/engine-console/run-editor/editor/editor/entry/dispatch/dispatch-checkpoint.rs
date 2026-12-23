//! Checkpoint, rollback and stop-switch console verbs.
//!
//! Rust translation of `entry/dispatch/dispatch-checkpoint.rkt` (std only).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Where a project keeps its checkpoints, relative to the project root.
const CHECKPOINT_DIR: &str = ".checkpoints";

/// The stop switch: a file shared by every agent session of a project.
const STOP_SWITCH: &str = ".stop-switch";

/// Write one line to the console.
fn print_line(line: &str) {
    println!("{line}");
}

/// Make `path` absolute against the current directory.
///
/// Nearest Rust form of Racket's `path->complete-path`.
fn complete_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Outcome of a rollback: `Ok` is the commit the tree moved back to, `Err` is why it was
/// refused.
type RollbackAnswer = Result<String, String>;

/// FNV-1a, used to fold a reason into a checkpoint's name.
fn fnv1a(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Copy the tree at `from` into `to`, leaving out `skip` (the checkpoint store itself).
fn copy_tree(from: &Path, to: &Path, skip: Option<&Path>) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        if skip == Some(path.as_path()) {
            continue;
        }
        let target = to.join(entry.file_name());
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            let link = fs::read_link(&path)?;
            if target.symlink_metadata().is_ok() {
                fs::remove_file(&target)?;
            }
            make_symlink(&link, &target)?;
        } else if meta.is_dir() {
            copy_tree(&path, &target, skip)?;
        } else {
            fs::copy(&path, &target)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn make_symlink(link: &Path, target: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(link, target)
}

#[cfg(not(unix))]
fn make_symlink(link: &Path, target: &Path) -> io::Result<()> {
    if link.is_file() {
        fs::copy(link, target).map(|_| ())
    } else {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "symlinks are not supported on this platform",
        ))
    }
}

/// Remove every entry of `dir` except `keep`.
fn remove_except(dir: &Path, keep: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path == keep {
            continue;
        }
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() && !meta.file_type().is_symlink() {
            fs::remove_dir_all(&path)?;
        } else {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// Snapshot the project tree at `root` under `.checkpoints/<commit>`, with `why` recorded.
///
/// Returns the commit name, or `None` when no reason was given.
fn checkpoint(root: PathBuf, why: &str) -> Option<String> {
    if why.trim().is_empty() {
        return None;
    }
    let store = root.join(CHECKPOINT_DIR);
    fs::create_dir_all(&store).ok()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let commit = format!(
        "{}-{:09}-{:016x}",
        now.as_secs(),
        now.subsec_nanos(),
        fnv1a(why)
    );
    let dir = store.join(&commit);
    fs::create_dir_all(&dir).ok()?;
    copy_tree(&root, &dir.join("tree"), Some(&store)).ok()?;
    fs::write(dir.join("why"), why).ok()?;
    fs::write(dir.join("root"), root.display().to_string()).ok()?;
    fs::write(store.join("latest"), &commit).ok()?;
    Some(commit)
}

/// Move the project tree at `root` back to `commit`, or to the last checkpoint when `commit`
/// is empty.
fn rollback(root: PathBuf, commit: &str) -> RollbackAnswer {
    let store = root.join(CHECKPOINT_DIR);
    let commit = if commit.is_empty() {
        fs::read_to_string(store.join("latest"))
            .map_err(|err| format!("no checkpoint to roll back to: {err}"))?
            .trim()
            .to_string()
    } else {
        commit.to_string()
    };
    let tree = store.join(&commit).join("tree");
    if !tree.is_dir() {
        return Err(format!("no checkpoint named {commit}"));
    }
    remove_except(&root, &store).map_err(|err| format!("could not clear the tree: {err}"))?;
    copy_tree(&tree, &root, Some(&store))
        .map_err(|err| format!("could not restore the checkpoint: {err}"))?;
    Ok(commit)
}

/// Path of the stop switch for the project in the current directory.
fn stop_switch() -> PathBuf {
    PathBuf::from(STOP_SWITCH)
}

/// Throw the stop switch: every agent session for this project stops.
fn throw_switch() {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let _ = fs::write(
        stop_switch(),
        format!("thrown by pid {} at {now}\n", std::process::id()),
    );
}

/// Clear the stop switch: the agent sessions may run again.
fn clear_switch() {
    match fs::remove_file(stop_switch()) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => eprintln!("could not clear the stop switch: {err}"),
    }
}

/// Whether the stop switch is thrown.
fn stopped() -> bool {
    stop_switch().exists()
}

/// `checkpoint-verb`: make a checkpoint of `root` with `why`.
pub fn checkpoint_verb(args: &[String]) {
    let root = args.first().map(String::as_str).unwrap_or(".");
    let why = if args.len() > 1 {
        args[1..].join(" ")
    } else {
        String::new()
    };
    match checkpoint(complete_path(Path::new(root)), &why) {
        Some(made) => print_line(&format!("checkpoint: {made}")),
        None => print_line("a checkpoint needs a why: say what the agent was about to do"),
    }
}

/// `rollback-verb`: move `root` back to `commit` (or the last checkpoint).
pub fn rollback_verb(args: &[String]) {
    let root = args.first().map(String::as_str).unwrap_or(".");
    let commit = args.get(1).map(String::as_str).unwrap_or("");
    match rollback(complete_path(Path::new(root)), commit) {
        Ok(commit) => print_line(&format!("the tree is back at {commit}")),
        Err(reason) => print_line(&format!("the rollback was refused: {reason}")),
    }
}

/// `stop-verb`: throw, clear or report the project's stop switch.
pub fn stop_verb(args: &[String]) {
    let what = args.first().map(String::as_str).unwrap_or("stop");
    match what {
        "stop" => {
            throw_switch();
            print_line("the stop switch is thrown: every agent session for this project stops");
        }
        "start" => {
            clear_switch();
            print_line("the stop switch is cleared: the agent sessions may run again");
        }
        _ => {
            print_line(&format!(
                "the stop switch is {}",
                if stopped() { "thrown" } else { "clear" }
            ));
        }
    }
}
