//! The command explorer float: the editor's keymap, layer by layer, and the
//! commands that no key reaches and must be typed by hand.

use std::collections::BTreeMap;

/// The editor session a command runs in.
// stays in Racket: a session is a Racket struct holding the editor's live state.
pub struct Session;

/// What a command returns: whether it handled the input, and the text to show.
pub type CommandResult = (bool, String);

/// A command handler.
// stays in Racket: a command is a Racket procedure, called with the session and the words typed after its name.
pub type Command = fn(&Session, &[String]) -> CommandResult;

/// One keymap layer, by name.
pub type Layer = &'static str;

/// A key binding: the keys that are pressed, and the command they run.
pub type Binding = (String, String);

/// The editor's command table, by command name.
// stays in Racket: `commands` is a mutable hash of procedures shared by the whole editor.
pub type Commands = BTreeMap<&'static str, Command>;

/// The keymap layers, in order (`editor-layers` in keymaps-shared).
// stays in Racket: `editor-layers` is a parameter holding the live keymap.
pub fn editor_layers() -> &'static [Layer] {
    &[]
}

/// The bindings of one layer (`keys-of` in keymaps-shared).
// stays in Racket: `keys-of` walks a live Racket hash of bindings.
pub fn keys_of(_layer: Layer) -> Vec<Binding> {
    Vec::new()
}

/// The editor's command table.
// stays in Racket: the table is a hash that every command-defining module fills at load time.
pub fn commands() -> Commands {
    Commands::new()
}

/// The lines of the explorer panel: every layer with its bindings, then the
/// commands of the table that no key reaches.
pub fn explorer_lines() -> Vec<String> {
    let mut lines = vec![String::from("the keymap \u{2014} the editor's own keys")];

    for &layer in editor_layers() {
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
// stays in Racket: the editor fills its command hash at load time.
pub fn register(commands: &mut Commands) {
    commands.insert("explorer", command_explorer);
}
