//! Finder tab: ripgrep searches piped through fzf, for text matches and
//! files, scoped to the open file, its project or the whole workspace.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, OnceLock};

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

/// Line to jump to once the picked file is shown.
pub static FIND_JUMP: Mutex<Option<usize>> = Mutex::new(None);

/// Path the tabs layer is asked to switch to.
pub static TAB_SWITCH: Mutex<Option<String>> = Mutex::new(None);

/// Tab the finder asked to open, waiting for the tabs layer to take it.
static PENDING_TAB: Mutex<Option<String>> = Mutex::new(None);

/// What the drawing layer believes is currently on the screen.
static SCREEN_DIFF: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The face the drawing layer is currently using.
static CURRENT_FACE: Mutex<Option<String>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Returns and clears the tab the finder asked to open.
pub fn take_pending_tab() -> Option<String> {
    lock(&PENDING_TAB).take()
}

/// Asks the tabs layer to show `path`.
fn tab_show(path: &str) {
    *lock(&PENDING_TAB) = Some(path.to_string());
}

/// Forces the next draw to repaint everything.
fn screen_forget() {
    lock(&SCREEN_DIFF).clear();
}

/// Drops the current drawing face.
fn face_reset() {
    *lock(&CURRENT_FACE) = None;
}

/// Restores the terminal to its normal (cooked) mode.
fn restore_settings() {
    let _ = Command::new("stty").arg("sane").status();
}

/// Puts the terminal in raw mode without echo.
fn raw_mode() {
    let _ = Command::new("stty").args(["raw", "-echo"]).status();
}

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Folders the finder never searches, as rg options.
pub const GLOBS_SKIPPED: &str = "-g \"!.git\" -g \"!compiled\" -g \"!target\" -g \"!node_modules\" -g \"!run-compiled\"";

/// Name of the preview script inside the temporary directory.
pub const PREVIEW_FILE_NAME: &str = "run-find-preview.sh";

/// Tail appended to a project root when no runfile binary is found.
pub const RUNFILE_TAIL: &[&str] = &["runfile"];

/// The script fzf runs to preview the highlighted match.
pub const PREVIEW_SCRIPT: &str = r#"f="$1"
n="$2"
if [ ! -f "$f" ]; then exit 0; fi
w=$((${FZF_PREVIEW_COLUMNS:-80}-4))
case "$f" in
  *.run) if [ -x "$CONSOLE_PREVIEW_NB" ]; then "$CONSOLE_PREVIEW_NB" view "$f" --width "$w"; exit 0; fi;;
esac
case "$n" in
  "") head -n 40 "$f"; exit 0;;
  *[!0-9]*) head -n 40 "$f"; exit 0;;
esac
s=$((n-4))
if [ "$s" -lt 1 ]; then s=1; fi
e=$((n+30))
sed -n "${s},${e}p" "$f" | sed -e "s/^/  /" -e "$((n-s+1))s/^  />> /" | nl -ba -v "$s" -w 4 -s " "
"#;

/// Full path of the preview script.
pub fn preview_path() -> PathBuf {
    env::temp_dir().join(PREVIEW_FILE_NAME)
}

// ---------------------------------------------------------------------------
// Search scripts
// ---------------------------------------------------------------------------

/// Builds the shell pipeline that searches in `scope` and picks the result
/// with fzf.
pub fn finder_script(scope: &str, kind: &str) -> String {
    let file = scope == "file";
    let target = if file { "\"$2\"" } else { "." };
    let named = if file { "--with-filename " } else { "" };
    let skips = if file {
        String::new()
    } else {
        format!("{GLOBS_SKIPPED} ")
    };
    let run = if file { "" } else { "-g \"*.run\" " };
    let base = format!("rg -n --no-heading --color never --hidden {named}{skips}");
    let search = match kind {
        "text" => format!("{base}\".\" {target}"),
        "blocks" => format!("{base}{run}\"^[a-z][a-z-]* start\\$\" {target}"),
        "todos" => format!("{base}{run}\"^todo:\" {target}"),
        _ => format!("rg --files --hidden {GLOBS_SKIPPED} ."),
    };
    format!(
        "cd \"$1\" && {search} | fzf --prompt \"{scope} {kind}> \" --delimiter : --preview \"sh {} {{1}} {{2}}\" --preview-window \"up,60%,wrap\"",
        preview_path().display()
    )
}

// ---------------------------------------------------------------------------
// Running the picker
// ---------------------------------------------------------------------------

/// Runs the picker for `script` in `dir`, with `name` as its second argument,
/// and returns what was picked (trimmed), or the empty string.
pub fn run_picker(dir: &str, name: &str, script: &str) -> String {
    if let Ok(mut file) = fs::File::create(preview_path()) {
        let _ = file.write_all(PREVIEW_SCRIPT.as_bytes());
    }
    restore_settings();
    print!("\u{1b}[?25h\u{1b}[?1049l");
    let _ = io::stdout().flush();

    let text = run_subprocess(dir, name, script).unwrap_or_default();

    let _ = fs::remove_file(preview_path());
    raw_mode();
    screen_forget();
    face_reset();
    print!("\u{1b}[?1049h\u{1b}[?25l");
    let _ = io::stdout().flush();

    text.trim().to_string()
}

fn run_subprocess(dir: &str, name: &str, script: &str) -> io::Result<String> {
    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg("sh")
        .arg(dir)
        .arg(name)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;

    drop(child.stdin.take());

    let mut output = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let mut limited = stdout.take(1_000_000);
        let _ = limited.read_to_end(&mut output);
    }
    let _ = child.wait();

    Ok(String::from_utf8_lossy(&output).into_owned())
}

// ---------------------------------------------------------------------------
// Parsing a pick
// ---------------------------------------------------------------------------

/// Splits `text` like `^(.*?):([0-9]+):`, returning the path part and the
/// line number.
fn split_pick(text: &str) -> Option<(&str, usize)> {
    for (index, byte) in text.bytes().enumerate() {
        if byte != b':' {
            continue;
        }
        let rest = &text[index + 1..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && rest[digits..].starts_with(':') {
            return Some((&text[..index], rest[..digits].parse().ok()?));
        }
    }
    None
}

/// Turns an fzf result into a complete path and, when it has one, a line
/// number.
pub fn parse_pick(dir: &Path, text: &str) -> (PathBuf, Option<usize>) {
    let (relative, line) = match split_pick(text) {
        Some((relative, line)) => (relative, Some(line)),
        None => (text, None),
    };
    (complete_path_from(dir, relative), line)
}

fn complete_path_from(dir: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    }
}

fn complete_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir().unwrap_or_default().join(path)
    }
}

/// Byte offset where line `n` starts in `text` (1-based).
pub fn line_start_offset(text: &str, n: usize) -> usize {
    let mut at = 0;
    for (index, line) in text.split('\n').enumerate() {
        let k = index + 1;
        if k >= n {
            break;
        }
        at += line.len() + 1;
    }
    at
}

// ---------------------------------------------------------------------------
// Where to search
// ---------------------------------------------------------------------------

/// Directory the search runs in: the file's own directory, its project, or
/// the workspace root.
pub fn scope_dir(scope: &str, file: &str, root: &Path) -> PathBuf {
    match scope {
        "file" => Path::new(file)
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| env::current_dir().unwrap_or_default()),
        "project" => tabs_project_dir(file, root),
        _ => root.to_path_buf(),
    }
}

fn has_project_marker(dir: &Path) -> bool {
    [
        ".git",
        "Cargo.toml",
        "info.rkt",
        "package.json",
        "go.mod",
        "pyproject.toml",
    ]
    .iter()
    .any(|marker| dir.join(marker).exists())
}

/// Root of the workspace that contains `file`.
pub fn tabs_root(file: &str) -> PathBuf {
    let start = Path::new(file)
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    for dir in start.ancestors() {
        if has_project_marker(dir) {
            return dir.to_path_buf();
        }
    }
    start.to_path_buf()
}

/// The project directory `file` belongs to, kept inside `root`.
pub fn tabs_project_dir(file: &str, root: &Path) -> PathBuf {
    let start = Path::new(file).parent().unwrap_or(root);
    for dir in start.ancestors() {
        if !dir.starts_with(root) {
            break;
        }
        if has_project_marker(dir) {
            return dir.to_path_buf();
        }
    }
    root.to_path_buf()
}

// ---------------------------------------------------------------------------
// Runfile binary
// ---------------------------------------------------------------------------

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn find_executable_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

fn runfile_bin_from(root: &Path) -> Option<PathBuf> {
    let candidates = [
        root.join("runfile"),
        root.join("bin").join("runfile"),
        root.join("target").join("release").join("runfile"),
        root.join("target").join("debug").join("runfile"),
    ];
    candidates
        .into_iter()
        .find(|candidate| is_executable(candidate))
}

/// Path of the runfile binary for a project rooted at `root`.
pub fn runfile_bin(root: &Path) -> PathBuf {
    runfile_bin_from(root).unwrap_or_else(|| {
        RUNFILE_TAIL
            .iter()
            .fold(root.to_path_buf(), |path, part| path.join(part))
    })
}

#[allow(unused_unsafe)]
fn set_preview_bin(bin: &Path) {
    // SAFETY: the finder runs on one thread while the picker is open, and
    // nothing else reads the environment at that point.
    unsafe { env::set_var("CONSOLE_PREVIEW_NB", bin) }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// An editor session, as the finder sees it.
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub file: PathBuf,
    pub layer: String,
}

impl Session {
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            layer: String::new(),
        }
    }
}

/// Runs the finder for `scope` and `kind`. The flag is true when the finder
/// was cancelled or failed, in which case the string is the message to show.
pub fn find_run(session: &mut Session, scope: &str, kind: &str) -> (bool, String) {
    let file = complete_path(&session.file).to_string_lossy().into_owned();
    let root = tabs_root(&file);
    let dir = scope_dir(scope, &file, &root);
    let name = Path::new(&file)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.clone());

    session.layer = "visual".to_string();

    if find_executable_path("fzf").is_none() {
        return (true, "fzf is not installed".to_string());
    }

    set_preview_bin(&runfile_bin(&root));
    let text = run_picker(
        &dir.to_string_lossy(),
        &name,
        &finder_script(scope, kind),
    );

    if text.is_empty() {
        return (true, "nothing picked".to_string());
    }

    let (target, line) = parse_pick(&dir, &text);
    if target.exists() {
        let target = target.to_string_lossy().into_owned();
        tab_show(&target);
        *lock(&FIND_JUMP) = line;
        *lock(&TAB_SWITCH) = Some(target);
        (false, String::new())
    } else {
        (true, "that file is not there".to_string())
    }
}

/// Builds a command that runs the finder for one scope and kind.
pub fn make_find(
    scope: &'static str,
    kind: &'static str,
) -> impl Fn(&mut Session, &[String]) -> (bool, String) {
    move |session, _words| find_run(session, scope, kind)
}

/// Switches the session to the finder's own layer.
pub fn command_find_mode(session: &mut Session, _words: &[String]) -> (bool, String) {
    session.layer = "find".to_string();
    (true, "layer: find".to_string())
}

/// A command the editor can invoke by name.
pub type CommandFn = Box<dyn Fn(&mut Session, &[String]) -> (bool, String) + Send + Sync>;

/// The finder commands, by name.
pub fn commands() -> &'static Mutex<HashMap<String, CommandFn>> {
    static COMMANDS: OnceLock<Mutex<HashMap<String, CommandFn>>> = OnceLock::new();
    COMMANDS.get_or_init(|| {
        let mut commands: HashMap<String, CommandFn> = HashMap::new();
        commands.insert("find-mode".to_string(), Box::new(command_find_mode));
        commands.insert(
            "find-file-text".to_string(),
            Box::new(make_find("file", "text")),
        );
        commands.insert(
            "find-file-blocks".to_string(),
            Box::new(make_find("file", "blocks")),
        );
        commands.insert(
            "find-file-todos".to_string(),
            Box::new(make_find("file", "todos")),
        );
        commands.insert(
            "find-project-text".to_string(),
            Box::new(make_find("project", "text")),
        );
        commands.insert(
            "find-project-blocks".to_string(),
            Box::new(make_find("project", "blocks")),
        );
        commands.insert(
            "find-project-todos".to_string(),
            Box::new(make_find("project", "todos")),
        );
        commands.insert(
            "find-project-files".to_string(),
            Box::new(make_find("project", "files")),
        );
        commands.insert(
            "find-workspace-text".to_string(),
            Box::new(make_find("workspace", "text")),
        );
        commands.insert(
            "find-workspace-blocks".to_string(),
            Box::new(make_find("workspace", "blocks")),
        );
        commands.insert(
            "find-workspace-todos".to_string(),
            Box::new(make_find("workspace", "todos")),
        );
        commands.insert(
            "find-workspace-files".to_string(),
            Box::new(make_find("workspace", "files")),
        );
        Mutex::new(commands)
    })
}
