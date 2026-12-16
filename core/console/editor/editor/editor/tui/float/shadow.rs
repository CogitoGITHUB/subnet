//! Background undo snapshots.
//!
//! [`shadow_note`] records edited files; a worker thread coalesces bursts of
//! edits and commits each file to a `run-undo` git branch through the shell
//! script below. [`shadow_commit_now`] commits a file immediately.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a file has to stay untouched before it is committed.
const QUIET_MS: u128 = 500;

/// How often the worker wakes up to look for work.
const WORKER_TICK: Duration = Duration::from_millis(250);

const COMMIT_SCRIPT: &str = r#"fail() { echo "$1" >&2; }
g() { git -c commit.gpgsign=false -c user.name=run-undo -c user.email=run-undo@localhost "$@"; }
f="$1"
cd "$(dirname "$f")" || exit 0
info=$(git rev-parse --absolute-git-dir --show-toplevel --show-prefix --symbolic-full-name HEAD 2>/dev/null) || exit 0
gitdir=$(printf "%s\n" "$info" | sed -n 1p)
top=$(printf "%s\n" "$info" | sed -n 2p)
prefix=$(printf "%s\n" "$info" | sed -n 3p)
head=$(printf "%s\n" "$info" | sed -n 4p)
if [ "$head" = "refs/heads/run-undo" ]; then fail "HEAD is on run-undo, no undo commit was made"; exit 0; fi
cd "$top" || exit 0
rel="$prefix$(basename "$f")"
idx="$gitdir/run-undo-index-$$"
curf="$gitdir/run-undo-cur-$2"
gi() { GIT_INDEX_FILE="$idx" git -c commit.gpgsign=false -c user.name=run-undo -c user.email=run-undo@localhost "$@"; }
work() {
  tip=$(git rev-parse --verify -q "refs/heads/run-undo^{commit}")
  cur=""
  if [ -f "$curf" ]; then cur=$(cat "$curf"); fi
  parent="$tip"
  if [ -n "$cur" ] && git cat-file -e "$cur^{commit}" 2>/dev/null; then parent="$cur"; fi
  if [ -n "$parent" ]; then gi read-tree "$parent" || { fail "read-tree failed"; return; }; fi
  blob=$(git hash-object -w --no-filters -- "$f") || { fail "hash-object failed"; return; }
  gi update-index --add --cacheinfo 100644 "$blob" "$rel" || { fail "update-index failed"; return; }
  tree=$(gi write-tree) || { fail "write-tree failed"; return; }
  if [ -n "$parent" ]; then old=$(git rev-parse "$parent^{tree}"); else old=$(git hash-object -t tree /dev/null); fi
  if [ "$tree" = "$old" ]; then
    if [ -n "$parent" ]; then printf "%s\n" "$parent" > "$curf"; fi
    return
  fi
  stat=$(git diff --no-ext-diff --shortstat "$old" "$tree" -- "$rel")
  ins=$(printf "%s" "$stat" | sed -n "s/.* \([0-9][0-9]*\) insertion.*/\1/p")
  del=$(printf "%s" "$stat" | sed -n "s/.* \([0-9][0-9]*\) deletion.*/\1/p")
  msg="$(basename "$f"): +${ins:-0} -${del:-0} lines"
  if [ -n "$parent" ]; then new=$(g commit-tree "$tree" -p "$parent" -m "$msg"); else new=$(g commit-tree "$tree" -m "$msg"); fi
  if [ -z "$new" ]; then fail "commit-tree failed"; return; fi
  if [ -n "$tip" ] && ! git merge-base --is-ancestor "$tip" "$new" 2>/dev/null; then
    git update-ref "refs/run-undo-old/$tip" "$tip" || fail "old tip ref failed"
  fi
  g update-ref -m run-undo refs/heads/run-undo "$new" "${tip:-0000000000000000000000000000000000000000}" || { fail "update-ref failed"; return; }
  printf "%s\n" "$new" > "$curf"
}
work
rm -f "$idx"
"#;

/// Files waiting to be committed, plus the worker that will commit them.
struct State {
    pending: HashSet<String>,
    last_note: u128,
    worker: Option<thread::JoinHandle<()>>,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(State {
            pending: HashSet::new(),
            last_note: 0,
            worker: None,
        })
    })
}

fn lock_state() -> MutexGuard<'static, State> {
    state()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    fs::metadata(path)
        .map(|meta| meta.is_file() && (meta.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn sh_exe() -> Option<&'static Path> {
    static SH: OnceLock<Option<PathBuf>> = OnceLock::new();
    SH.get_or_init(|| find_executable("sh")).as_deref()
}

fn nice_exe() -> Option<&'static Path> {
    static NICE: OnceLock<Option<PathBuf>> = OnceLock::new();
    NICE.get_or_init(|| find_executable("nice")).as_deref()
}

/// Turns a path into a string usable as part of the per-file index name.
pub fn shadow_key(full: &str) -> String {
    full.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

fn complete_path(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn log_error(text: &str) {
    let Some(home) = env::var_os("HOME") else {
        return;
    };
    let path = PathBuf::from(home).join(".run-undo-error.txt");
    if let Ok(mut file) = fs::File::create(path) {
        let _ = file.write_all(text.as_bytes());
        let _ = file.write_all(b"\n");
    }
}

fn slurp(mut reader: impl Read) -> String {
    let mut bytes = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => bytes.extend_from_slice(&buf[..n]),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn commit_file(full: &Path) -> io::Result<()> {
    let Some(sh) = sh_exe() else {
        return Ok(());
    };
    if !full.exists() || !full.is_absolute() {
        return Ok(());
    }

    let key = shadow_key(&full.to_string_lossy());
    let mut command = match nice_exe() {
        Some(nice) => {
            let mut command = Command::new(nice);
            command.arg("-n").arg("19").arg(sh);
            command
        }
        None => Command::new(sh),
    };
    command
        .arg("-c")
        .arg(COMMIT_SCRIPT)
        .arg("run-undo")
        .arg(full)
        .arg(key)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command.spawn()?;
    drop(child.stdin.take());

    // Drain both pipes concurrently so a chatty child cannot deadlock on a
    // full pipe buffer.
    let stdout = child.stdout.take().map(|out| thread::spawn(move || slurp(out)));
    let stderr = child.stderr.take().map(|err| thread::spawn(move || slurp(err)));

    let _ = child.wait();
    let _ = stdout.and_then(|handle| handle.join().ok());
    let stderr = stderr
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();

    if stderr.chars().any(|c| c != ' ' && c != '\r' && c != '\n') {
        log_error(&stderr);
    }
    Ok(())
}

static COMMIT_LOCK: Mutex<()> = Mutex::new(());

fn commit_safe(full: &Path) {
    let _guard = COMMIT_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Err(err) = commit_file(full) {
        log_error(&err.to_string());
    }
}

fn run_worker() {
    loop {
        thread::sleep(WORKER_TICK);

        let due = {
            let mut state = lock_state();
            if now_ms().saturating_sub(state.last_note) < QUIET_MS {
                None
            } else {
                let files: Vec<String> = state.pending.drain().collect();
                if files.is_empty() {
                    state.worker = None;
                }
                Some(files)
            }
        };

        match due {
            None => {}
            Some(files) if files.is_empty() => return,
            Some(files) => {
                for file in files {
                    commit_safe(Path::new(&file));
                }
            }
        }
    }
}

/// Queues a file to be committed once edits settle down.
pub fn shadow_note(file: impl AsRef<Path>) {
    if sh_exe().is_none() || env::var_os("CONSOLE_NO_UNDO").is_some() {
        return;
    }

    let full = complete_path(file.as_ref());
    let mut state = lock_state();
    state.pending.insert(full.to_string_lossy().into_owned());
    state.last_note = now_ms();
    if state.worker.is_none() {
        state.worker = Some(thread::spawn(run_worker));
    }
}

/// Commits a file right away.
pub fn shadow_commit_now(file: impl AsRef<Path>) {
    if sh_exe().is_none() || env::var_os("CONSOLE_NO_UNDO").is_some() {
        return;
    }
    commit_safe(&complete_path(file.as_ref()));
}
