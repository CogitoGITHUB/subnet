//! Rust translation of `entry/dispatch/dispatch-git.rkt`.
//!
//! The three verbs ask the running editor over its hot path and print the
//! answer to the editor's console.

use std::collections::BTreeMap;
use std::path::{absolute, PathBuf};
use std::sync::{mpsc, OnceLock};

/// One hot-path request: the verb to run and its parameters, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotRequest {
    pub verb: String,
    pub params: Vec<(String, String)>,
}

/// One hot-path answer: the data map the editor sends back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HotAnswer {
    pub data: BTreeMap<String, String>,
}

/// A request in flight: the editor receives it, runs it, and sends the answer
/// back on `answer`.
///
/// Racket's request and answer ports become the two ends of this channel pair:
/// the caller keeps the receiving end of the answer, the editor keeps the
/// sending end, and the editor holds the receiving end of the calls.
#[derive(Debug)]
pub struct HotCall {
    pub request: HotRequest,
    pub answer: mpsc::Sender<HotAnswer>,
}

/// The hot path to the running editor, once the editor has installed its end.
static HOT_PATH: OnceLock<mpsc::Sender<HotCall>> = OnceLock::new();

/// Installs the editor's end of the hot path.
///
/// Returns whether it was installed: the first install wins and later ones are
/// dropped.
pub fn install_hot_path(calls: mpsc::Sender<HotCall>) -> bool {
    HOT_PATH.set(calls).is_ok()
}

/// Nearest Rust stand-in for Racket's `print-line`.
fn print_line(text: &str) {
    println!("{text}");
}

/// Nearest Rust stand-in for Racket's `path->complete-path`.
fn complete_path(file: &str) -> PathBuf {
    absolute(file).expect("the current directory is readable")
}

/// `hash-ref` with a default, over the data map of a hot-path answer.
///
/// The Racket code prints values with `~a`; plain strings are the nearest
/// Rust type for them.
fn field<'a>(data: &'a BTreeMap<String, String>, key: &str, default: &'a str) -> &'a str {
    data.get(key).map(String::as_str).unwrap_or(default)
}

/// Sends one request over the editor's hot path and returns its data map.
///
/// The call blocks until the editor answers. With no editor on the other end
/// (no hot path installed, or the editor gone) there is no answer, and the
/// empty map lets the verbs print the same defaults `hash-ref` would.
fn ask_hot(verb: &str, params: &[(&str, &str)]) -> BTreeMap<String, String> {
    let Some(calls) = HOT_PATH.get() else {
        return BTreeMap::new();
    };
    let request = HotRequest {
        verb: verb.to_string(),
        params: params
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect(),
    };
    let (answer, reply) = mpsc::channel();
    if calls.send(HotCall { request, answer }).is_err() {
        return BTreeMap::new();
    }
    match reply.recv() {
        Ok(answer) => answer.data,
        Err(_) => BTreeMap::new(),
    }
}

pub fn git_verb(args: &[String]) {
    let file = args.first().map(String::as_str).unwrap_or("");
    let path = complete_path(if file.is_empty() { "untitled" } else { file });
    let path_string = path.to_string_lossy();
    let data = ask_hot("git", &[("file", path_string.as_ref())]);
    // A BTreeMap iterates in key order, like the Racket code's `sort` by `symbol<?`.
    for (key, value) in &data {
        print_line(&format!("{key}: {value}"));
    }
}

pub fn git_diff_verb(args: &[String]) {
    let file = args.first().map(String::as_str).unwrap_or("");
    let asked = if args.len() < 2 { "unstaged" } else { args[1].as_str() };
    let path = complete_path(if file.is_empty() { "untitled" } else { file });
    let path_string = path.to_string_lossy();
    let data = ask_hot(
        "git-diff",
        &[("file", path_string.as_ref()), ("comparison", asked)],
    );
    let text = field(&data, "git-diff-text", "");
    let comparison = field(&data, "git-diff-comparison", "");
    let diff_file = field(&data, "git-diff-file", "");
    let hunks = field(&data, "git-diff-hunks", "0");
    if text.is_empty() {
        print_line(&format!("the comparison: {comparison}"));
        print_line(&format!("the file: {diff_file}"));
        print_line(&format!("the hunks: {hunks}"));
        let state = field(&data, "git-diff-state", "");
        if !state.is_empty() {
            print_line(&format!("the state: {state}"));
            print_line(&format!("the why: {}", field(&data, "git-diff-why", "")));
        }
    } else {
        print_line(&format!("the comparison: {comparison}"));
        print_line(&format!("the file: {diff_file}"));
        print_line(&format!("the hunks: {hunks}"));
        // `string-split` with `#:trim? #f`: keep empty lines.
        for line in text.split('\n') {
            print_line(line);
        }
    }
}

pub fn git_history_verb(args: &[String]) {
    let file = args.first().map(String::as_str).unwrap_or("");
    let path = complete_path(if file.is_empty() { "untitled" } else { file });
    let path_string = path.to_string_lossy();
    let data = ask_hot("git-history", &[("file", path_string.as_ref())]);
    let text = field(&data, "git-history-text", "");
    let commits = field(&data, "git-history-count", "0");
    if text.is_empty() {
        print_line(&format!("the commits: {commits}"));
        let state = field(&data, "git-history-state", "");
        if !state.is_empty() {
            print_line(&format!("the state: {state}"));
            print_line(&format!("the why: {}", field(&data, "git-history-why", "")));
        }
    } else {
        print_line(&format!("the commits: {commits}"));
        // `string-split` with `#:trim? #f`: keep empty lines.
        for line in text.split('\n') {
            print_line(line);
        }
    }
}
