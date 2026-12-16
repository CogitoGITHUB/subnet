//! Plugin loader: checks that a plugin is registered and that its manifest is
//! complete, asks state to verify the package, and calls the plugin through the
//! request/answer files the editor and its plugins share.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::machine::directories_shared::state_dir;
use crate::machine::run::run_program;
use crate::manifest::{manifest_missing, read_manifest};
use crate::seam::{seam_answer, seam_known, seam_request};
use crate::state::state_verify;

/// A dynamically typed value, the nearest Rust equivalent of the hashes the
/// plugin protocol passes around: maps keyed by strings whose values may be
/// booleans, numbers, strings, lists or other maps.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(i64),
    Str(String),
    List(Vec<Value>),
    Map(BTreeMap<String, Value>),
}

impl Value {
    /// Build a map from key/value pairs.
    pub fn map<const N: usize>(entries: [(&str, Value); N]) -> Self {
        Value::Map(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    /// Look a key up in a map; anything that is not a map has no keys.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(map) => map.get(key),
            _ => None,
        }
    }

    /// Truth as the protocol means it: everything except `false` is true.
    pub fn truthy(&self) -> bool {
        !matches!(self, Value::Bool(false))
    }

    /// The string inside a string value.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(text) => Some(text),
            _ => None,
        }
    }

    /// The items inside a list value.
    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Value::List(items) => Some(items),
            _ => None,
        }
    }
}

/// The file the editor writes a plugin call to.
pub fn request_file() -> &'static Path {
    static REQUEST: OnceLock<PathBuf> = OnceLock::new();
    REQUEST
        .get_or_init(|| state_dir().join("plugin-request.json"))
        .as_path()
}

/// The file a plugin writes its answer to.
pub fn answer_file() -> &'static Path {
    static ANSWER: OnceLock<PathBuf> = OnceLock::new();
    ANSWER
        .get_or_init(|| state_dir().join("plugin-answer.json"))
        .as_path()
}

/// What the editor knows about one plugin: whether it is registered, whether
/// its manifest is whole, and the manifest itself.
pub fn plugin_state(name: &str) -> Value {
    let manifest = read_manifest(name);
    let missing = manifest_missing(manifest.as_ref());
    let registered = manifest.is_some();
    let known = registered && missing.is_empty();
    let package = manifest
        .as_ref()
        .and_then(|manifest| manifest.get("package"))
        .cloned()
        .unwrap_or(Value::Bool(false));

    Value::map([
        ("name", Value::Str(name.to_string())),
        ("registered", Value::Bool(registered)),
        ("known", Value::Bool(known)),
        (
            "manifest",
            manifest.unwrap_or(Value::Bool(false)),
        ),
        ("missing", Value::List(missing)),
        ("package", package),
    ])
}

/// A sentence saying whether the package named by a manifest is installed and
/// verified, or what stops that question from being asked.
pub fn plugin_verdict(state: &Value) -> String {
    let manifest = state.get("manifest");
    let package = manifest.and_then(|manifest| manifest.get("package"));
    let vault = manifest.and_then(|manifest| manifest.get("vault"));
    let lockfile = manifest.and_then(|manifest| manifest.get("lockfile"));

    if !truthy(package) {
        return "the manifest names no package".to_string();
    }
    if !truthy(vault) {
        return "the manifest names no vault, so state cannot be asked".to_string();
    }
    if !truthy(lockfile) {
        return "the manifest names no lockfile, so state cannot be asked".to_string();
    }

    let answer = state_verify(
        vault.expect("vault was checked above"),
        lockfile.expect("lockfile was checked above"),
        package.expect("package was checked above"),
    );

    if truthy(answer.get("ok")) {
        "state says the package is there and verified".to_string()
    } else {
        format!("state says no: {}", get_str(&answer, "err", "").trim())
    }
}

/// Call a plugin with one editor call and its arguments, returning either the
/// plugin's answer or an error describing why it could not be asked.
pub fn call_plugin(name: &str, call: &str, args: &Value) -> Value {
    let state = plugin_state(name);

    if !truthy(state.get("registered")) {
        return failure(format!("the plugin {name} is not registered here"));
    }
    if !truthy(state.get("known")) {
        return failure(format!(
            "the plugin {name} is registered, but its manifest misses {}",
            missing_text(&state)
        ));
    }
    if !seam_known(call) {
        return failure(format!("the call {call} is not one the editor makes"));
    }

    let manifest = state.get("manifest");
    let request = request_file();
    let answer_path = answer_file();

    seam_request(request, call, args);
    if answer_path.exists() {
        let _ = std::fs::remove_file(answer_path);
    }

    let mut words: Vec<String> = manifest
        .and_then(|manifest| manifest.get("command"))
        .and_then(Value::as_list)
        .unwrap_or_default()
        .iter()
        .map(|word| word.as_str().unwrap_or_default().to_string())
        .collect();
    words.push(request.to_string_lossy().into_owned());
    words.push(answer_path.to_string_lossy().into_owned());

    let command = words
        .iter()
        .map(|word| shell_quote(word))
        .collect::<Vec<_>>()
        .join(" ");
    let result = run_program(&command, 30);
    let answer = seam_answer(answer_path);

    match answer {
        None => failure(format!(
            "the plugin {name} did not answer: {}",
            get_str(&result, "err", "").trim()
        )),
        Some(answer) => {
            let ok = answer
                .get("ok")
                .cloned()
                .unwrap_or(Value::Bool(false));
            let code = result
                .get("code")
                .cloned()
                .unwrap_or(Value::Number(-1));
            Value::map([("ok", ok), ("answer", answer), ("code", code)])
        }
    }
}

/// Load a plugin by asking it to describe itself.
pub fn load_plugin(name: &str) -> Value {
    let answer = call_plugin(name, "describe", &Value::Map(BTreeMap::new()));
    if truthy(answer.get("ok")) {
        answer
    } else {
        Value::map([
            ("ok", Value::Bool(false)),
            (
                "error",
                Value::Str(
                    get_str(&answer, "error", "the plugin did not answer").to_string(),
                ),
            ),
        ])
    }
}

/// The names a manifest is missing, joined for an error message.
fn missing_text(state: &Value) -> String {
    let missing = state
        .get("missing")
        .and_then(Value::as_list)
        .unwrap_or_default();

    if missing.is_empty() {
        "the manifest is whole".to_string()
    } else {
        missing
            .iter()
            .map(|symbol| symbol.as_str().unwrap_or_default())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// An error answer with no plugin result.
fn failure(error: String) -> Value {
    Value::map([
        ("ok", Value::Bool(false)),
        ("error", Value::Str(error)),
    ])
}

/// Quote one word for a POSIX shell.
fn shell_quote(word: &str) -> String {
    let safe = !word.is_empty()
        && word.chars().all(|character| {
            character.is_ascii_alphanumeric()
                || matches!(
                    character,
                    '_' | '-' | '.' | '/' | ':' | '@' | '%' | '+' | '=' | ','
                )
        });

    if safe {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// A value's truth, with an absent value counting as false.
fn truthy(value: Option<&Value>) -> bool {
    value.map(Value::truthy).unwrap_or(false)
}

/// A string field, or a default when the field is absent or not a string.
fn get_str<'a>(value: &'a Value, key: &str, default: &'a str) -> &'a str {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
}
