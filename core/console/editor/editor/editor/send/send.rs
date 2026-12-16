//! The `send` command: hands a bundle of editor context to an agent and
//! reports the answer.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The agent adapter that exists today.
pub const DEFAULT_AGENT: &str = "opencode";

const UNKNOWN: &str = "unknown";

/// A command's report: whether the editor keeps running, and the text to show.
pub type Outcome = (bool, String);

/// The editor state a send reads from.
#[derive(Clone, Debug, Default)]
pub struct Session {
    selection: String,
    file: PathBuf,
    point: usize,
}

impl Session {
    pub fn new(file: impl Into<PathBuf>, point: usize) -> Self {
        Self {
            selection: String::new(),
            file: file.into(),
            point,
        }
    }

    pub fn with_selection(mut self, selection: impl Into<String>) -> Self {
        self.selection = selection.into();
        self
    }

    /// The selected text, empty when nothing is selected.
    pub fn selection_text(&self) -> &str {
        &self.selection
    }

    /// The file the editor is showing.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The cursor position.
    pub fn point(&self) -> usize {
        self.point
    }
}

/// Everything the agent is told about the editor context.
#[derive(Clone, Debug, Default)]
pub struct Bundle {
    editor: String,
    surface: String,
    target: String,
    selection: String,
    file: String,
    point: usize,
    range: Option<(usize, usize)>,
    why: Option<String>,
}

impl Bundle {
    /// Builds a bundle. A send without a reason is pointless, so an empty
    /// `why` yields `None`.
    #[allow(clippy::too_many_arguments)]
    pub fn make(
        editor: &str,
        surface: &str,
        target: &str,
        selection: &str,
        file: &str,
        point: usize,
        range: Option<(usize, usize)>,
        why: &str,
    ) -> Option<Self> {
        if why.is_empty() {
            return None;
        }
        Some(Self {
            editor: editor.to_owned(),
            surface: surface.to_owned(),
            target: target.to_owned(),
            selection: selection.to_owned(),
            file: file.to_owned(),
            point,
            range,
            why: Some(why.to_owned()),
        })
    }

    /// The agent the bundle is for.
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The reason the sender gave.
    pub fn why(&self) -> &str {
        self.why.as_deref().unwrap_or_default()
    }

    /// The bundle as the lines shown to the user.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("editor: {}  surface: {}", self.editor, self.surface),
            format!("target: {}", self.target),
            format!("file: {}", self.file),
            format!("point: {}", self.point),
        ];
        if let Some((start, end)) = self.range {
            lines.push(format!("range: {start}-{end}"));
        }
        if !self.selection.is_empty() {
            lines.push("selection:".to_owned());
            lines.extend(self.selection.lines().map(|line| format!("  {line}")));
        }
        if let Some(why) = &self.why {
            lines.push(format!("why: {why}"));
        }
        lines
    }
}

/// Why the agent boundary turned a call down.
#[derive(Clone, Debug, Default)]
pub enum Refusal {
    /// Nothing more is known than that the call was refused.
    #[default]
    Plain,
    /// The boundary explained itself.
    Detailed {
        what: Option<String>,
        what_to_do: Option<String>,
    },
}

impl Refusal {
    pub fn detailed(what: Option<String>, what_to_do: Option<String>) -> Self {
        Self::Detailed { what, what_to_do }
    }
}

/// One event from the agent's feed.
#[derive(Clone, Debug, Default)]
pub struct Event {
    kind: Option<String>,
}

impl Event {
    pub fn new(kind: impl Into<String>) -> Self {
        Self {
            kind: Some(kind.into()),
        }
    }

    /// The event's type, or `unknown` when it has none.
    pub fn kind(&self) -> &str {
        self.kind.as_deref().unwrap_or(UNKNOWN)
    }
}

/// A permission the agent is waiting for.
#[derive(Clone, Debug, Default)]
pub struct PermissionAsk {
    id: Option<String>,
    action: Option<String>,
    files: Vec<String>,
}

impl PermissionAsk {
    pub fn new(
        id: impl Into<String>,
        action: impl Into<String>,
        files: Vec<String>,
    ) -> Self {
        Self {
            id: Some(id.into()),
            action: Some(action.into()),
            files,
        }
    }

    pub fn id(&self) -> &str {
        self.id.as_deref().unwrap_or(UNKNOWN)
    }

    pub fn action(&self) -> &str {
        self.action.as_deref().unwrap_or(UNKNOWN)
    }

    pub fn files(&self) -> &[String] {
        &self.files
    }
}

/// An open conversation with an agent.
#[derive(Clone, Debug)]
pub struct Handle {
    pub id: String,
}

/// An open event feed.
#[derive(Clone, Debug)]
pub struct Feed {
    pub id: String,
}

/// A message the agent accepted.
#[derive(Clone, Debug)]
pub struct Message {
    pub text: String,
}

/// The agent boundary; the opencode adapter implements it.
pub trait AgentClient {
    /// Opens a conversation; on failure, why it was refused.
    fn attach(&self) -> (Option<Handle>, Option<Refusal>);

    /// Opens the event feed; `None` when it did not open.
    fn subscribe(&self) -> Option<Feed>;

    /// Sends the bundle; on failure, why it was refused.
    fn deliver(&self, handle: &Handle, bundle: &Bundle) -> (Option<Message>, Option<Refusal>);

    /// Drains the feed: the events, the agent's text, and a refusal if any.
    fn events(&self, handle: &Handle, feed: &Feed) -> (Vec<Event>, String, Option<Refusal>);

    /// The permissions the agent is waiting on.
    fn permissions(&self, handle: &Handle) -> Vec<PermissionAsk>;
}

/// The checkpoints a send is made from.
pub trait CheckpointStore {
    /// Whether this kind of action must be checkpointed first.
    fn needed(&self, reason: &str) -> bool;

    /// Records the tree and returns what identifies the checkpoint, or `None`
    /// when it could not be made.
    fn checkpoint(&self, tree: &Path, why: &str) -> Option<String>;
}

/// The root of the tree `file` belongs to: the nearest ancestor that is a
/// repository, or else the file's own directory.
fn tree_root(file: &Path) -> PathBuf {
    let start = if file.is_dir() {
        file
    } else {
        file.parent().unwrap_or(Path::new("."))
    };
    start
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(start)
        .to_path_buf()
}

/// The `send` command: `send [agent] [why...]`.
pub fn send_command(
    session: &Session,
    words: &[String],
    client: &dyn AgentClient,
    checkpoints: &dyn CheckpointStore,
) -> Outcome {
    let target = words.first().map(String::as_str).unwrap_or(DEFAULT_AGENT);
    let why = if words.len() > 1 {
        words[1..].join(" ")
    } else {
        String::new()
    };

    if !agent_known(target) {
        return (
            true,
            format!(
                "the send was refused: there is no adapter for the agent named {target} \
                 — the only adapter is opencode"
            ),
        );
    }

    let file = session.file().to_string_lossy();
    let bundle = Bundle::make(
        "editor",
        "console",
        target,
        session.selection_text(),
        file.as_ref(),
        session.point(),
        None,
        &why,
    );

    match bundle {
        None => (
            true,
            "a send needs a why: say what the sender was doing".to_owned(),
        ),
        Some(bundle) => send_bundle(session, &bundle, client, checkpoints),
    }
}

/// Whether an adapter exists for the agent named `target`.
pub fn agent_known(target: &str) -> bool {
    target == DEFAULT_AGENT
}

fn send_bundle(
    session: &Session,
    bundle: &Bundle,
    client: &dyn AgentClient,
    checkpoints: &dyn CheckpointStore,
) -> Outcome {
    let tree = tree_root(session.file());
    let made = checkpoints
        .needed("send")
        .then(|| checkpoints.checkpoint(&tree, bundle.why()))
        .flatten();
    let (handle, attach_refusal) = client.attach();
    let feed = client.subscribe();

    let Some(made) = made else {
        return (
            true,
            "the send was refused: the tree could not be checkpointed, so nothing was sent"
                .to_owned(),
        );
    };

    let Some(handle) = handle else {
        let refusal = attach_refusal.unwrap_or_default();
        return (
            true,
            format!("the send was refused: {}", refusal_text(&refusal)),
        );
    };

    let Some(feed) = feed else {
        return (
            true,
            "the send was refused: the event feed did not open, so nothing was sent".to_owned(),
        );
    };

    let (message, refusal) = client.deliver(&handle, bundle);
    if message.is_none() {
        let refusal = refusal.unwrap_or_default();
        return (
            true,
            format!("the send was refused: {}", refusal_text(&refusal)),
        );
    }

    (
        true,
        send_answer(client, &handle, &feed, bundle, &made).join("\n"),
    )
}

fn send_answer(
    client: &dyn AgentClient,
    handle: &Handle,
    feed: &Feed,
    bundle: &Bundle,
    made: &str,
) -> Vec<String> {
    let (events, text, _refusal) = client.events(handle, feed);

    let mut answer = vec![format!(
        "sent to {} (the checkpoint is {})",
        bundle.target(),
        made
    )];
    answer.push("the bundle:".to_owned());
    answer.extend(bundle.lines());

    if !text.is_empty() {
        answer.push("the agent said:".to_owned());
        answer.push(text);
    }

    answer.extend(
        events
            .iter()
            .map(|event| format!("event: {}", event.kind())),
    );

    let asks = client.permissions(handle);
    if !asks.is_empty() {
        answer.push("the agent asks for a permission:".to_owned());
        answer.extend(asks.iter().map(|ask| {
            format!(
                "ask: {}  action: {}  files: {}  answer with: permit once|always|reject {}",
                ask.id(),
                ask.action(),
                ask.files().join(" "),
                ask.id(),
            )
        }));
    }

    answer
}

fn refusal_text(refusal: &Refusal) -> String {
    match refusal {
        Refusal::Plain => "the agent refused the call".to_owned(),
        Refusal::Detailed { what, what_to_do } => format!(
            "{} — {}",
            what.as_deref().unwrap_or("the agent refused the call"),
            what_to_do
                .as_deref()
                .unwrap_or("the agent boundary is the one way to reach one"),
        ),
    }
}

/// The shape of a command the editor can run.
pub type Command =
    fn(&Session, &[String], &dyn AgentClient, &dyn CheckpointStore) -> Outcome;

/// The editor's command table, with `send` in it.
pub fn commands() -> &'static Mutex<HashMap<&'static str, Command>> {
    static COMMANDS: OnceLock<Mutex<HashMap<&'static str, Command>>> = OnceLock::new();
    COMMANDS.get_or_init(|| {
        let mut commands = HashMap::new();
        commands.insert("send", send_command as Command);
        Mutex::new(commands)
    })
}
