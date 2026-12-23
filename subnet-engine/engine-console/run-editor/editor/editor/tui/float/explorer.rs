//! The command explorer float: the editor's keymap, layer by layer, and the
//! commands that no key reaches and must be typed by hand.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// The editor session a command runs in.
///
/// The session is the handle to the editor's live state. The explorer reads
/// only the shared keymap and command table, so it does not need its fields.
#[derive(Debug, Default)]
pub struct Session;

/// What a command returns: whether it handled the input, and the text to show.
pub type CommandResult = (bool, String);

/// A command handler, called with the session and the words typed after its name.
pub type Command = fn(&Session, &[String]) -> CommandResult;

/// One keymap layer, by name.
pub type Layer = &'static str;

/// A key binding: the keys that are pressed, and the command they run.
pub type Binding = (String, String);

/// A keymap: the editor's layers in order, each with its bindings.
#[derive(Debug, Default)]
pub struct Keymap {
    layers: Vec<Layer>,
    bindings: BTreeMap<Layer, Vec<Binding>>,
}

impl Keymap {
    /// The layers, in order.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// The bindings of one layer.
    pub fn keys_of(&self, layer: Layer) -> Vec<Binding> {
        self.bindings.get(layer).cloned().unwrap_or_default()
    }

    /// Adds a layer at the end if it is not there yet.
    pub fn add_layer(&mut self, layer: Layer) {
        if !self.layers.contains(&layer) {
            self.layers.push(layer);
        }
        self.bindings.entry(layer).or_default();
    }

    /// Adds a binding to a layer.
    pub fn bind(&mut self, layer: Layer, keys: impl Into<String>, command: impl Into<String>) {
        self.add_layer(layer);
        self.bindings
            .entry(layer)
            .or_default()
            .push((keys.into(), command.into()));
    }
}

/// The editor's command table, by command name.
pub type Commands = BTreeMap<&'static str, Command>;

/// The live keymap shared by the whole editor.
pub fn keymap() -> &'static RwLock<Keymap> {
    static KEYMAP: OnceLock<RwLock<Keymap>> = OnceLock::new();
    KEYMAP.get_or_init(|| RwLock::new(Keymap::default()))
}

fn read_keymap() -> RwLockReadGuard<'static, Keymap> {
    keymap()
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write_keymap() -> RwLockWriteGuard<'static, Keymap> {
    keymap()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The keymap layers, in order.
pub fn editor_layers() -> Vec<Layer> {
    read_keymap().layers().to_vec()
}

/// Replaces the keymap layers.
pub fn set_editor_layers(layers: Vec<Layer>) {
    let mut keymap = write_keymap();
    keymap.layers = layers;
}

/// Adds a binding to the live keymap.
pub fn bind_key(layer: Layer, keys: impl Into<String>, command: impl Into<String>) {
    let mut keymap = write_keymap();
    keymap.bind(layer, keys, command);
}

/// The bindings of one layer.
pub fn keys_of(layer: Layer) -> Vec<Binding> {
    read_keymap().keys_of(layer)
}

/// The live command table shared by the whole editor.
pub fn command_table() -> &'static Mutex<Commands> {
    static COMMANDS: OnceLock<Mutex<Commands>> = OnceLock::new();
    COMMANDS.get_or_init(|| {
        let mut commands = Commands::new();
        register(&mut commands);
        Mutex::new(commands)
    })
}

fn lock_commands() -> MutexGuard<'static, Commands> {
    command_table()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The editor's command table.
pub fn commands() -> Commands {
    lock_commands().clone()
}

/// Adds a command to the live table.
pub fn register_in_table(name: &'static str, command: Command) {
    let mut commands = lock_commands();
    commands.insert(name, command);
}

/// The lines of the explorer panel: every layer with its bindings, then the
/// commands of the table that no key reaches.
pub fn explorer_lines() -> Vec<String> {
    let mut lines = vec![String::from("the keymap \u{2014} the editor's own keys")];

    for layer in editor_layers() {
        lines.push(format!("  {layer}:"));
        for (keys, command) in keys_of(layer) {
            lines.push(format!("    {keys}  ->  {command}"));
        }
    }

    let bound: Vec<String> = editor_layers()
        .iter()
        .flat_map(|&layer| keys_of(layer))
        .map(|(_, command)| command)
        .collect();

    let mut names: Vec<&str> = commands().keys().copied().collect();
    names.sort_unstable();
    let typed: Vec<&str> = names
        .into_iter()
        .filter(|name| !bound.iter().any(|bound| bound.as_str() == *name))
        .collect();

    if !typed.is_empty() {
        lines.push(String::from("  the commands you can type:"));
        for name in typed {
            lines.push(format!("    {name}"));
        }
    }

    lines.push(String::from("  every command of the table is in this panel"));
    lines
}

/// The `explorer` command: the explorer panel as one block of text.
pub fn command_explorer(_session: &Session, _words: &[String]) -> CommandResult {
    (true, explorer_lines().join("\n"))
}

/// Puts the explorer into the command table.
pub fn register(commands: &mut Commands) {
    commands.insert("explorer", command_explorer as Command);
}
