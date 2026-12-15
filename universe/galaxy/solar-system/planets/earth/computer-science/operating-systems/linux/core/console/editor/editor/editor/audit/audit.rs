//! Audit trail of files changed between checkpoints.
//!
//! Rust translation of `audit.rkt` (std only).

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// `audit-dir`: where the audit state lives.
pub static AUDIT_DIR: LazyLock<PathBuf> = LazyLock::new(|| state_dir().join("audit"));

/// `audit-log`: the JSON-lines file of marks.
pub static AUDIT_LOG: LazyLock<PathBuf> = LazyLock::new(|| AUDIT_DIR.join("marks.jsonl"));

/// One audit mark.
///
/// Racket represents a mark as a hash; a struct is the idiomatic Rust shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub path: String,
    pub who: String,
    pub session: Option<String>,
    pub checkpoint: String,
    pub utc: String,
    pub hash_before: String,
    pub hash_after: String,
}

/// Builds a mark for `path`, with the file hashes before and after a change.
pub fn make_mark(path: &Path, who: &str, session_id: Option<&str>, checkpoint: &str) -> Mark {
    Mark {
        path: path.to_string_lossy().into_owned(),
        who: who.to_owned(),
        session: session_id.map(str::to_owned),
        checkpoint: checkpoint.to_owned(),
        utc: utc_now(),
        hash_before: file_hash_at(checkpoint, path),
        hash_after: file_hash(path),
    }
}

/// Appends `mark` to the audit log and returns it.
pub fn write_mark(mark: Mark) -> io::Result<Mark> {
    ensure_dir(AUDIT_DIR.as_path())?;
    // Racket's output port is a std::fs::File opened in append mode here.
    let mut log = OpenOptions::new()
        .append(true)
        .create(true)
        .open(AUDIT_LOG.as_path())?;
    writeln!(log, "{}", mark_to_json(&mark))?;
    Ok(mark)
}

/// Reads every mark from the audit log; malformed lines are skipped, as
/// `with-handlers` does in Racket.
pub fn audit_marks() -> io::Result<Vec<Mark>> {
    if !AUDIT_LOG.exists() {
        return Ok(Vec::new());
    }
    // Racket's input port is a std::io::BufRead here.
    Ok(read_lines(AUDIT_LOG.as_path())?
        .iter()
        .filter_map(|line| parse_mark(line))
        .collect())
}

fn read_lines(path: &Path) -> io::Result<Vec<String>> {
    let file = File::open(path)?;
    BufReader::new(file).lines().collect()
}

/// Writes a mark for every file changed since `checkpoint`, labelled
/// "agent" when the agent reported it and "external" otherwise.
pub fn observe_changes(
    root: &Path,
    checkpoint: &str,
    client: &dyn Client,
    session_id: Option<&str>,
) -> io::Result<Vec<Mark>> {
    let reported = agent_reported_files(client, session_id);
    let mut marks = Vec::new();
    for path in changed_files(root, checkpoint) {
        let who = if reported
            .iter()
            .any(|file| file.as_path() == Path::new(path.as_str()))
        {
            "agent"
        } else {
            "external"
        };
        marks.push(write_mark(make_mark(
            &root.join(path.as_str()),
            who,
            session_id,
            checkpoint,
        ))?);
    }
    Ok(marks)
}

/// Files the agent asked to touch in `session_id`, without duplicates.
pub fn agent_reported_files(client: &dyn Client, session_id: Option<&str>) -> Vec<PathBuf> {
    let Some(session_id) = session_id else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = client
        .permissions(session_id)
        .into_iter()
        .flat_map(|ask| ask.files())
        .collect();
    let mut seen = HashSet::new();
    files.retain(|file| seen.insert(file.clone()));
    files
}

/// Files changed since `checkpoint`: tracked changes plus untracked files.
pub fn changed_files(root: &Path, checkpoint: &str) -> Vec<String> {
    if checkpoint.is_empty() || !git_ok(root, &["cat-file", "-e", checkpoint]) {
        return Vec::new();
    }
    let mut files = changed_tracked(root, checkpoint);
    files.extend(untracked_files(root));
    files
}

fn changed_tracked(root: &Path, checkpoint: &str) -> Vec<String> {
    run_git(root, &["diff", "--name-only", checkpoint])
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Git hash of `path`'s current contents, or "" when it does not exist.
pub fn file_hash(path: &Path) -> String {
    if !path.exists() {
        return String::new();
    }
    let root = tree_root(path);
    let full = complete_path(path);
    run_git(&root, &["hash-object", full.to_string_lossy().as_ref()])
        .trim()
        .to_owned()
}

/// Git hash of `path` at `checkpoint`, or "" when unavailable.
pub fn file_hash_at(checkpoint: &str, path: &Path) -> String {
    if checkpoint.is_empty() || !path.exists() {
        return String::new();
    }
    let root = tree_root(path);
    let spec = format!("{}:{}", checkpoint, path_relative(path));
    run_git(&root, &["rev-parse", spec.as_str()])
        .trim()
        .to_owned()
}

/// `path` relative to its tree root, or the full path when it is not under
/// the root.
pub fn path_relative(path: &Path) -> String {
    let root = simplify_path(&tree_root(path));
    let root_text = format!("{}/", root.to_string_lossy());
    let full = simplify_path(&complete_path(path))
        .to_string_lossy()
        .into_owned();
    if starts_with(&full, &root_text) {
        full[root_text.len()..].to_owned()
    } else {
        full
    }
}

fn starts_with(text: &str, prefix: &str) -> bool {
    text.starts_with(prefix)
}

/// `path->complete-path`: makes `path` absolute against the current directory.
fn complete_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

/// `simplify-path`: lexically drops "." components and collapses "..".
fn simplify_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() && !out.has_root() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// JSON
//
// Racket gets these from `racket/json`; std has no JSON support, so the mark
// encoding and the small flat-object decoder it needs live here.
// ---------------------------------------------------------------------------

fn mark_to_json(mark: &Mark) -> String {
    let session = match &mark.session {
        Some(session) => format!("\"{}\"", json_escape(session)),
        None => "null".to_owned(),
    };
    format!(
        concat!(
            "{{\"path\":\"{}\",\"who\":\"{}\",\"session\":{},",
            "\"checkpoint\":\"{}\",\"utc\":\"{}\",",
            "\"hash-before\":\"{}\",\"hash-after\":\"{}\"}}"
        ),
        json_escape(&mark.path),
        json_escape(&mark.who),
        session,
        json_escape(&mark.checkpoint),
        json_escape(&mark.utc),
        json_escape(&mark.hash_before),
        json_escape(&mark.hash_after),
    )
}

fn json_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out
}

/// Decodes one mark object; `None` on anything malformed, like the exception
/// handler in `audit-marks`.
fn parse_mark(line: &str) -> Option<Mark> {
    let bytes = line.as_bytes();
    let mut index = 0;
    skip_ws(bytes, &mut index);
    expect(bytes, &mut index, b'{')?;

    let mut fields: HashMap<String, Option<String>> = HashMap::new();
    loop {
        skip_ws(bytes, &mut index);
        if peek(bytes, index) == Some(b'}') {
            index += 1;
            break;
        }
        let key = parse_string(bytes, &mut index)?;
        skip_ws(bytes, &mut index);
        expect(bytes, &mut index, b':')?;
        skip_ws(bytes, &mut index);

        let value = if peek(bytes, index) == Some(b'n') {
            if line[index..].starts_with("null") {
                index += 4;
                None
            } else {
                return None;
            }
        } else {
            Some(parse_string(bytes, &mut index)?)
        };
        fields.insert(key, value);

        skip_ws(bytes, &mut index);
        match peek(bytes, index) {
            Some(b',') => index += 1,
            Some(b'}') => {
                index += 1;
                break;
            }
            _ => return None,
        }
    }

    skip_ws(bytes, &mut index);
    if index != bytes.len() {
        return None;
    }

    Some(Mark {
        path: fields.remove("path").flatten()?,
        who: fields.remove("who").flatten()?,
        session: fields.remove("session")?,
        checkpoint: fields.remove("checkpoint").flatten()?,
        utc: fields.remove("utc").flatten()?,
        hash_before: fields.remove("hash-before").flatten()?,
        hash_after: fields.remove("hash-after").flatten()?,
    })
}

fn skip_ws(bytes: &[u8], index: &mut usize) {
    while let Some(&byte) = bytes.get(*index) {
        if byte == b' ' || byte == b'\t' || byte == b'\r' || byte == b'\n' {
            *index += 1;
        } else {
            break;
        }
    }
}

fn peek(bytes: &[u8], index: usize) -> Option<u8> {
    bytes.get(index).copied()
}

fn expect(bytes: &[u8], index: &mut usize, expected: u8) -> Option<()> {
    if bytes.get(*index) == Some(&expected) {
        *index += 1;
        Some(())
    } else {
        None
    }
}

fn parse_string(bytes: &[u8], index: &mut usize) -> Option<String> {
    if bytes.get(*index) != Some(&b'"') {
        return None;
    }
    *index += 1;

    let mut out = String::new();
    let mut start = *index;
    while *index < bytes.len() {
        match bytes[*index] {
            b'"' => {
                out.push_str(std::str::from_utf8(&bytes[start..*index]).ok()?);
                *index += 1;
                return Some(out);
            }
            b'\\' => {
                out.push_str(std::str::from_utf8(&bytes[start..*index]).ok()?);
                *index += 1;
                let escape = *bytes.get(*index)?;
                *index += 1;
                match escape {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = std::str::from_utf8(bytes.get(*index..*index + 4)?).ok()?;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        *index += 4;
                        out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                    }
                    _ => return None,
                }
                start = *index;
            }
            _ => *index += 1,
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Host services
//
// In Racket these come from the modules this file requires (checkpoint,
// machine/directories-shared, narration/events-shared and the opencode
// adapter). They are reimplemented here with std only.
// ---------------------------------------------------------------------------

/// `state-dir`: the editor's state directory.
///
/// Follows the XDG base directory spec: `$XDG_STATE_HOME/editor`, or
/// `~/.local/state/editor` when the variable is unset.
fn state_dir() -> PathBuf {
    if let Some(dir) = env::var_os("XDG_STATE_HOME").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir).join("editor");
    }
    if let Some(home) = env::var_os("HOME").filter(|home| !home.is_empty()) {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("editor");
    }
    env::temp_dir().join("editor")
}

/// `utc-now`: the current UTC time as an ISO 8601 timestamp
/// (`YYYY-MM-DDTHH:MM:SSZ`).
fn utc_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    format_utc(seconds)
}

fn format_utc(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = rest / 3_600;
    let minute = (rest % 3_600) / 60;
    let second = rest % 60;
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, month, day, hour, minute, second
    )
}

/// Days since the Unix epoch to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

/// `ensure-dir`: creates `dir` and its parents when missing.
fn ensure_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

fn git_command(root: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(root);
    command
}

/// `git-ok?`: whether `git args` succeeds in `root`.
fn git_ok(root: &Path, args: &[&str]) -> bool {
    git_command(root)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// `run-git`: the standard output of `git args` in `root`, or "" when git
/// fails.
fn run_git(root: &Path, args: &[&str]) -> String {
    match git_command(root).args(args).output() {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).into_owned()
        }
        _ => String::new(),
    }
}

/// `tree-root`: the work-tree root of `path`, or its own directory when it is
/// not inside a git repository.
fn tree_root(path: &Path) -> PathBuf {
    let start = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    };
    let start = complete_path(&start);
    let text = run_git(&start, &["rev-parse", "--show-toplevel"]);
    let text = text.trim();
    if text.is_empty() {
        start
    } else {
        PathBuf::from(text)
    }
}

/// `untracked-files`: paths git does not track yet, relative to `root`.
fn untracked_files(root: &Path) -> Vec<String> {
    run_git(root, &["ls-files", "--others", "--exclude-standard"])
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

// ---------------------------------------------------------------------------
// Adapter types
// ---------------------------------------------------------------------------

/// One permission ask from the adapter (a Racket struct there).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    /// Files named by the ask.
    pub files: Vec<PathBuf>,
}

impl Ask {
    pub fn new(files: impl IntoIterator<Item = PathBuf>) -> Self {
        Self {
            files: files.into_iter().collect(),
        }
    }

    /// Files named by the ask.
    pub fn files(&self) -> Vec<PathBuf> {
        self.files.clone()
    }
}

/// The adapter's client: it knows the permission asks made in a session.
pub trait Client {
    /// The permission asks the agent made in `session_id`.
    fn permissions(&self, session_id: &str) -> Vec<Ask>;
}

/// A client backed by the asks recorded in memory, keyed by session.
#[derive(Clone, Debug, Default)]
pub struct SessionClient {
    asks: HashMap<String, Vec<Ask>>,
}

impl SessionClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one ask for `session_id`.
    pub fn record(&mut self, session_id: impl Into<String>, ask: Ask) {
        self.asks.entry(session_id.into()).or_default().push(ask);
    }
}

impl Client for SessionClient {
    fn permissions(&self, session_id: &str) -> Vec<Ask> {
        self.asks.get(session_id).cloned().unwrap_or_default()
    }
}
