//! dispatch -- the command line dispatcher.
//!
//! The command enum and its parser, the renderers (sexp and json), the
//! check runner, the entries builder that feeds activate and remove,
//! `command_json` (the exact `--format json` document), and `run_cli`,
//! the executable entry that turns argv into an exit code.
//!
//! Rust translation of `package-manager/src/entry/dispatch.rkt`. The
//! `use` tree below mirrors its `require` list: every sibling module keeps
//! its Racket-relative path as a Rust module path.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use crate::entry::documents::{
    activate_document, apply_document, apply_preview, apply_rows_json, check_ok_lines, default_vault_dir, dir_text,
    display_ai_help, display_help, fetch_document, generation_document, held_document, json_text, lock_document,
    outdated_document, owner_document, owner_to_text, plan_document, query_owner,
    require_dir, rollback_generation, sorted_rktd_files, status_document,
    verify_document, verify_to_text, why_document, why_to_text, Json,
};
use crate::errors::error_type::{raise_state_error, state_error_exit_code, ErrorKind, StateError};
use crate::install::activate::{profile_activate, profile_hold, profile_remove};
use crate::install::apply::{scan_specs, state_apply};
use crate::machine::cancel::{make_cancel_source, CancelEvent};
use crate::machine::events_dir::events_dir;
use crate::narration::narration::{begin_run, end_run, skip, step, wait_for, with_op};
use crate::narration::print_console::{
    display_internal_error, display_state_error, display_result,
};
use crate::spec::plan::{derive_plans, package_plan_name, package_plan_store_dir};
use crate::spec::spec::{spec_install_dests, spec_name, spec_version, Spec};
use crate::spec::spec_read::read_spec_file;
use crate::store::lockfile::{
    lock_entry_commit, lock_entry_name, lock_entry_slot, lock_entry_version, lockfile_entries,
    read_lockfile,
};
use crate::store::update::{state_fetch, update_report};

// ---------------------------------------------------------------------------
// Commands (data, like everything crossing a boundary here)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Sexp,
    Json,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Sexp => "sexp",
            Format::Json => "json",
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The parsed command value. Each variant is one of the Racket command
/// structs; `format` is the output shape (`sexp` or `json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Check {
        dir: String,
        format: Format,
    },
    Help,
    /// `mcp`: serve the read-only tools over stdio.
    Mcp,
    Plan {
        specs: String,
        format: Format,
    },
    Lock {
        lockfile: String,
        format: Format,
    },
    Fetch {
        manifest: String,
        format: Format,
    },
    /// `lock` is the lockfile the declaration must agree with, or `None`
    /// to skip that check. `confirm` is the human gate: `false` prints the
    /// full plan and changes nothing, `true` is the only way the machine
    /// changes.
    Apply {
        specs: String,
        lock: Option<String>,
        confirm: bool,
        format: Format,
    },
    Update {
        vault: String,
        lockfile: String,
        profile: String,
        format: Format,
    },
    Activate {
        profile: String,
        specs: String,
        state: String,
        lock: Option<String>,
        format: Format,
    },
    Rollback {
        profile: String,
        n: String,
        format: Format,
    },
    Remove {
        profile: String,
        name: String,
        specs: String,
        state: String,
        format: Format,
    },
    Hold {
        profile: String,
        name: String,
        slot: String,
        format: Format,
    },
    Why {
        lockfile: String,
        manifest: String,
        name: String,
        format: Format,
    },
    Owner {
        profile: String,
        rel: String,
        format: Format,
    },
    Verify {
        vault: String,
        lockfile: String,
        name: String,
        format: Format,
    },
    Status {
        profile: String,
        lockfile: String,
        format: Format,
    },
    Held {
        profile: String,
        format: Format,
    },
    Outdated {
        vault: String,
        lockfile: String,
        profile: String,
        format: Format,
    },
    /// `ai`: one GitHub link to make installable, or `diagnose` for the
    /// last failed apply.
    Ai {
        arg: String,
        format: Format,
    },
    /// `errors`: the last failed apply, or `errors resume` to re-apply it.
    Errors {
        resume: bool,
        format: Format,
    },
}

impl Command {
    /// The format of every command; help has no format of its own.
    pub fn format(&self) -> Format {
        match self {
            Command::Check { format, .. }
            | Command::Plan { format, .. }
            | Command::Lock { format, .. }
            | Command::Fetch { format, .. }
            | Command::Apply { format, .. }
            | Command::Update { format, .. }
            | Command::Activate { format, .. }
            | Command::Rollback { format, .. }
            | Command::Remove { format, .. }
            | Command::Hold { format, .. }
            | Command::Why { format, .. }
            | Command::Owner { format, .. }
            | Command::Verify { format, .. }
            | Command::Status { format, .. }
            | Command::Held { format, .. }
            | Command::Outdated { format, .. }
            | Command::Ai { format, .. } => *format,
            Command::Errors { format, .. } => *format,
            Command::Help => Format::Sexp,
            Command::Mcp => Format::Sexp,
        }
    }

    pub fn dir(&self) -> &str {
        match self {
            Command::Check { dir, .. } => dir.as_str(),
            _ => panic!("Command::dir: not a check command"),
        }
    }

    pub fn specs(&self) -> &str {
        match self {
            Command::Plan { specs, .. }
            | Command::Apply { specs, .. }
            | Command::Activate { specs, .. }
            | Command::Remove { specs, .. } => specs.as_str(),
            _ => panic!("Command::specs: command has no specs operand"),
        }
    }

    pub fn lockfile(&self) -> &str {
        match self {
            Command::Lock { lockfile, .. }
            | Command::Update { lockfile, .. }
            | Command::Why { lockfile, .. }
            | Command::Verify { lockfile, .. }
            | Command::Status { lockfile, .. }
            | Command::Outdated { lockfile, .. } => lockfile.as_str(),
            _ => panic!("Command::lockfile: command has no lockfile operand"),
        }
    }

    pub fn manifest(&self) -> &str {
        match self {
            Command::Fetch { manifest, .. } | Command::Why { manifest, .. } => manifest.as_str(),
            _ => panic!("Command::manifest: command has no manifest operand"),
        }
    }

    pub fn lock(&self) -> Option<&str> {
        match self {
            Command::Apply { lock, .. } | Command::Activate { lock, .. } => lock.as_deref(),
            _ => panic!("Command::lock: command has no lock operand"),
        }
    }

    pub fn confirm(&self) -> bool {
        match self {
            Command::Apply { confirm, .. } => *confirm,
            _ => panic!("Command::confirm: not an apply command"),
        }
    }

    pub fn vault(&self) -> &str {
        match self {
            Command::Update { vault, .. }
            | Command::Verify { vault, .. }
            | Command::Outdated { vault, .. } => vault.as_str(),
            _ => panic!("Command::vault: command has no vault operand"),
        }
    }

    pub fn profile(&self) -> &str {
        match self {
            Command::Update { profile, .. }
            | Command::Activate { profile, .. }
            | Command::Rollback { profile, .. }
            | Command::Remove { profile, .. }
            | Command::Hold { profile, .. }
            | Command::Owner { profile, .. }
            | Command::Status { profile, .. }
            | Command::Held { profile, .. }
            | Command::Outdated { profile, .. } => profile.as_str(),
            _ => panic!("Command::profile: command has no profile operand"),
        }
    }

    pub fn state(&self) -> &str {
        match self {
            Command::Activate { state, .. } | Command::Remove { state, .. } => state.as_str(),
            _ => panic!("Command::state: command has no state operand"),
        }
    }

    pub fn n(&self) -> &str {
        match self {
            Command::Rollback { n, .. } => n.as_str(),
            _ => panic!("Command::n: not a rollback command"),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Command::Remove { name, .. }
            | Command::Hold { name, .. }
            | Command::Why { name, .. }
            | Command::Verify { name, .. } => name.as_str(),
            _ => panic!("Command::name: command has no name operand"),
        }
    }

    pub fn slot(&self) -> &str {
        match self {
            Command::Hold { slot, .. } => slot.as_str(),
            _ => panic!("Command::slot: not a hold command"),
        }
    }

    pub fn rel(&self) -> &str {
        match self {
            Command::Owner { rel, .. } => rel.as_str(),
            _ => panic!("Command::rel: not an owner command"),
        }
    }
}

/// `command?`: only values produced by `parse_args` are commands.
pub fn is_command(value: &Command) -> bool {
    matches!(
        value,
        Command::Check { .. }
            | Command::Help
            | Command::Mcp
            | Command::Plan { .. }
            | Command::Lock { .. }
            | Command::Fetch { .. }
            | Command::Apply { .. }
            | Command::Update { .. }
            | Command::Activate { .. }
            | Command::Rollback { .. }
            | Command::Remove { .. }
            | Command::Hold { .. }
            | Command::Why { .. }
            | Command::Owner { .. }
            | Command::Verify { .. }
            | Command::Status { .. }
            | Command::Held { .. }
            | Command::Outdated { .. }
            | Command::Ai { .. }
            | Command::Errors { .. }
    )
}

// ---------------------------------------------------------------------------
// Parsing (one flag pass, then one command pass)

/// `--format` in one place: default `Sexp`; a missing value, a duplicate
/// flag, or anything but `sexp`/`json` is a config error (exit 78).
pub fn parse_format(args: &[String]) -> Result<(Format, Vec<String>), StateError> {
    let mut format = Format::Sexp;
    let mut seen = false;
    let mut rest = Vec::new();
    let mut index = 0;

    while index < args.len() {
        if args[index] == "--format" {
            if seen {
                return Err(
                    config_error("duplicate --format flag").with_field("args", args.join(" "))
                );
            }
            let Some(value) = args.get(index + 1) else {
                return Err(
                    config_error("--format needs sexp or json").with_field("args", args.join(" "))
                );
            };
            format = match value.as_str() {
                "sexp" => Format::Sexp,
                "json" => Format::Json,
                _ => {
                    return Err(config_error("bad --format value")
                        .with_field("value", value.as_str())
                        .with_hint("--format takes sexp or json"))
                }
            };
            seen = true;
            index += 2;
        } else {
            rest.push(args[index].clone());
            index += 1;
        }
    }

    Ok((format, rest))
}

fn make_mcp(_operands: &[String], _format: Format) -> Command {
    Command::Mcp
}

fn make_plan(operands: &[String], format: Format) -> Command {
    Command::Plan {
        specs: operands[0].clone(),
        format,
    }
}

fn make_lock(operands: &[String], format: Format) -> Command {
    Command::Lock {
        lockfile: operands[0].clone(),
        format,
    }
}

fn make_fetch(operands: &[String], format: Format) -> Command {
    Command::Fetch {
        manifest: operands[0].clone(),
        format,
    }
}

fn make_apply(operands: &[String], format: Format) -> Command {
    Command::Apply {
        specs: operands[0].clone(),
        lock: None,
        confirm: false,
        format,
    }
}

fn make_update(operands: &[String], format: Format) -> Command {
    Command::Update {
        vault: operands[0].clone(),
        lockfile: operands[1].clone(),
        profile: operands[2].clone(),
        format,
    }
}

fn make_activate(operands: &[String], format: Format) -> Command {
    Command::Activate {
        profile: operands[0].clone(),
        specs: operands[1].clone(),
        state: operands[2].clone(),
        lock: None,
        format,
    }
}

fn make_rollback(operands: &[String], format: Format) -> Command {
    Command::Rollback {
        profile: operands[0].clone(),
        n: operands[1].clone(),
        format,
    }
}

fn make_remove(operands: &[String], format: Format) -> Command {
    Command::Remove {
        profile: operands[0].clone(),
        name: operands[1].clone(),
        specs: operands[2].clone(),
        state: operands[3].clone(),
        format,
    }
}

fn make_hold(operands: &[String], format: Format) -> Command {
    Command::Hold {
        profile: operands[0].clone(),
        name: operands[1].clone(),
        slot: operands[2].clone(),
        format,
    }
}

fn make_why(operands: &[String], format: Format) -> Command {
    Command::Why {
        lockfile: operands[0].clone(),
        manifest: operands[1].clone(),
        name: operands[2].clone(),
        format,
    }
}

fn make_owner(operands: &[String], format: Format) -> Command {
    Command::Owner {
        profile: operands[0].clone(),
        rel: operands[1].clone(),
        format,
    }
}

fn make_verify(operands: &[String], format: Format) -> Command {
    Command::Verify {
        vault: operands[0].clone(),
        lockfile: operands[1].clone(),
        name: operands[2].clone(),
        format,
    }
}

fn make_status(operands: &[String], format: Format) -> Command {
    Command::Status {
        profile: operands[0].clone(),
        lockfile: operands[1].clone(),
        format,
    }
}

fn make_held(operands: &[String], format: Format) -> Command {
    Command::Held {
        profile: operands[0].clone(),
        format,
    }
}

fn make_outdated(operands: &[String], format: Format) -> Command {
    Command::Outdated {
        vault: operands[0].clone(),
        lockfile: operands[1].clone(),
        profile: operands[2].clone(),
        format,
    }
}

fn make_ai(operands: &[String], format: Format) -> Command {
    Command::Ai {
        arg: operands[0].clone(),
        format,
    }
}

/// One row of the command table: name, operand count, maker over the
/// operand strings.
pub struct CommandEntry {
    pub name: &'static str,
    pub operands: usize,
    pub make: fn(&[String], Format) -> Command,
}

pub const COMMAND_TABLE: &[CommandEntry] = &[
    CommandEntry {
        name: "mcp",
        operands: 0,
        make: make_mcp,
    },
    CommandEntry {
        name: "plan",
        operands: 1,
        make: make_plan,
    },
    CommandEntry {
        name: "lock",
        operands: 1,
        make: make_lock,
    },
    CommandEntry {
        name: "fetch",
        operands: 1,
        make: make_fetch,
    },
    CommandEntry {
        name: "apply",
        operands: 1,
        make: make_apply,
    },
    CommandEntry {
        name: "update",
        operands: 3,
        make: make_update,
    },
    // activate is lifted out of this table by parse_args, which owns its
    // --lock flag exactly as it owns apply's; the entry stays so a lookup
    // still finds the name and the arity error is ours.
    CommandEntry {
        name: "activate",
        operands: 3,
        make: make_activate,
    },
    CommandEntry {
        name: "rollback",
        operands: 2,
        make: make_rollback,
    },
    CommandEntry {
        name: "remove",
        operands: 4,
        make: make_remove,
    },
    CommandEntry {
        name: "hold",
        operands: 3,
        make: make_hold,
    },
    CommandEntry {
        name: "why",
        operands: 3,
        make: make_why,
    },
    CommandEntry {
        name: "owner",
        operands: 2,
        make: make_owner,
    },
    CommandEntry {
        name: "verify",
        operands: 3,
        make: make_verify,
    },
    CommandEntry {
        name: "status",
        operands: 2,
        make: make_status,
    },
    CommandEntry {
        name: "held",
        operands: 1,
        make: make_held,
    },
    CommandEntry {
        name: "outdated",
        operands: 3,
        make: make_outdated,
    },
    CommandEntry {
        name: "ai",
        operands: 1,
        make: make_ai,
    },
];

/// Collects `--lock` and `--confirm` while keeping the operands in order.
///
/// `--confirm` takes no value: it is a gate crossed by naming it. `usage`
/// is the caller's own invocation, so a refusal quotes the command the
/// user actually typed.
fn parse_flag_args(
    args: &[String],
    usage: &str,
) -> Result<(Vec<String>, Option<String>, bool), StateError> {
    let mut operands = Vec::new();
    let mut lock: Option<String> = None;
    let mut confirm = false;
    let mut index = 0;

    while index < args.len() {
        if args[index] == "--confirm" {
            if confirm {
                return Err(
                    config_error("duplicate --confirm flag").with_field("args", args.join(" "))
                );
            }
            confirm = true;
            index += 1;
        } else if args[index] == "--lock" {
            if index + 1 >= args.len() {
                return Err(config_error("--lock needs a lockfile path")
                    .with_field("args", args.join(" "))
                    .with_hint(usage));
            }
            if lock.is_some() {
                return Err(
                    config_error("duplicate --lock flag").with_field("args", args.join(" "))
                );
            }
            lock = Some(args[index + 1].clone());
            index += 2;
        } else {
            operands.push(args[index].clone());
            index += 1;
        }
    }

    Ok((operands, lock, confirm))
}

pub fn parse_args(argv: &[String]) -> Result<Command, StateError> {
    let (format, args) = parse_format(argv)?;

    if args.is_empty() {
        return Ok(Command::Help);
    }
    if args.len() == 1 && (args[0] == "--help" || args[0] == "-h") {
        return Ok(Command::Help);
    }
    if args.len() == 2 && args[0] == "check" {
        return Ok(Command::Check {
            dir: args[1].clone(),
            format,
        });
    }
    if args[0] == "check" {
        return Err(config_error("check takes exactly one directory")
            .with_field("args", args.join(" ")));
    }
    if args[0] == "apply" {
        let (operands, lock, confirm) =
            parse_flag_args(&args[1..], "state apply <specs-dir> --lock LOCK")?;
        if operands.len() != 1 {
            return Err(config_error("apply takes exactly one specs directory")
                .with_field("args", args.join(" "))
                .with_hint("state apply <specs-dir> [--lock FILE] [--confirm]"));
        }
        return Ok(Command::Apply {
            specs: operands[0].clone(),
            lock,
            confirm,
            format,
        });
    }
    if args[0] == "activate" {
        // activate takes the same flags as apply, so it uses the same
        // parser; the only difference is that it has no --confirm,
        // because profile-activate IS the act.
        let (operands, lock, _confirm) = parse_flag_args(
            &args[1..],
            "state activate <profile> <specs-dir> <state> --lock LOCK",
        )?;
        if operands.len() != 3 {
            return Err(config_error(
                "activate takes a profile, a specs directory and a state root",
            )
            .with_field("args", args.join(" "))
            .with_hint("state activate <profile> <specs-dir> <state> [--lock FILE]"));
        }
        return Ok(Command::Activate {
            profile: operands[0].clone(),
            specs: operands[1].clone(),
            state: operands[2].clone(),
            lock,
            format,
        });
    }
    // `ai` takes one operand, but `runpm ai` alone and `runpm ai ...
    // --help` are help requests, not a missing or bogus URL.
    if args[0] == "ai"
        && (args.len() == 1
            || args[1..]
                .iter()
                .any(|arg| arg.as_str() == "--help" || arg.as_str() == "-h"))
    {
        return Ok(Command::Ai {
            arg: "help".to_string(),
            format,
        });
    }
    // `ai session [ID | --clear]` takes an optional second operand, which
    // the one-operand table below does not allow.
    if args[0] == "ai" && args.get(1).map(String::as_str) == Some("session") {
        if args.len() > 3 {
            return Err(config_error("ai session takes an id or --clear")
                .with_field("args", args.join(" ")));
        }
        return Ok(Command::Ai {
            arg: args[1..].join(" "),
            format,
        });
    }
    // `errors` shows the last failed apply; `errors resume` re-applies it.
    if args[0] == "errors" {
        let resume = match args.len() {
            1 => false,
            2 if args[1] == "resume" => true,
            _ => {
                return Err(config_error("errors takes no operand or exactly `resume`")
                    .with_field("args", args.join(" ")))
            }
        };
        return Ok(Command::Errors { resume, format });
    }
    if let Some(entry) = COMMAND_TABLE
        .iter()
        .find(|entry| entry.name == args[0].as_str())
    {
        let want = entry.operands;
        if args.len() - 1 != want {
            return Err(config_error(format!(
                "{} takes exactly {}{}",
                args[0],
                want,
                if want == 1 { " operand" } else { " operands" }
            ))
            .with_field("args", args.join(" ")));
        }
        return Ok((entry.make)(&args[1..], format));
    }
    if args[0].starts_with("--") && args[0] != "--help" && args[0] != "-h" {
        return Err(config_error("unknown flag")
            .with_field("flag", args[0].as_str())
            .with_hint("try `runpm --help`"));
    }

    Err(config_error("unknown command")
        .with_field("args", args.join(" "))
        .with_hint("try `runpm --help`"))
}

// ---------------------------------------------------------------------------
// Rendering

/// A command as data: the command name, its format, and its operand
/// strings in the order they were given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandDatum {
    pub name: &'static str,
    pub format: Format,
    pub operands: Vec<String>,
}

pub fn command_to_datum(cmd: &Command) -> CommandDatum {
    match cmd {
        Command::Check { dir, format } => CommandDatum {
            name: "check",
            format: *format,
            operands: vec![dir.clone()],
        },
        Command::Plan { specs, format } => CommandDatum {
            name: "plan",
            format: *format,
            operands: vec![specs.clone()],
        },
        Command::Lock { lockfile, format } => CommandDatum {
            name: "lock",
            format: *format,
            operands: vec![lockfile.clone()],
        },
        Command::Fetch { manifest, format } => CommandDatum {
            name: "fetch",
            format: *format,
            operands: vec![manifest.clone()],
        },
        Command::Apply {
            specs,
            lock,
            confirm,
            format,
        } => {
            let mut operands = vec![specs.clone()];
            if let Some(lock) = lock {
                operands.push(lock.clone());
            }
            operands.push(if *confirm { "yes" } else { "no" }.to_string());
            CommandDatum {
                name: "apply",
                format: *format,
                operands,
            }
        }
        Command::Update {
            vault,
            lockfile,
            profile,
            format,
        } => CommandDatum {
            name: "update",
            format: *format,
            operands: vec![vault.clone(), lockfile.clone(), profile.clone()],
        },
        Command::Activate {
            profile,
            specs,
            state,
            lock,
            format,
        } => {
            let mut operands = vec![profile.clone(), specs.clone(), state.clone()];
            if let Some(lock) = lock {
                operands.push(lock.clone());
            }
            CommandDatum {
                name: "activate",
                format: *format,
                operands,
            }
        }
        Command::Rollback { profile, n, format } => CommandDatum {
            name: "rollback",
            format: *format,
            operands: vec![profile.clone(), n.clone()],
        },
        Command::Remove {
            profile,
            name,
            specs,
            state,
            format,
        } => CommandDatum {
            name: "remove",
            format: *format,
            operands: vec![profile.clone(), name.clone(), specs.clone(), state.clone()],
        },
        Command::Hold {
            profile,
            name,
            slot,
            format,
        } => CommandDatum {
            name: "hold",
            format: *format,
            operands: vec![profile.clone(), name.clone(), slot.clone()],
        },
        Command::Why {
            lockfile,
            manifest,
            name,
            format,
        } => CommandDatum {
            name: "why",
            format: *format,
            operands: vec![lockfile.clone(), manifest.clone(), name.clone()],
        },
        Command::Owner { profile, rel, format } => CommandDatum {
            name: "owner",
            format: *format,
            operands: vec![profile.clone(), rel.clone()],
        },
        Command::Verify {
            vault,
            lockfile,
            name,
            format,
        } => CommandDatum {
            name: "verify",
            format: *format,
            operands: vec![vault.clone(), lockfile.clone(), name.clone()],
        },
        Command::Status {
            profile,
            lockfile,
            format,
        } => CommandDatum {
            name: "status",
            format: *format,
            operands: vec![profile.clone(), lockfile.clone()],
        },
        Command::Held { profile, format } => CommandDatum {
            name: "held",
            format: *format,
            operands: vec![profile.clone()],
        },
        Command::Outdated {
            vault,
            lockfile,
            profile,
            format,
        } => CommandDatum {
            name: "outdated",
            format: *format,
            operands: vec![vault.clone(), lockfile.clone(), profile.clone()],
        },
        Command::Ai { arg, format } => CommandDatum {
            name: "ai",
            format: *format,
            operands: vec![arg.clone()],
        },
        Command::Errors { resume, format } => CommandDatum {
            name: "errors",
            format: *format,
            operands: if *resume {
                vec!["resume".to_string()]
            } else {
                Vec::new()
            },
        },
        Command::Mcp => CommandDatum {
            name: "mcp",
            format: Format::Sexp,
            operands: Vec::new(),
        },
        Command::Help => CommandDatum {
            name: "help",
            format: Format::Sexp,
            operands: Vec::new(),
        },
    }
}

/// Stable sexp shape, for goldens.
pub fn command_to_sexp(cmd: &Command) -> String {
    let datum = command_to_datum(cmd);
    let operands: Vec<String> = datum
        .operands
        .iter()
        .map(|operand| racket_write_string(operand))
        .collect();
    format!(
        "({} {} ({}))",
        racket_write_string(datum.name),
        datum.format.as_str(),
        operands.join(" ")
    )
}

/// The envelope WITHOUT its closing brace: a command with result keys
/// appends `,"key":...` and then closes it.
pub fn command_envelope(cmd: &Command) -> String {
    let datum = command_to_datum(cmd);
    let operands: Vec<String> = datum
        .operands
        .iter()
        .map(|operand| racket_write_string(operand))
        .collect();
    format!(
        "{{\"name\":{},\"format\":{},\"operands\":[{}]",
        racket_write_string(datum.name),
        racket_write_string(datum.format.as_str()),
        operands.join(", ")
    )
}

/// The envelope closed, with no result keys.
pub fn command_to_json(cmd: &Command) -> String {
    let mut out = command_envelope(cmd);
    out.push('}');
    out
}

// ---------------------------------------------------------------------------
// Checking (one clean line per good spec, every error shown)

/// Validates every `.rktd` in the directory; 0 when all parse, 3 otherwise.
pub fn run_check(dir: &str) -> Result<i32, StateError> {
    require_dir(Path::new(dir))?;
    Ok(with_op(
        "check",
        &dir_text(dir),
        "every .rktd in the directory was validated",
        Some("read each spec; a bad one is reported and counted"),
        &[],
        || -> Result<i32, crate::narration::narration::OpError> {
            let mut failures = 0usize;
            for file in sorted_rktd_files(Path::new(dir))? {
                match read_spec_file(&file) {
                    Err(error) => {
                        skip(
                            "check",
                            &path_to_string(&file),
                            &format!("rejected: {}", error.message()),
                        );
                        display_state_error(&error);
                        failures += 1;
                    }
                    Ok(spec) => {
                        let label = format!(
                            "{} {}",
                            spec.name,
                            spec.version
                        );
                        step(
                            "check",
                            &label,
                            "the spec parsed and passed every field check",
                            Some(path_to_string(&file).as_str()),
                            &[],
                        );
                        display_result(&[format!(
                            "ok: {} {}",
                            spec.name,
                            spec.version
                        )]);
                    }
                }
            }
            if failures == 0 {
                Ok(0)
            } else {
                Ok(3)
            }
        },
    )?)
}

// ---------------------------------------------------------------------------
// THE ENTRIES BUILDER.
//
// profile-activate and profile-remove both take a list of
//   (name source rels)
// where rels are the RELATIVE paths a package installed. A lock entry
// carries no relative paths; those live in the spec's install form, so the
// walk here is spec-install-dests. The install directory is the store path
// apply writes to: <state>/store/<name>/<slot>/<version>-<hash12>/, which is
// package-plan-store-dir under "store".

/// One package's contribution to a profile generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileEntry {
    pub name: String,
    pub source: String,
    pub rels: Vec<String>,
}

/// Profile entries in the shape activate's generation builder wants.
fn to_activate_entries(entries: &[ProfileEntry]) -> Vec<crate::install::activate::Entry> {
    entries
        .iter()
        .map(|entry| crate::install::activate::Entry {
            name: entry.name.clone(),
            target: std::path::PathBuf::from(&entry.source),
            extra: entry.rels.clone(),
        })
        .collect()
}

pub fn profile_entries(
    specs_dir: &str,
    state_dir: &str,
) -> Result<Vec<ProfileEntry>, StateError> {
    // Preflight off: these packages are already installed, so there is
    // nothing to resolve against the vault yet, and refusing on a missing
    // source would be wrong here. The vault argument must still be a real
    // path string; state-dir is the honest stand-in because with preflight
    // off it is never read.
    let specs = wait_for(
        "activate",
        "read-declaration",
        "no package's install paths are known until its spec is read",
        Some(format!("read every spec under {}", specs_dir).as_str()),
        &[],
        || scan_specs(Path::new(specs_dir), Path::new(state_dir), false),
    )?;

    let by_name: HashMap<String, &Spec> = specs
        .iter()
        .map(|spec| (spec_name(spec).to_string(), spec))
        .collect();

    let plans = wait_for(
        "activate",
        "derive-plans",
        "the store path of a package is its resolved plan's, not its spec's",
        Some(format!("derive {} package(s) in resolve order", specs.len()).as_str()),
        &[],
        || derive_plans(&specs, &Vec::new(), &Vec::new()),
    )?;

    let mut entries = Vec::with_capacity(plans.len());
    for plan in &plans {
        let name = package_plan_name(plan);
        let spec = *by_name
            .get(name)
            .unwrap_or_else(|| panic!("no spec for package {}", name));
        entries.push(ProfileEntry {
            name: name.to_string(),
            source: path_to_string(
                &Path::new(state_dir)
                    .join("store")
                    .join(package_plan_store_dir(plan)),
            ),
            rels: spec_install_dests(spec),
        });
    }
    Ok(entries)
}

// ---------------------------------------------------------------------------
// command-json -- the exact --format json document

/// The exact `--format json` document: the envelope, then the command's
/// result keys. A STRING, not a JSON value: the envelope order is
/// documented and must not be left to a map printer.
pub fn command_json(cmd: &Command) -> Result<String, StateError> {
    let envelope = command_envelope(cmd);

    match cmd {
        Command::Plan { .. } => Ok(close_envelope(
            envelope,
            &[("packages", json_text(&Json::Array(plan_document(Path::new(cmd.specs()))?)))],
        )),
        Command::Check { .. } => Ok(close_envelope(
            envelope,
            &[("ok", json_text(&Json::Array(check_ok_lines(Path::new(cmd.dir()))?.into_iter().map(Json::String).collect())))],
        )),
        Command::Status { .. } => Ok(close_envelope(
            envelope,
            &[(
                "packages",
                json_text(&Json::Array(status_document(Path::new(cmd.profile()), Path::new(cmd.lockfile()))?)),
            )],
        )),
        Command::Held { .. } => Ok(close_envelope(
            envelope,
            &[("holds", json_text(&Json::Array(held_document(Path::new(cmd.profile()))?)))],
        )),
        Command::Outdated { .. } => Ok(close_envelope(
            envelope,
            &[(
                "report",
                json_text(&Json::array(
                    outdated_document(Path::new(cmd.vault()), Path::new(cmd.lockfile()), Path::new(cmd.profile()))?
                        .into_iter()
                        .map(Json::String)
                        .collect(),
                )),
            )],
        )),
        Command::Fetch { .. } => Ok(close_envelope(
            envelope,
            &[(
                "results",
                json_text(&Json::Array(fetch_document(Path::new(cmd.manifest()), None)?)),
            )],
        )),
        Command::Help => Ok(close_envelope(envelope, &[])),
        // The report is produced once by run_cli; rendering it again here
        // would run the whole job a second time.
        Command::Ai { .. } => Ok(close_envelope(envelope, &[])),
        Command::Errors { .. } => Ok(close_envelope(envelope, &[])),
        Command::Mcp => Ok(close_envelope(envelope, &[])),
        Command::Apply { .. } => {
            let confirmed = cmd.confirm();
            Ok(close_envelope(
                envelope,
                &[
                    ("confirmed", json_text(&Json::Bool(confirmed))),
                    ("applied", json_text(&Json::Bool(confirmed))),
                    (
                        "results",
                        json_text(&apply_rows_json(&apply_document(cmd.specs(), cmd.lock())?)),
                    ),
                ],
            ))
        }
        Command::Lock { .. } => Ok(close_envelope(
            envelope,
            &[("lock", json_text(&lock_document(Path::new(cmd.lockfile()))?))],
        )),
        Command::Why { .. } => Ok(close_envelope(
            envelope,
            &[(
                "why",
                json_text(&why_document(
                    Path::new(cmd.lockfile()),
                    Path::new(cmd.manifest()),
                    cmd.name(),
                )?),
            )],
        )),
        Command::Owner { .. } => Ok(close_envelope(
            envelope,
            &[(
                "owner",
                json_text(&owner_document(Path::new(cmd.profile()), cmd.rel())?),
            )],
        )),
        Command::Update { .. } => Ok(close_envelope(
            envelope,
            &[(
                "report",
                json_text(&Json::array(
                    outdated_document(Path::new(cmd.vault()), Path::new(cmd.lockfile()), Path::new(cmd.profile()))?
                        .into_iter()
                        .map(Json::String)
                        .collect(),
                )),
            )],
        )),
        Command::Verify { .. } => Ok(close_envelope(
            envelope,
            &[(
                "verify",
                json_text(&verify_document(
                    Path::new(cmd.vault()),
                    Path::new(cmd.lockfile()),
                    cmd.name(),
                )?),
            )],
        )),
        Command::Hold { .. } => Ok(close_envelope(
            envelope,
            &[(
                "pinned",
                json_text(&Json::Object(vec![
                    (
                        "profile".to_string(),
                        Json::String(cmd.profile().to_string()),
                    ),
                    ("name".to_string(), Json::String(cmd.name().to_string())),
                    ("slot".to_string(), Json::String(cmd.slot().to_string())),
                ])),
            )],
        )),
        Command::Rollback { .. } => {
            let generation = rollback_generation(Path::new(cmd.profile()), cmd.n())?;
            Ok(close_envelope(
                envelope,
                &[(
                    "generation",
                    json_text(&generation_document(&generation)),
                )],
            ))
        }
        Command::Activate { .. } => {
            let entries = profile_entries(cmd.specs(), cmd.state())?;
            let activate_entries: Vec<crate::install::activate::Entry> = entries
                .iter()
                .map(|entry| crate::install::activate::Entry {
                    name: entry.name.clone(),
                    target: std::path::PathBuf::from(&entry.source),
                    extra: entry.rels.clone(),
                })
                .collect();
            let specs = vec![cmd.specs().to_string()];
            let generation = profile_activate(
                &activate_entries,
                Path::new(cmd.profile()),
                crate::install::activate::ActivateOptions {
                    interface: cmd.profile(),
                    specs: &specs,
                    lock: cmd.lock(),
                },
            )?;
            Ok(close_envelope(
                envelope,
                &[(
                    "activated",
                    json_text(&activate_document(
                        cmd.specs(),
                        cmd.state(),
                        cmd.lock(),
                        &generation,
                    )),
                )],
            ))
        }
        Command::Remove { .. } => {
            let entries = profile_entries(cmd.specs(), cmd.state())?;
            let generation = profile_remove(Path::new(cmd.profile()), cmd.name(), &to_activate_entries(&entries))?;
            Ok(close_envelope(
                envelope,
                &[(
                    "generation",
                    json_text(&generation_document(&generation)),
                )],
            ))
        }
    }
}

// ---------------------------------------------------------------------------
// run-cli -- the executable entry: argv in, exit code out.

/// A failure that reaches `run_cli`'s handlers.
#[derive(Debug)]
pub enum CliFailure {
    /// An interrupted run: the cancel source is triggered and the exit
    /// code is 130.
    Break,
    /// A state error: printed, then mapped to its documented exit code.
    State(StateError),
    /// Anything else: printed, exit 70.
    Fail(Box<dyn std::error::Error>),
}

impl From<StateError> for CliFailure {
    fn from(error: StateError) -> Self {
        CliFailure::State(error)
    }
}

impl From<std::io::Error> for CliFailure {
    fn from(error: std::io::Error) -> Self {
        if error.kind() == std::io::ErrorKind::Interrupted {
            CliFailure::Break
        } else {
            CliFailure::Fail(Box::new(error) as Box<dyn std::error::Error>)
        }
    }
}

impl From<crate::entry::documents::StateError> for CliFailure {
    fn from(error: crate::entry::documents::StateError) -> Self {
        CliFailure::State(error.into())
    }
}

impl From<crate::install::activate::ActivateError> for CliFailure {
    fn from(error: crate::install::activate::ActivateError) -> Self {
        CliFailure::State(error.into())
    }
}

impl From<crate::store::lockfile::StateError> for CliFailure {
    fn from(error: crate::store::lockfile::StateError) -> Self {
        CliFailure::Fail(Box::new(error))
    }
}

/// Turns argv into an exit code. The run opens before parsing and closes
/// on every path, including the failing ones.
pub fn run_cli(raw_args: &[String]) -> i32 {
    let (cancel_evt, trigger_cancel) = make_cancel_source();

    // Every state invocation is a run: opening it here makes the feed
    // real for every command at once.
    begin_run("state", Some(events_dir("user").as_path()));

    let code = match run_cli_inner(raw_args, &cancel_evt) {
        Ok(code) => code,
        Err(CliFailure::Break) => {
            trigger_cancel();
            130
        }
        Err(CliFailure::State(error)) => {
            display_state_error(&error);
            state_error_exit_code(&error)
        }
        Err(CliFailure::Fail(error)) => {
            display_internal_error(&*error);
            70
        }
    };

    // The run closes on every path; a failure to close never hides the
    // exit code.
    let _ = end_run(&format!("exit={}", code));

    code
}

fn run_cli_inner(raw_args: &[String], cancel_evt: &CancelEvent) -> Result<i32, CliFailure> {
    let cmd = parse_args(raw_args)?;

    let _ = with_op(
        "cli",
        "state",
        "a command was requested",
        Some(raw_args.join(" ").as_str()),
        raw_args,
        || Ok::<i32, crate::narration::narration::OpError>(0),
    );

    match &cmd {
        Command::Help => {
            display_help();
            Ok(0)
        }
        Command::Ai { arg, format } => {
            if arg.as_str() == "help" {
                if *format == Format::Json {
                    display_result(&[command_json(&cmd)?]);
                } else {
                    display_ai_help();
                }
                return Ok(0);
            }
            let report = if arg.as_str() == "diagnose" {
                crate::ai::ai_command::run_diagnose()
            } else if arg.as_str() == "session" || arg.starts_with("session ") {
                let rest = arg["session".len()..].trim();
                crate::ai::ai_command::run_session(if rest.is_empty() {
                    None
                } else {
                    Some(rest)
                })
            } else {
                crate::ai::ai_command::run_install(arg)
            };
            if *format == Format::Json {
                display_result(&[ai_report_json(&cmd, &report)]);
            } else {
                for line in &report.lines {
                    display_result(&[line.as_str()]);
                }
            }
            Ok(if report.ok { 0 } else { 1 })
        }
        Command::Errors { resume, format } => {
            let report = if *resume {
                crate::ai::ai_command::run_errors_resume()
            } else {
                crate::ai::ai_command::run_errors_last()
            };
            if *format == Format::Json {
                display_result(&[ai_report_json(&cmd, &report)]);
            } else {
                for line in &report.lines {
                    display_result(&[line.as_str()]);
                }
            }
            Ok(if report.ok { 0 } else { 1 })
        }
        Command::Mcp => {
            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            let mut input = stdin.lock();
            let mut output = stdout.lock();
            crate::entry::mcp_read_only::serve_loop(&mut input, &mut output)
                .map_err(CliFailure::Fail)?;
            Ok(0)
        }
        Command::Check { .. } => Ok(run_check(cmd.dir())?),
        Command::Fetch { .. } => {
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&update_report(&state_fetch(
                    &default_vault_dir(),
                    Path::new(cmd.manifest()),
                )?));
            }
            Ok(0)
        }
        Command::Plan { .. } => {
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                for package in plan_document(Path::new(cmd.specs()))?.iter() {
                    display_result(&[format!("{}", package)]);
                }
            }
            Ok(0)
        }
        Command::Status { .. } => {
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                for package in status_document(Path::new(cmd.profile()), Path::new(cmd.lockfile()))?.iter() {
                    let held = if hash_ref(package, "held").as_bool().unwrap_or(false) {
                        " held"
                    } else {
                        ""
                    };
                    display_result(&[format!(
                        "{} {} [{}]{}",
                        hash_ref(package, "name"),
                        hash_ref(package, "version"),
                        hash_ref(package, "slot"),
                        held
                    )]);
                }
            }
            Ok(0)
        }
        Command::Held { .. } => {
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                for hold in held_document(Path::new(cmd.profile()))?.iter() {
                    display_result(&[format!(
                        "{} {}",
                        hash_ref(hold, "name"),
                        hash_ref(hold, "slot")
                    )]);
                }
            }
            Ok(0)
        }
        Command::Hold { .. } => {
            // hold pins a slot. The pin is the whole action; there is no
            // dry run, because nothing is fetched or built -- it records
            // an intent that later updates honour.
            profile_hold(Path::new(cmd.profile()), cmd.name(), cmd.slot())?;
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&[format!(
                    "pinned {} [{}] in {}",
                    cmd.name(),
                    cmd.slot(),
                    cmd.profile()
                )]);
            }
            Ok(0)
        }
        Command::Verify { .. } => {
            let verify = verify_document(Path::new(cmd.vault()), Path::new(cmd.lockfile()), cmd.name())?;
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&[verify_to_text(&[
                    hash_ref(&verify, "verdict"),
                    hash_ref(&verify, "ok"),
                    hash_ref(&verify, "detail"),
                ])]);
            }
            Ok(0)
        }
        Command::Update { .. } => {
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                for row in outdated_document(Path::new(cmd.vault()), Path::new(cmd.lockfile()), Path::new(cmd.profile()))? {
                    display_result(&[row]);
                }
            }
            Ok(0)
        }
        Command::Lock { .. } => {
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                let lockfile = read_lockfile(cmd.lockfile())?;
                for entry in lockfile_entries(&lockfile) {
                    display_result(&[format!(
                        "{} {} [{}] {}",
                        lock_entry_name(entry),
                        lock_entry_version(entry),
                        lock_entry_slot(entry),
                        lock_entry_commit(entry)
                    )]);
                }
            }
            Ok(0)
        }
        Command::Why { .. } => {
            let why = why_document(Path::new(cmd.lockfile()), Path::new(cmd.manifest()), cmd.name())?;
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&[why_to_text(&[
                    hash_ref(&why, "verdict"),
                    hash_ref(&why, "declared-by"),
                    hash_ref(&why, "version"),
                    hash_ref(&why, "files"),
                    hash_ref(&why, "run"),
                    hash_ref(&why, "why"),
                ])]);
            }
            Ok(0)
        }
        Command::Owner { .. } => {
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&[owner_to_text(&query_owner(Path::new(cmd.profile()), cmd.rel())?)]);
            }
            Ok(0)
        }
        Command::Apply { .. } => {
            if cmd.confirm() {
                let cancel = crate::install::apply::Cancel::from_event(cancel_evt);
                let rows = state_apply(
                    Path::new(cmd.specs()),
                    crate::install::apply::StateApplyOptions {
                        state: None,
                        manifest: None,
                        prefix: None,
                        vault: None,
                        lock: cmd.lock().map(Path::new),
                        dry_run: false,
                        cancel: Some(&cancel),
                    },
                )?;
                if cmd.format() == Format::Json {
                    display_result(&[command_json(&cmd)?]);
                } else {
                    display_result(&[format!(
                        "applied {} package(s) from {}",
                        rows.len(),
                        cmd.specs()
                    )]);
                }
            } else {
                // no --confirm: derive the plan, show it, change nothing,
                // exit 0. A preview is the ordinary answer, not a lesser
                // one, so this is not an error path.
                let rows = apply_document(cmd.specs(), cmd.lock())?;
                if cmd.format() == Format::Json {
                    display_result(&[command_json(&cmd)?]);
                } else {
                    display_result(&apply_preview(cmd.specs(), &rows));
                }
            }
            Ok(0)
        }
        Command::Outdated { .. } => {
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&outdated_document(
                    Path::new(cmd.vault()),
                    Path::new(cmd.lockfile()),
                    Path::new(cmd.profile()),
                )?);
            }
            Ok(0)
        }
        Command::Rollback { .. } => {
            let generation = rollback_generation(Path::new(cmd.profile()), cmd.n())?;
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&[format!(
                    "profile now points at {}",
                    path_to_string(&generation)
                )]);
            }
            Ok(0)
        }
        Command::Activate { .. } => {
            let entries = profile_entries(cmd.specs(), cmd.state())?;
            let activate_entries: Vec<crate::install::activate::Entry> = entries
                .iter()
                .map(|entry| crate::install::activate::Entry {
                    name: entry.name.clone(),
                    target: std::path::PathBuf::from(&entry.source),
                    extra: entry.rels.clone(),
                })
                .collect();
            let specs = vec![cmd.specs().to_string()];
            let generation = profile_activate(
                &activate_entries,
                Path::new(cmd.profile()),
                crate::install::activate::ActivateOptions {
                    interface: cmd.profile(),
                    specs: &specs,
                    lock: cmd.lock(),
                },
            )?;
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&[format!(
                    "activated; profile now points at {}",
                    path_to_string(&generation)
                )]);
            }
            Ok(0)
        }
        Command::Remove { .. } => {
            let entries = profile_entries(cmd.specs(), cmd.state())?;
            let generation = profile_remove(Path::new(cmd.profile()), cmd.name(), &to_activate_entries(&entries))?;
            if cmd.format() == Format::Json {
                display_result(&[command_json(&cmd)?]);
            } else {
                display_result(&[format!(
                    "removed {}; profile now points at {}",
                    cmd.name(),
                    path_to_string(&generation)
                )]);
            }
            Ok(0)
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers

fn config_error(message: impl Into<String>) -> StateError {
    let message = message.into();
    raise_state_error!(ErrorKind::Config, "state", message)
}

/// One ai job's report as the exact `--format json` document, built from
/// the report the job already produced (never by running it again).
fn ai_report_json(cmd: &Command, report: &crate::ai::ai_command::AiReport) -> String {
    let strings = |items: &[String]| {
        Json::array(items.iter().cloned().map(Json::String).collect())
    };
    close_envelope(
        command_envelope(cmd),
        &[
            ("ok", json_text(&Json::Bool(report.ok))),
            ("package", json_text(&Json::String(report.package.clone()))),
            ("manifest", json_text(&Json::String(report.manifest.clone()))),
            ("proof", json_text(&strings(report.proof.as_slice()))),
            ("lines", json_text(&strings(report.lines.as_slice()))),
        ],
    )
}

/// Appends `,"key":value` for each key and closes the envelope.
fn close_envelope(envelope: String, keys: &[(&str, String)]) -> String {
    let mut out = envelope;
    for (key, value) in keys {
        out.push_str(",\"");
        out.push_str(key);
        out.push_str("\":");
        out.push_str(value);
    }
    out.push('}');
    out
}

/// A path as a string, for the places that cross into string-only data.
fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Looks up a key in a document, failing loudly when it is absent.
fn hash_ref<'a>(document: &'a Json, key: &str) -> &'a Json {
    document
        .get(key)
        .unwrap_or_else(|| panic!("document has no key: {}", key))
}

/// Racket's `~s` for strings: quoted, with the escapes a JSON envelope
/// can carry. ASCII paths and package names round-trip exactly.
fn racket_write_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            control if (control as u32) < 0x20 || control as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04x}", control as u32));
            }
            other => out.push(other),
        }
    }
    out.push('"');
    out
}
