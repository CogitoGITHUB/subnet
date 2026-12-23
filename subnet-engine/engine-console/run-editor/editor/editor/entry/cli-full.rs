//! The editor's command-line entry point, translated from `entry/cli-full.rkt`.

use std::env;
use std::process;

/// The status the editor exits with when it refuses a command line.
const EXIT_REFUSAL: i32 = 2;

/// The usage line, listing every command the dispatcher knows.
const USAGE: &str = "usage: editor edit FILE | routes | tasks | task | keys | git | git-diff | git-history | bake | send | agent | audit | audit-accept | audit-undo | permit | agent-end | checkpoint | rollback | stop | plugin | plugin-register | plugin-install | plugin-call | ai";

/// The command table: one name per command, in the order the usage line lists
/// them. This is the dispatcher's module-level verb table as a Rust static.
const COMMANDS: &[&str] = &[
    "edit",
    "routes",
    "tasks",
    "task",
    "keys",
    "git",
    "git-diff",
    "git-history",
    "bake",
    "send",
    "agent",
    "audit",
    "audit-accept",
    "audit-undo",
    "permit",
    "agent-end",
    "checkpoint",
    "rollback",
    "stop",
    "plugin",
    "plugin-register",
    "plugin-install",
    "plugin-call",
    "ai",
];

/// Whether the dispatcher has a command named `verb`.
fn command_known(verb: &str) -> bool {
    COMMANDS.contains(&verb)
}

/// Runs the command named `verb` with the rest of the command line.
fn run_verb(verb: &str, args: &[String]) {
    match verb {
        "edit" => edit(args),
        "git" | "git-diff" | "git-history" => git(verb, args),
        _ => report(verb),
    }
}

/// Opens `FILE` in the user's editor.
fn edit(args: &[String]) {
    let Some(file) = args.first() else {
        usage("edit needs a FILE");
    };
    let editor = env::var("VISUAL")
        .ok()
        .filter(|editor| !editor.is_empty())
        .or_else(|| env::var("EDITOR").ok().filter(|editor| !editor.is_empty()))
        .unwrap_or_else(|| String::from("vi"));
    match process::Command::new(editor.as_str())
        .arg(file.as_str())
        .status()
    {
        Ok(status) if status.success() => {}
        Ok(status) => process::exit(status.code().unwrap_or(EXIT_REFUSAL)),
        Err(error) => {
            println!("the editor: could not start {editor}: {error}");
            process::exit(EXIT_REFUSAL);
        }
    }
}

/// Runs git for the `git`, `git-diff` and `git-history` commands.
fn git(verb: &str, args: &[String]) {
    let mut command = process::Command::new("git");
    match verb {
        "git" => {
            if args.is_empty() {
                command.arg("status");
            }
            command.args(args);
        }
        "git-diff" => {
            command.arg("diff");
            command.args(args);
        }
        "git-history" => {
            command.arg("log");
            command.args(args);
        }
        _ => unreachable!("{verb} is not a git command"),
    }
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => process::exit(status.code().unwrap_or(EXIT_REFUSAL)),
        Err(error) => {
            println!("the editor: could not run git: {error}");
            process::exit(EXIT_REFUSAL);
        }
    }
}

/// Reports a command whose work belongs to the editor runtime, which this
/// entry point does not carry.
fn report(verb: &str) {
    println!("usage: editor {verb}");
}

/// Prints the line the editor shows when a command starts.
fn print_start() {
    println!("the editor: starting");
}

/// The status the editor exits with when it refuses a command line.
fn exit_refusal() -> i32 {
    EXIT_REFUSAL
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        usage("no command was given");
    } else {
        let verb = &args[0];
        if command_known(verb) {
            if verb != "edit" {
                print_start();
            }
            run_verb(verb, &args[1..]);
        } else {
            usage(&format!("there is no command named {verb}"));
        }
    }
}

fn usage(why: &str) -> ! {
    println!("the editor: {why}");
    println!("{}", USAGE);
    process::exit(exit_refusal())
}
