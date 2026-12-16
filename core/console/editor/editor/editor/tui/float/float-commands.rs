//! Float-mode commands: show and hide the floating panes, move between the
//! editor layer and the float layer, resize the float between shares of the
//! screen, and capture a line into the todo file.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The outcome of a command: whether it succeeded and the message to display.
pub type CommandResult = (bool, String);

/// The floating panes, in the order `float_open` indexes them.
pub const FLOAT_NAMES: [&str; 3] = ["todo", "journal", "notes"];

/// Shares of the screen that `float_next_share` cycles through.
pub const FLOAT_SHARES: [f64; 4] = [0.25, 0.4, 0.5, 0.65];

/// Bounds and step used by `float_grow_share` and `float_shrink_share`.
pub const MIN_FLOAT_SHARE: f64 = 0.1;
pub const MAX_FLOAT_SHARE: f64 = 0.9;
pub const FLOAT_SHARE_STEP: f64 = 0.1;

/// Initial share when no other value has been chosen.
pub const DEFAULT_FLOAT_SHARE: f64 = 0.5;

/// Environment variable naming the directory that holds the float files.
pub const FLOAT_ROOT_ENV: &str = "FLOAT_ROOT";

/// The editor session a command acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The layer the editor is currently showing.
    pub layer: String,
}

impl Session {
    pub fn new() -> Self {
        Self {
            layer: String::new(),
        }
    }

    /// Point the session at another layer.
    pub fn set_layer(&mut self, layer: &str) {
        self.layer.clear();
        self.layer.push_str(layer);
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

/// Mutable float state: whether the float is visible, which pane is active and
/// how much of the screen it takes.
#[derive(Debug, Clone)]
pub struct FloatState {
    pub visible: bool,
    pub active: Option<usize>,
    pub share: f64,
    pub names: Vec<String>,
}

impl FloatState {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Default for FloatState {
    fn default() -> Self {
        Self {
            visible: false,
            active: None,
            share: DEFAULT_FLOAT_SHARE,
            names: FLOAT_NAMES.iter().map(|name| name.to_string()).collect(),
        }
    }
}

/// Callback run when the user submits the name prompt.
pub type PromptSubmit = fn(&str) -> CommandResult;

/// The name prompt shown by the bar while a command asks for a line of text.
#[derive(Clone)]
pub struct NamePrompt {
    pub kind: String,
    pub text: String,
    pub submit: Option<PromptSubmit>,
    pub placeholder: String,
}

/// A command handler: it receives the session, the float state, the name
/// prompt (if one is being shown) and the words typed after the command.
pub type CommandFn =
    fn(&mut Session, &mut FloatState, &mut Option<NamePrompt>, &[String]) -> CommandResult;

/// Hide the float and return to the visual layer.
pub fn float_hide(session: &mut Session, state: &mut FloatState) -> CommandResult {
    state.visible = false;
    session.set_layer("visual");
    (true, "float hidden".to_string())
}

/// Open a named float pane, or close it when it is already the active one.
pub fn float_open(state: &mut FloatState, name: &str) -> CommandResult {
    let index = state.names.iter().position(|candidate| candidate == name);
    if state.visible && state.active == index {
        state.visible = false;
    } else {
        state.active = index;
        state.visible = true;
    }
    (true, String::new())
}

/// Show the float and switch to the float layer.
pub fn float_enter(session: &mut Session, state: &mut FloatState) -> CommandResult {
    state.visible = true;
    session.set_layer("float");
    (true, "layer: float".to_string())
}

/// Resize the float by applying `change` to its current share.
pub fn float_resize(state: &mut FloatState, change: impl FnOnce(f64) -> f64) -> CommandResult {
    state.share = change(state.share);
    (true, String::new())
}

/// The next share in the cycle, wrapping around to the smallest.
pub fn float_next_share(share: f64) -> f64 {
    FLOAT_SHARES
        .iter()
        .copied()
        .find(|candidate| *candidate > share)
        .unwrap_or(FLOAT_SHARES[0])
}

/// A larger share, up to the maximum.
pub fn float_grow_share(share: f64) -> f64 {
    (share + FLOAT_SHARE_STEP).min(MAX_FLOAT_SHARE)
}

/// A smaller share, down to the minimum.
pub fn float_shrink_share(share: f64) -> f64 {
    (share - FLOAT_SHARE_STEP).max(MIN_FLOAT_SHARE)
}

/// The directory that holds the float files.
pub fn float_root() -> PathBuf {
    std::env::var_os(FLOAT_ROOT_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The file backing a named float pane.
pub fn float_file_path(name: &str, root: &Path) -> PathBuf {
    root.join(format!("{name}.md"))
}

/// Append a todo line to the todo file, as a new paragraph after the last
/// `chapter end` marker (or at the end of the file when there is none).
pub fn todo_line_append(text: &str) -> io::Result<()> {
    let path = float_file_path("todo", &float_root());
    let body = fs::read_to_string(&path)?;
    let at = body.rfind("chapter end").unwrap_or(body.len());
    let paragraph = format!("paragraph start\ntodo: {text}\nPlanned.\nparagraph end\n\n");
    let mut updated = String::with_capacity(body.len() + paragraph.len());
    updated.push_str(&body[..at]);
    updated.push_str(&paragraph);
    updated.push_str(&body[at..]);
    fs::write(&path, updated)
}

/// Submit handler for the capture prompt: save the typed line as a todo.
fn capture_submit(text: &str) -> CommandResult {
    match todo_line_append(text) {
        Ok(()) => (true, "captured".to_string()),
        Err(error) => (false, format!("capture failed: {error}")),
    }
}

/// Ask the user for a line and save it to the todo file on submit.
pub fn float_capture(name_prompt: &mut Option<NamePrompt>) -> CommandResult {
    *name_prompt = Some(NamePrompt {
        kind: "capture".to_string(),
        text: String::new(),
        submit: Some(capture_submit),
        placeholder: String::new(),
    });
    (true, "capture: type a line, return saves".to_string())
}

/// Add every float command to `commands`.
pub fn register_float_commands(commands: &mut HashMap<String, CommandFn>) {
    commands.insert(
        "float-mode".to_string(),
        |session, state, _prompt, _words| float_enter(session, state),
    );
    commands.insert(
        "float-todo".to_string(),
        |_session, state, _prompt, _words| float_open(state, "todo"),
    );
    commands.insert(
        "float-journal".to_string(),
        |_session, state, _prompt, _words| float_open(state, "journal"),
    );
    commands.insert(
        "float-notes".to_string(),
        |_session, state, _prompt, _words| float_open(state, "notes"),
    );
    commands.insert(
        "float-back".to_string(),
        |session, state, _prompt, _words| float_hide(session, state),
    );
    commands.insert(
        "float-size".to_string(),
        |_session, state, _prompt, _words| float_resize(state, float_next_share),
    );
    commands.insert(
        "float-grow".to_string(),
        |_session, state, _prompt, _words| float_resize(state, float_grow_share),
    );
    commands.insert(
        "float-shrink".to_string(),
        |_session, state, _prompt, _words| float_resize(state, float_shrink_share),
    );
    commands.insert(
        "float-capture".to_string(),
        |_session, _state, prompt, _words| float_capture(prompt),
    );
}

/// The float commands as a fresh map.
pub fn float_commands() -> HashMap<String, CommandFn> {
    let mut commands = HashMap::new();
    register_float_commands(&mut commands);
    commands
}
