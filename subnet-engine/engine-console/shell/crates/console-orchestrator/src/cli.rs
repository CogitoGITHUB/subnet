//! The command line: one verb per thing the orchestrator knows, and one
//! answer as text (JSON where the answer is data).
//!
//! Why: every front end - a key, a script, an agent - calls the same words, so
//! the words are the interface and this file is their only reader.
//! Called by: main.rs.

use crate::approval;
use crate::audit;
use crate::bus;
use crate::error::{Error, Result};
use crate::ledger;
use crate::mcp;
use crate::policy;
use crate::state_root::state_root;
use crate::store::{self, Store};

/// Runs one command line and gives back the text to print.
pub fn run(argv: &[String]) -> Result<String> {
    let words: Vec<&str> = argv.iter().map(|word| word.as_str()).collect();
    match words.as_slice() {
        ["store", "path"] => Ok(format!("{}\n", state_root().display())),
        ["policy", tool] => Ok(format!(
            "{}: {}\n",
            tool,
            policy::decide(tool, &[], &[]).name()
        )),
        ["mcp", "serve"] => {
            mcp::serve()?;
            Ok(String::new())
        }
        ["mcp", "tools"] => Ok(mcp::TOOLS
            .iter()
            .map(|tool| format!("{}  {}\n", tool.name, tool.description))
            .collect()),
        ["agent", rest @ ..] => agent_command(&mut *store::open(&state_root())?, rest),
        ["send", from, to, text @ ..] => {
            let mut store = store::open(&state_root())?;
            let key = bus::send(&mut *store, from, to, &text.join(" "))?;
            Ok(format!("{key}\n"))
        }
        ["inbox", handle] => {
            let store = store::open(&state_root())?;
            Ok(bus::inbox(&*store, handle)
                .iter()
                .map(|(key, _)| format!("{key}\n"))
                .collect())
        }
        ["ledger", rest @ ..] => ledger_command(&mut *store::open(&state_root())?, rest),
        ["approval", rest @ ..] => approval_command(&mut *store::open(&state_root())?, rest),
        ["loop", rest @ ..] => loop_command(&mut *store::open(&state_root())?, rest),
        ["backend", rest @ ..] => backend_command(&mut *store::open(&state_root())?, rest),
        ["harness", rest @ ..] => harness_command(&mut *store::open(&state_root())?, rest),
        ["budget", rest @ ..] => budget_command(&mut *store::open(&state_root())?, rest),
        ["route", rest @ ..] => route_command(&mut *store::open(&state_root())?, rest),
        ["audit", rest @ ..] => audit_command(&mut *store::open(&state_root())?, rest),
        ["kill", rest @ ..] => kill_command(rest),
        ["tools", rest @ ..] => tools_command(rest),
        ["task", rest @ ..] => list_or_show(&mut *store::open(&state_root())?, "task", rest),
        ["session", "open", name, folder] => {
            let mut store = store::open(&state_root())?;
            crate::session::open(&mut *store, name, folder)?;
            Ok(format!("opened {name} in {folder}\n"))
        }
        ["session", "list"] => {
            let store = store::open(&state_root())?;
            Ok(crate::session::names(&*store)
                .iter()
                .map(|name| format!("{name}\n"))
                .collect())
        }
        ["session", rest @ ..] => {
            list_or_show(&mut *store::open(&state_root())?, "session", rest)
        }
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            format!(
                "there is no command named {}; try agent, task, session, approval, audit, kill, policy, mcp or store",
                words.join(" ")
            ),
        )),
    }
}

/// Lists one kind, or shows one record of it as JSON.
fn list_or_show(store: &mut dyn Store, kind: &str, rest: &[&str]) -> Result<String> {
    match rest {
        [] | ["list"] => Ok(format!("{}: {} record(s)\n", kind, store.all(kind).len())),
        ["show", key] => match store.get(kind, key) {
            Some(value) => Ok(format!("{}\n", runfile::data::json::json_to_text(value))),
            None => Err(Error::new(
                "orchestrator.not-found",
                format!("no {kind} named {key}"),
            )),
        },
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            format!("{kind} takes list or show NAME"),
        )),
    }
}

/// The agent words on the bus: register, list, show, and the supervisor's
/// spawn, stop, status and logs.
fn agent_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        ["register", handle, tail @ ..] => {
            bus::register(
                store,
                &bus::Member {
                    handle: handle.to_string(),
                    kind: flag(tail, "--kind").unwrap_or("agent").to_string(),
                    session: flag(tail, "--session").unwrap_or("main").to_string(),
                },
            )?;
            Ok(format!("registered {handle}\n"))
        }
        ["spawn", handle, tail @ ..] => {
            let session = flag(tail, "--session").unwrap_or("main");
            let backend = match flag(tail, "--backend") {
                Some(backend) => backend.to_string(),
                None => {
                    let role = flag(tail, "--route").unwrap_or("default");
                    crate::spend::resolve(store, role)
                        .ok_or_else(|| {
                            Error::new(
                                "orchestrator.not-found",
                                format!("no route for {role}; set one with route set {role} BACKEND"),
                            )
                        })?
                        .to_string()
                }
            };
            let prompt = flag(tail, "--prompt").unwrap_or("");
            let pid = crate::supervisor::spawn(
                store,
                &state_root(),
                handle,
                session,
                &backend,
                prompt,
            )?;
            Ok(format!("spawned {handle} as {pid}\n"))
        }
        ["stop", handle] => {
            crate::supervisor::stop(store, handle)?;
            Ok(format!("stopped {handle}\n"))
        }
        ["status"] | ["status", "reap"] => {
            let reaped = crate::supervisor::reap(store)?;
            let mut out = String::new();
            for (process, alive) in crate::supervisor::statuses(store) {
                out.push_str(&format!(
                    "{} {} {} {}\n",
                    process.handle,
                    process.pid,
                    process.status,
                    if alive { "alive" } else { "gone" }
                ));
            }
            for handle in reaped {
                out.push_str(&format!("reaped {handle}\n"));
            }
            Ok(out)
        }
        ["logs", handle] => {
            let process = crate::supervisor::find(store, handle)?;
            let (out, err) = crate::supervisor::log_paths(&state_root(), &process.handle);
            Ok(format!("{}\n{}\n", out.display(), err.display()))
        }
        [] | ["list"] => Ok(format!(
            "agents {}\n",
            bus::members(store)
                .iter()
                .map(|(handle, _)| handle.as_str())
                .collect::<Vec<&str>>()
                .join(" ")
        )),
        ["show", handle] => match store.get(bus::AGENT, handle) {
            Some(value) => Ok(format!("{}\n", runfile::data::json::json_to_text(value))),
            None => Err(Error::new(
                "orchestrator.not-found",
                format!("no agent named {handle}"),
            )),
        },
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "agent takes register HANDLE [--kind K] [--session S], spawn HANDLE [--session S] [--backend B | --route R] [--prompt P], stop HANDLE, status, logs HANDLE, list or show HANDLE",
        )),
    }
}

/// The value after `name` in a list of words, when it is there.
fn flag<'a>(words: &[&'a str], name: &str) -> Option<&'a str> {
    words
        .windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1])
}

/// The ledger words: list, read, reply, waiting.
fn ledger_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        [] | ["list"] => Ok(ledger::events(store)
            .iter()
            .map(|(key, _)| format!("{key}\n"))
            .collect()),
        ["read", key] => Ok(format!("{}\n", ledger::read(store, key, "cli")?)),
        ["reply", key, text @ ..] => Ok(format!(
            "{}\n",
            ledger::reply(store, key, "cli", &text.join(" "))?
        )),
        ["waiting", handle] => {
            let keys = ledger::waiting(store, handle);
            Ok(if keys.is_empty() {
                String::from("nothing waiting\n")
            } else {
                keys.join("\n") + "\n"
            })
        }
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "ledger takes list, read KEY, reply KEY TEXT or waiting HANDLE",
        )),
    }
}

/// The approval words: request, list, allow, deny, state.
fn approval_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        ["request", agent, action, tail @ ..] => {
            let key = approval::request(store, agent, action, flag(tail, "--reason").unwrap_or(""))?;
            Ok(format!("{key}\n"))
        }
        [] | ["list"] => Ok(approval::pending(store)
            .iter()
            .map(|key| format!("{key}\n"))
            .collect()),
        ["allow", key, tail @ ..] => {
            approval::decide(store, key, true, flag(tail, "--by").unwrap_or("person"))?;
            Ok(format!("allowed {key}\n"))
        }
        ["deny", key, tail @ ..] => {
            approval::decide(store, key, false, flag(tail, "--by").unwrap_or("person"))?;
            Ok(format!("denied {key}\n"))
        }
        ["state", key] => match approval::state(store, key) {
            Some(state) => Ok(format!("{state}\n")),
            None => Err(Error::new(
                "orchestrator.not-found",
                format!("no approval {key}"),
            )),
        },
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "approval takes request AGENT ACTION [--reason R], list, allow KEY [--by B], deny KEY [--by B] or state KEY",
        )),
    }
}

/// The backend words: define, list, show, argv.
fn backend_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        ["define", name, command, prompt] => {
            crate::backend::define(store, name, command, prompt)?;
            Ok(format!("defined {name}\n"))
        }
        [] | ["list"] => Ok(crate::backend::names(store)
            .iter()
            .map(|name| format!("{name}\n"))
            .collect()),
        ["show", name] => match crate::backend::command(store, name) {
            Some(command) => Ok(format!("{command}\n")),
            None => Err(Error::new(
                "orchestrator.not-found",
                format!("no backend {name}"),
            )),
        },
        ["argv", name, prompt @ ..] => match crate::backend::argv(store, name, &prompt.join(" ")) {
            Some(words) => Ok(format!("{}\n", words.join(" "))),
            None => Err(Error::new(
                "orchestrator.not-found",
                format!("no backend {name}"),
            )),
        },
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "backend takes define NAME COMMAND PROMPT, list, show NAME or argv NAME PROMPT",
        )),
    }
}

/// The harness words: one real turn of a backend, and the turns kept.
fn harness_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        ["run", name, prompt @ ..] => {
            let (key, turn) =
                crate::harness::run(store, &state_root(), name, &prompt.join(" "))?;
            let mut out = turn.out;
            if !turn.err.is_empty() {
                out.push_str(&turn.err);
            }
            out.push_str(&format!("turn {key} exit {}\n", turn.exit));
            Ok(out)
        }
        [] | ["turns"] => Ok(crate::harness::turns(store)
            .iter()
            .map(|key| format!("{key}\n"))
            .collect()),
        ["show", key] => match crate::harness::turn(store, key) {
            Some(value) => Ok(format!("{}\n", runfile::data::json::json_to_text(value))),
            None => Err(Error::new(
                "orchestrator.not-found",
                format!("no turn {key}"),
            )),
        },
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "harness takes run BACKEND PROMPT, turns or show KEY",
        )),
    }
}

/// The budget words: open, charge, left, over, list.
fn budget_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        ["open", name, cap] => {
            let cap = units(cap)?;
            crate::spend::open(store, name, cap)?;
            Ok(format!("opened {name} with {cap}\n"))
        }
        ["charge", name, amount] => {
            let amount = units(amount)?;
            let left = crate::spend::charge(store, name, amount)?;
            Ok(format!("{left}\n"))
        }
        ["left", name] => match crate::spend::remaining(store, name) {
            Some(left) => Ok(format!("{left}\n")),
            None => Err(Error::new(
                "orchestrator.not-found",
                format!("no budget {name}; open it first"),
            )),
        },
        ["over", name] => Ok(format!(
            "{}\n",
            if crate::spend::over(store, name) {
                "yes"
            } else {
                "no"
            }
        )),
        [] | ["list"] => Ok(store
            .all(crate::spend::BUDGET)
            .iter()
            .map(|(name, record)| {
                let cap = record
                    .as_object()
                    .and_then(|o| o.get("cap"))
                    .and_then(number)
                    .unwrap_or(0);
                let spent = record
                    .as_object()
                    .and_then(|o| o.get("spent"))
                    .and_then(number)
                    .unwrap_or(0);
                format!("{name} {spent}/{cap}\n")
            })
            .collect()),
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "budget takes open NAME CAP, charge NAME AMOUNT, left NAME, over NAME or list",
        )),
    }
}

/// The route words: one place that decides which backend a role goes to.
fn route_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        ["set", role, backend] => {
            crate::spend::route(store, role, backend)?;
            Ok(format!("{role} -> {backend}\n"))
        }
        ["show", role] | ["resolve", role] => Ok(match crate::spend::resolve(store, role) {
            Some(backend) => format!("{backend}\n"),
            None => Err(Error::new(
                "orchestrator.not-found",
                format!("no route for {role}"),
            ))?,
        }),
        [] | ["list"] => Ok(crate::spend::routes(store)
            .iter()
            .map(|(role, backend)| format!("{role} -> {backend}\n"))
            .collect()),
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "route takes set ROLE BACKEND, show ROLE, resolve ROLE or list",
        )),
    }
}

/// One whole number, as a budget counts it.
fn units(word: &str) -> Result<u64> {
    word.parse().map_err(|_| {
        Error::new(
            "orchestrator.bad-argument",
            format!("{word} is not a whole number"),
        )
    })
}

/// A JSON number as a whole number, when it is one.
fn number(value: &runfile::data::json::JsonValue) -> Option<u64> {
    match value {
        runfile::data::json::JsonValue::Number(runfile::data::json::JsonNumber::Integer(n))
            if *n >= 0 =>
        {
            Some(*n as u64)
        }
        _ => None,
    }
}

/// The loop words: start, next, finish, reason.
fn loop_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        ["start", name, cap] => {
            let rounds: usize = cap.parse().map_err(|_| {
                Error::new(
                    "orchestrator.bad-argument",
                    format!("{cap} is not a round count"),
                )
            })?;
            crate::r#loop::start(store, name, rounds)?;
            Ok(format!("started {name} with {rounds} rounds\n"))
        }
        ["next", name] => Ok(match crate::r#loop::next(store, name)? {
            true => String::from("run\n"),
            false => String::from("stop\n"),
        }),
        ["finish", name, reason @ ..] => {
            let joined = reason.join(" ");
            let reason = if joined.is_empty() {
                "complete"
            } else {
                joined.as_str()
            };
            crate::r#loop::finish(store, name, reason)?;
            Ok(format!("stopped {name}: {reason}\n"))
        }
        ["reason", name] => Ok(match crate::r#loop::reason(store, name) {
            Some(reason) => format!("{reason}\n"),
            None => String::from("running\n"),
        }),
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "loop takes start NAME CAP, next NAME, finish NAME [REASON] or reason NAME",
        )),
    }
}

/// The audit words: add, list, check.
fn audit_command(store: &mut dyn Store, rest: &[&str]) -> Result<String> {
    match rest {
        ["add", kind, agent, detail @ ..] => {
            let key = audit::append(store, kind, agent, &detail.join(" "))?;
            Ok(format!("{key}\n"))
        }
        [] | ["list"] => Ok(audit::entries(store)
            .iter()
            .map(|(key, entry)| {
                let kind = entry
                    .as_object()
                    .and_then(|o| o.get("kind"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                format!("{key} {kind}\n")
            })
            .collect()),
        ["check"] => Ok(match audit::intact(store) {
            true => String::from("intact\n"),
            false => String::from("broken\n"),
        }),
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "audit takes add KIND AGENT DETAIL, list or check",
        )),
    }
}

/// The tool words: find NEED lists what the machine already has.
fn tools_command(rest: &[&str]) -> Result<String> {
    match rest {
        ["find", need @ ..] => {
            let need = need.join(" ");
            let found = crate::discover::find(&need);
            if found.is_empty() {
                return Ok(format!("nothing matches {need}\n"));
            }
            Ok(found
                .iter()
                .map(|found| format!("{:<8} {} - {}\n", found.from, found.name, found.about))
                .collect())
        }
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "tools takes find NEED",
        )),
    }
}

/// The kill switch words: status, set, clear.
fn kill_command(rest: &[&str]) -> Result<String> {
    let root = state_root();
    match rest {
        [] | ["status"] => Ok(match crate::kill::is_set(&root) {
            Some(reason) => format!("stopped: {reason}\n"),
            None => String::from("running\n"),
        }),
        ["set", reason @ ..] => {
            let reason = if reason.is_empty() {
                String::from("stopped by a person")
            } else {
                reason.join(" ")
            };
            crate::kill::set(&root, &reason)
                .map_err(|e| Error::new("orchestrator.kill", format!("cannot set the kill switch: {e}")))?;
            Ok(format!("stopped: {reason}\n"))
        }
        ["clear"] => {
            crate::kill::clear(&root)
                .map_err(|e| Error::new("orchestrator.kill", format!("cannot clear the kill switch: {e}")))?;
            Ok(String::from("running\n"))
        }
        _ => Err(Error::new(
            "orchestrator.unknown-command",
            "kill takes status, set [REASON] or clear",
        )),
    }
}#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_word_names_the_ones_that_exist() {
        let error = run(&[String::from("nope")]).unwrap_err();
        assert_eq!(error.code, "orchestrator.unknown-command");
        assert!(error.message.contains("agent"));
    }

    #[test]
    fn store_path_says_the_one_folder() {
        let answer = run(&[String::from("store"), String::from("path")]).unwrap();
        assert!(answer.trim().ends_with("console-orchestrator"));
    }
}
