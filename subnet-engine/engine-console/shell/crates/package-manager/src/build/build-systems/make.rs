//! build-systems/make.rs -- the make and make-info words: build the
//! command, resolve the dir, hand back exe, argv and cwd. It spawns
//! nothing; the build executor runs it.

use std::path::{Path, PathBuf};

/// One element of a build-system's flat argument list.
///
/// A list such as `[Keyword("dir"), Str("/tmp"), Keyword("targets"), List(..)]`
/// stands for Racket's `'(#:dir "/tmp" #:targets ("all"))`. `Keyword` holds the
/// keyword's name without the leading `#:`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Keyword(String),
    Symbol(String),
    Str(String),
    Int(i64),
    Bool(bool),
    List(Vec<Arg>),
    None,
}

impl Arg {
    pub fn keyword(name: impl Into<String>) -> Self {
        Arg::Keyword(name.into())
    }

    pub fn str(value: impl Into<String>) -> Self {
        Arg::Str(value.into())
    }

    pub fn list(items: Vec<Arg>) -> Self {
        Arg::List(items)
    }
}

/// Look `key` up in a flat keyword/value argument list, returning `default`
/// when it is absent (or has no value after it).
fn arg_val(args: &[Arg], key: &str, default: Arg) -> Arg {
    for pair in args.windows(2) {
        if let Arg::Keyword(k) = &pair[0] {
            if k == key {
                return pair[1].clone();
            }
        }
    }
    default
}

/// `value` when it is a string, `default` otherwise.
fn as_string(value: Arg, default: &str) -> String {
    match value {
        Arg::Str(s) => s,
        _ => default.to_owned(),
    }
}

/// Every string in `value` when it is a list, nothing otherwise.
fn as_strings(value: Arg) -> Vec<String> {
    match value {
        Arg::List(items) => items
            .into_iter()
            .filter_map(|item| match item {
                Arg::Str(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Turn `#:vars` into make variable assignments: a string is a flag already
/// (`"CC=gcc"`), a two-element list becomes `"NAME=value"`.
fn vars_to_flags(value: Arg) -> Vec<String> {
    let items = match value {
        Arg::List(items) => items,
        _ => return Vec::new(),
    };
    items
        .into_iter()
        .filter_map(|item| match item {
            Arg::Str(s) => Some(s),
            Arg::List(pair) => {
                let parts: Vec<String> = pair
                    .into_iter()
                    .filter_map(|part| match part {
                        Arg::Str(s) => Some(s),
                        _ => None,
                    })
                    .collect();
                if parts.len() == 2 {
                    Some(format!("{}={}", parts[0], parts[1]))
                } else {
                    None
                }
            }
            _ => None,
        })
        .collect()
}

/// Resolve `dir` for the word `_kind`: an absolute path is used as is, a
/// relative one is looked for under `work` first and `source` second, and
/// falls back to `work`.
fn resolve_dir(_kind: &str, dir: &str, work: &Path, source: &Path) -> PathBuf {
    let dir = Path::new(dir);
    if dir.is_absolute() {
        return dir.to_path_buf();
    }
    let in_work = work.join(dir);
    if in_work.exists() {
        return in_work;
    }
    let in_source = source.join(dir);
    if in_source.exists() {
        return in_source;
    }
    in_work
}

/// `(listof any) path path -> (values string (listof string) path)`, make
pub fn make_command(args: &[Arg], work: &Path, source: &Path) -> (String, Vec<String>, PathBuf) {
    let dir = resolve_dir(
        "make",
        &as_string(arg_val(args, "dir", Arg::str(".")), "."),
        work,
        source,
    );
    let file = arg_val(args, "file", Arg::None);
    let targets = as_strings(arg_val(args, "targets", Arg::list(Vec::new())));
    let vars = vars_to_flags(arg_val(args, "vars", Arg::list(Vec::new())));
    let jobs = arg_val(args, "jobs", Arg::None);

    let mut argv = Vec::new();
    if let Arg::Str(file) = file {
        argv.push("-f".to_owned());
        argv.push(file);
    }
    argv.extend(targets);
    argv.extend(vars);
    match jobs {
        Arg::Int(n) => argv.push(format!("-j{n}")),
        Arg::Str(s) => argv.push(format!("-j{s}")),
        _ => argv.push(format!(
            "-j{}",
            std::thread::available_parallelism().map_or(1, |n| n.get())
        )),
    }

    ("make".to_owned(), argv, dir)
}

/// `(listof any) path path -> (values string (listof string) path)`, doc make
pub fn make_info_command(
    args: &[Arg],
    work: &Path,
    source: &Path,
) -> (String, Vec<String>, PathBuf) {
    let dir = resolve_dir(
        "make-info",
        &as_string(arg_val(args, "dir", Arg::str(".")), "."),
        work,
        source,
    );
    let targets = as_strings(arg_val(args, "targets", Arg::list(Vec::new())));
    ("make".to_owned(), targets, dir)
}
