//! `runtd ai`: ask an agent about the current block or selection.
//!
//! The command reads the document, takes the block or the lines the user
//! points at as the prompt (or the words typed after the command), holds the
//! conversation in the console's AI box, and offers the change the agent
//! proposes as a diff. The diff reaches the document only when the user
//! approves it.
//!
//! ```text
//! runtd ai                       the box, on the whole page
//! runtd ai --block 3 fix it      block 3, with a prompt
//! runtd ai --lines 10:20 explain lines 10 to 20
//! runtd ai --print --script s    one turn, no terminal, events from a script
//! runtd ai --show FILE          read a saved conversation back
//! runtd ai --keys               the keys of the box
//! ```

#[path = "ai-client.rs"]
pub mod client;
#[path = "ai-diff.rs"]
pub mod diff;
#[path = "ai-transcript.rs"]
pub mod transcript;
#[path = "ai-box.rs"]
pub mod box_ui;
#[path = "ai-session.rs"]
pub mod session;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use self::diff::Diff;
use self::session::State;
use self::transcript::Transcript;

/// The command's usage line.
pub const USAGE: &str = "usage: runtd ai [--file FILE] [--block N] [--lines A:B] [--agent NAME] [--model NAME] [--transcript FILE] [--script FILE] [--print] [PROMPT...] | ai --show FILE | ai --keys";

/// What the command line asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub file: Option<PathBuf>,
    pub block: Option<usize>,
    pub lines: Option<(usize, usize)>,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub transcript: Option<PathBuf>,
    pub script: Option<PathBuf>,
    pub print: bool,
    pub show: Option<PathBuf>,
    pub keys: bool,
    pub help: bool,
    pub prompt: Vec<String>,
}

/// Why the command line was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadOption(pub String);

impl std::fmt::Display for BadOption {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Options {
    /// Reads the command line.
    pub fn parse(args: &[String]) -> Result<Self, BadOption> {
        let mut options = Self::default();
        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_str();
            i += 1;
            match arg {
                "--file" => options.file = Some(PathBuf::from(value(args, &mut i, "--file")?)),
                "--block" => {
                    let text = value(args, &mut i, "--block")?;
                    let number = text
                        .parse()
                        .map_err(|_| BadOption(format!("--block wants a number, not {text}")))?;
                    options.block = Some(number);
                }
                "--lines" => {
                    let text = value(args, &mut i, "--lines")?;
                    options.lines = Some(parse_lines(&text)?);
                }
                "--agent" => options.agent = Some(value(args, &mut i, "--agent")?),
                "--model" => options.model = Some(value(args, &mut i, "--model")?),
                "--transcript" => {
                    options.transcript = Some(PathBuf::from(value(args, &mut i, "--transcript")?))
                }
                "--script" => {
                    options.script = Some(PathBuf::from(value(args, &mut i, "--script")?))
                }
                "--print" => options.print = true,
                "--show" => options.show = Some(PathBuf::from(value(args, &mut i, "--show")?)),
                "--keys" => options.keys = true,
                "--help" | "-h" | "help" => options.help = true,
                "--" => {
                    options.prompt.extend(args[i..].iter().cloned());
                    break;
                }
                other if other.starts_with("--") => {
                    return Err(BadOption(format!("unknown option {other}")));
                }
                word => options.prompt.push(word.to_string()),
            }
        }
        Ok(options)
    }
}

/// The value after an option.
fn value(args: &[String], i: &mut usize, name: &str) -> Result<String, BadOption> {
    match args.get(*i) {
        Some(value) => {
            *i += 1;
            Ok(value.clone())
        }
        None => Err(BadOption(format!("{name} needs a value"))),
    }
}

/// `A:B` as two line numbers, one-based and inclusive.
fn parse_lines(text: &str) -> Result<(usize, usize), BadOption> {
    let (start, end) = text
        .split_once(':')
        .or_else(|| text.split_once('-'))
        .ok_or_else(|| BadOption(format!("--lines wants A:B, not {text}")))?;
    let start: usize = start
        .parse()
        .map_err(|_| BadOption(format!("--lines wants numbers, not {text}")))?;
    let end: usize = end
        .parse()
        .map_err(|_| BadOption(format!("--lines wants numbers, not {text}")))?;
    if start == 0 || end < start {
        return Err(BadOption(format!("--lines wants 1 <= A <= B, not {text}")));
    }
    Ok((start, end))
}

/// The keys of the box, as the help text.
pub const KEYS: &str = "\
the ai box
  enter        send the prompt
  esc          cancel the answer, or clear the prompt
  tab          open or close the last box (a thought, a tool, its diff)
  pgup/pgdn    scroll the conversation (also up/down)
  y / n        approve or keep the proposed change
  a / d        allow or deny the agent's permission question
  ctrl-q       quit
";

/// Runs the command and answers the exit code.
pub fn main(args: &[String]) -> i32 {
    let options = match Options::parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("ai: {error}");
            eprintln!("{USAGE}");
            return 2;
        }
    };
    if options.help {
        print!("{USAGE}\n\n{KEYS}");
        return 0;
    }
    if options.keys {
        print!("{KEYS}");
        return 0;
    }
    if let Some(path) = &options.show {
        return show(path);
    }
    run(options)
}

/// The document to work on when none was named: the folder's README.
fn default_document() -> Option<PathBuf> {
    ["README.run", "README.md"]
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.is_file())
}

/// The text of a block or a line range, or the whole document.
///
/// Blocks are counted in the order their `name start` lines appear,
/// one-based, nested blocks included.
pub fn selection(
    text: &str,
    block: Option<usize>,
    lines: Option<(usize, usize)>,
) -> Result<String, String> {
    if let Some(number) = block {
        let all: Vec<&str> = text.lines().collect();
        let mut open: Vec<(&str, usize)> = Vec::new();
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        for (at, line) in all.iter().enumerate() {
            let trimmed = line.trim();
            if let Some(name) = trimmed.strip_suffix(" start") {
                if is_block_name(name) {
                    open.push((name, at));
                }
            } else if let Some(name) = trimmed.strip_suffix(" end") {
                if let Some(position) = open.iter().rposition(|(opened, _)| *opened == name) {
                    let (_, start) = open.remove(position);
                    blocks.push((start, at));
                }
            }
        }
        // A block left open runs to the end of the page.
        let last = all.len().saturating_sub(1);
        for (_, start) in open {
            blocks.push((start, last));
        }
        blocks.sort_by_key(|(start, _)| *start);
        return match blocks.get(number.saturating_sub(1)) {
            Some((start, end)) if number > 0 => Ok(all[*start..=*end].join("\n")),
            _ => Err(format!(
                "there is no block {number}: the page has {} blocks",
                blocks.len()
            )),
        };
    }
    if let Some((start, end)) = lines {
        let all: Vec<&str> = text.lines().collect();
        if start == 0 || start > all.len() {
            return Err(format!(
                "line {start} is not in the document: it has {} lines",
                all.len()
            ));
        }
        let end = end.min(all.len()).max(start);
        return Ok(all[start - 1..end].join("\n"));
    }
    Ok(text.to_string())
}

/// A runfile block name: a lowercase word with digits and hyphens.
fn is_block_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The prompt: the words typed, and the selection under them.
pub fn prompt_of(words: &[String], selection: &str) -> String {
    let words = words.join(" ");
    match (words.is_empty(), selection.is_empty()) {
        (true, true) => String::new(),
        (true, false) => selection.to_string(),
        (false, true) => words,
        (false, false) => format!("{words}\n\n{selection}"),
    }
}

/// Runs a conversation and applies the change the user approved.
fn run(options: Options) -> i32 {
    let document = options.file.clone().or_else(default_document);
    let text = match &document {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("ai: {}: {error}", path.display());
                return 1;
            }
        },
        None => String::new(),
    };
    let selection = match selection(&text, options.block, options.lines) {
        Ok(selection) => selection,
        Err(refusal) => {
            eprintln!("ai: {refusal}");
            return 1;
        }
    };
    let prompt = prompt_of(&options.prompt, &selection);

    if let Some(agent) = &options.agent {
        std::env::set_var("CONSOLE_AI_AGENT", agent);
    }
    if let Some(model) = &options.model {
        std::env::set_var("CONSOLE_AI_MODEL", model);
    }
    if let Some(script) = &options.script {
        std::env::set_var("CONSOLE_AI_SCRIPT", script);
    }
    let mut client = client::client_from_environment();
    let mut state = State::new(client.agent().to_string(), client.model().to_string());

    let approved = if options.print || !std::io::stdin().is_terminal() {
        if prompt.trim().is_empty() {
            eprintln!("ai: give a prompt or a selection to send");
            return 2;
        }
        let mut answers = std::io::stdin().lock();
        let mut out = std::io::stdout();
        session::run_headless(&mut state, &mut *client, &prompt, &mut answers, &mut out)
    } else {
        state.input = prompt;
        session::run_interactive(&mut state, &mut *client)
    };

    if !state.transcript.is_empty() {
        match save_transcript(&state, options.transcript.as_deref()) {
            Ok(path) => println!("transcript: {}", path.display()),
            Err(error) => eprintln!("ai: {error}"),
        }
    }

    let mut code = 0;
    for diff in approved {
        let Some(path) = &document else {
            eprintln!("ai: the change has no document to go into");
            code = 1;
            break;
        };
        match apply_to_document(path, &diff) {
            Ok((removed, added)) => {
                println!("applied to {}: -{removed} +{added} lines", path.display());
            }
            Err(error) => {
                eprintln!("ai: {error}");
                code = 1;
                break;
            }
        }
    }
    code
}

/// Writes the conversation as a runfile document and answers its path.
fn save_transcript(state: &State, wanted: Option<&Path>) -> Result<PathBuf, String> {
    let path = match wanted {
        Some(path) => path.to_path_buf(),
        None => state_dir().join("ai").join(format!("{}.run", now())),
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    std::fs::write(&path, state.transcript.to_runfile())
        .map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(path)
}

/// Writes an approved change into the document.
///
/// The old text must still be there: a diff made against another version is
/// refused rather than guessed at. The edit is recorded in the editor's audit
/// file, so what changed and who changed it is kept.
fn apply_to_document(path: &Path, diff: &Diff) -> Result<(usize, usize), String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let changed = diff.apply(&text).map_err(|error| error.to_string())?;
    std::fs::write(path, changed).map_err(|error| format!("{}: {error}", path.display()))?;
    let (removed, added) = diff.counts();
    let audit = state_dir().join("audit");
    if let Some(parent) = audit.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let line = format!("{} ai-edit {} -{removed} +{added}\n", now(), path.display());
    use std::io::Write as _;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&audit) {
        let _ = file.write_all(line.as_bytes());
    }
    Ok((removed, added))
}

/// The editor's state folder.
fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EDITOR_STATE_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/state/editor");
    }
    std::env::temp_dir().join("editor")
}

/// The seconds since the epoch, as a file name.
fn now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    format!("{seconds}")
}

/// Prints a saved conversation.
fn show(path: &Path) -> i32 {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let transcript = Transcript::parse(&text);
            if transcript.is_empty() {
                print!("{text}");
            } else {
                for block in transcript.blocks() {
                    println!("{}: {}", block.kind.name(), block.text);
                }
            }
            0
        }
        Err(error) => {
            eprintln!("ai: {}: {error}", path.display());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(words: &[&str]) -> Options {
        Options::parse(&words.iter().map(|word| word.to_string()).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn the_command_line_reads_options_and_the_prompt() {
        let parsed = options(&[
            "--file", "page.run", "--block", "3", "--lines", "2:4", "--agent", "opencode",
            "--model", "m", "--transcript", "t.run", "--print", "fix", "this",
        ]);
        assert_eq!(parsed.file, Some(PathBuf::from("page.run")));
        assert_eq!(parsed.block, Some(3));
        assert_eq!(parsed.lines, Some((2, 4)));
        assert_eq!(parsed.agent.as_deref(), Some("opencode"));
        assert_eq!(parsed.model.as_deref(), Some("m"));
        assert_eq!(parsed.transcript, Some(PathBuf::from("t.run")));
        assert!(parsed.print);
        assert_eq!(parsed.prompt, vec!["fix", "this"]);
    }

    #[test]
    fn the_command_line_refuses_bad_options() {
        assert!(Options::parse(&["--block".to_string()]).is_err());
        assert!(Options::parse(&["--block".to_string(), "x".to_string()]).is_err());
        assert!(Options::parse(&["--lines".to_string(), "4:2".to_string()]).is_err());
        assert!(Options::parse(&["--nope".to_string()]).is_err());
        assert_eq!(parse_lines("2:4").unwrap(), (2, 4));
        assert_eq!(parse_lines("2-4").unwrap(), (2, 4));
    }

    #[test]
    fn the_prompt_puts_the_words_over_the_selection() {
        assert_eq!(prompt_of(&[], "the block"), "the block");
        assert_eq!(prompt_of(&["fix".to_string()], ""), "fix");
        assert_eq!(
            prompt_of(&["fix".to_string()], "the block"),
            "fix\n\nthe block"
        );
        assert_eq!(prompt_of(&[], ""), "");
    }

    #[test]
    fn a_block_is_found_by_its_number() {
        let page = "\
title start
name: page
title end
chapter start
a paragraph
chapter end
paragraph start
last
paragraph end
";
        assert_eq!(
            selection(page, Some(1), None).unwrap(),
            "title start\nname: page\ntitle end"
        );
        assert_eq!(
            selection(page, Some(2), None).unwrap(),
            "chapter start\na paragraph\nchapter end"
        );
        assert_eq!(
            selection(page, Some(3), None).unwrap(),
            "paragraph start\nlast\nparagraph end"
        );
        assert!(selection(page, Some(4), None).is_err());
    }

    #[test]
    fn a_nested_block_is_counted_and_closed() {
        let page = "\
chapter start
paragraph start
inside
paragraph end
after
chapter end
";
        assert_eq!(
            selection(page, Some(1), None).unwrap(),
            "chapter start\nparagraph start\ninside\nparagraph end\nafter\nchapter end"
        );
        assert_eq!(
            selection(page, Some(2), None).unwrap(),
            "paragraph start\ninside\nparagraph end"
        );
    }

    #[test]
    fn lines_are_one_based_and_clamped() {
        let text = "one\ntwo\nthree\n";
        assert_eq!(selection(text, None, Some((2, 3))).unwrap(), "two\nthree");
        assert_eq!(selection(text, None, Some((1, 99))).unwrap(), "one\ntwo\nthree");
        assert!(selection(text, None, Some((9, 9))).is_err());
    }

    #[test]
    fn without_a_choice_the_whole_document_is_the_selection() {
        assert_eq!(selection("all\nof it", None, None).unwrap(), "all\nof it");
    }
}
