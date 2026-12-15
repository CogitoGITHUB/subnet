//! Plugin verbs and a standard-library plugin host.
//!
//! The verbs only need a small set of operations from the editor: the plugin
//! list, the state of one plugin, manifest I/O, installation, calls into a
//! plugin, and a line-oriented output sink.  [`PluginHost`] names those
//! operations and [`StdPluginHost`] supplies a complete implementation using
//! only the Rust standard library.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

/// A dynamically shaped value used by manifests and plugin answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// A boolean flag.
    Bool(bool),
    /// Text.
    Text(String),
    /// A bare symbol.
    Symbol(String),
    /// A list of text items.
    List(Vec<String>),
    /// A nested mapping.
    Hash(Hash),
}

/// The mapping shape passed between plugin operations.
pub type Hash = HashMap<String, Value>;

impl fmt::Display for Value {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(true) => formatter.write_str("#t"),
            Value::Bool(false) => formatter.write_str("#f"),
            Value::Text(text) | Value::Symbol(text) => formatter.write_str(text),
            Value::List(items) => formatter.write_str(&format!("({})", items.join(" "))),
            Value::Hash(hash) => {
                let mut entries: Vec<(&String, &Value)> = hash.iter().collect();
                entries.sort_by(|left, right| left.0.cmp(right.0));
                let entries: Vec<String> = entries
                    .into_iter()
                    .map(|(key, value)| format!("({key} . {value})"))
                    .collect();
                formatter.write_str(&format!("#hash({})", entries.join(" ")))
            }
        }
    }
}

impl Value {
    fn as_hash(&self) -> Option<&Hash> {
        match self {
            Value::Hash(hash) => Some(hash),
            _ => None,
        }
    }

    fn as_list(&self) -> Option<&[String]> {
        match self {
            Value::List(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(text) | Value::Symbol(text) => Some(text),
            _ => None,
        }
    }
}

/// A nested hash value, when the field holds one.
fn field_hash<'a>(hash: &'a Hash, key: &str) -> Option<&'a Hash> {
    hash.get(key).and_then(Value::as_hash)
}

/// A boolean field, defaulting to false.
fn field_bool(hash: &Hash, key: &str) -> bool {
    hash.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// A list field, defaulting to an empty list.
fn field_list(hash: &Hash, key: &str) -> Vec<String> {
    hash.get(key)
        .and_then(Value::as_list)
        .map(|items| items.to_vec())
        .unwrap_or_default()
}

/// A field rendered as text, or the supplied default when it is absent.
fn field_shown(hash: &Hash, key: &str, default: &str) -> String {
    hash.get(key)
        .map(ToString::to_string)
        .unwrap_or_else(|| default.to_string())
}

/// The state the host keeps for one plugin.
#[derive(Clone, Debug, Default)]
pub struct PluginRecord {
    /// The parsed manifest, when one is registered.
    pub manifest: Option<Hash>,
    /// The package that supplied the plugin.
    pub package: Option<String>,
    /// Whether the plugin is registered with this host.
    pub known: bool,
    /// Manifest fields that are still missing.
    pub missing: Vec<String>,
}

impl PluginRecord {
    /// Build a registered record from a manifest.
    pub fn new(manifest: Hash) -> Self {
        let missing = manifest_missing_fields(&manifest);
        Self {
            manifest: Some(manifest),
            package: None,
            known: true,
            missing,
        }
    }

    /// Render the record as the mapping used by the verbs.
    pub fn to_hash(&self) -> Hash {
        let mut hash = Hash::new();
        if let Some(manifest) = &self.manifest {
            hash.insert("manifest".to_string(), Value::Hash(manifest.clone()));
        }
        if let Some(package) = &self.package {
            hash.insert("package".to_string(), Value::Text(package.clone()));
        }
        hash.insert("known".to_string(), Value::Bool(self.known));
        hash.insert("missing".to_string(), Value::List(self.missing.clone()));
        hash
    }

    /// Read a record back from the mapping used by the verbs.
    pub fn from_hash(hash: &Hash) -> Self {
        let manifest = field_hash(hash, "manifest").cloned();
        let package = hash
            .get("package")
            .and_then(Value::as_text)
            .map(ToString::to_string);
        let known = field_bool(hash, "known");
        let missing = field_list(hash, "missing");
        Self {
            manifest,
            package,
            known,
            missing,
        }
    }
}

/// The operations the plugin verbs need from their environment.
pub trait PluginHost {
    /// Names of all registered plugins.
    fn plugin_names(&self) -> Vec<String>;

    /// The state mapping for one plugin.
    fn plugin_state(&self, name: &str) -> Hash;

    /// A short human-readable verdict for a state mapping.
    fn plugin_verdict(&self, state: &Hash) -> String;

    /// Read and parse a manifest file.
    fn read_manifest_file(&self, path: &str) -> Option<Hash>;

    /// Fields a manifest still needs before it can be registered.
    fn manifest_missing(&self, manifest: &Hash) -> Vec<String>;

    /// Persist a manifest and register it.
    fn write_manifest(&self, manifest: &Hash);

    /// Apply an installation spec.
    fn state_apply(&self, spec: &str, install: bool) -> Hash;

    /// Call one entry point of a plugin.
    fn call_plugin(&self, name: &str, call: &str, args: Hash) -> Hash;

    /// Write one line to the console.
    fn print_line(&self, line: &str);
}

/// A callable plugin entry point.
pub type PluginHandler = Arc<dyn Fn(Hash) -> Hash + Send + Sync>;

/// Fields every usable manifest must contain.
pub const MANIFEST_FIELDS: &[&str] = &["name", "spec"];

/// A thread-safe plugin host backed by the standard library.
///
/// The output sink and the registries are shared through mutexes, so the host
/// can be used through `&dyn PluginHost` and handlers can be registered or
/// replaced while the editor is running.
pub struct StdPluginHost<W: Write> {
    plugins: Arc<Mutex<HashMap<String, PluginRecord>>>,
    handlers: Arc<Mutex<HashMap<(String, String), PluginHandler>>>,
    output: Arc<Mutex<W>>,
    manifest_dir: PathBuf,
}

impl<W: Write> StdPluginHost<W> {
    /// Build a host that writes to `output` and stores manifests in `plugins/`.
    pub fn new(output: W) -> Self {
        Self::with_manifest_dir(output, PathBuf::from("plugins"))
    }

    /// Build a host with an explicit manifest directory.
    pub fn with_manifest_dir(output: W, manifest_dir: impl Into<PathBuf>) -> Self {
        Self {
            plugins: Arc::new(Mutex::new(HashMap::new())),
            handlers: Arc::new(Mutex::new(HashMap::new())),
            output: Arc::new(Mutex::new(output)),
            manifest_dir: manifest_dir.into(),
        }
    }

    /// Add or replace one plugin record.
    pub fn register_plugin(&self, name: impl Into<String>, record: PluginRecord) {
        let mut plugins = self.plugins.lock().expect("plugin registry poisoned");
        plugins.insert(name.into(), record);
    }

    /// Add or replace one callable entry point.
    pub fn register_handler<F>(&self, name: impl Into<String>, call: impl Into<String>, handler: F)
    where
        F: Fn(Hash) -> Hash + Send + Sync + 'static,
    {
        let mut handlers = self.handlers.lock().expect("plugin handlers poisoned");
        handlers.insert((name.into(), call.into()), Arc::new(handler));
    }

    /// The directory manifests are written to.
    pub fn manifest_dir(&self) -> &PathBuf {
        &self.manifest_dir
    }
}

impl StdPluginHost<io::Stdout> {
    /// A host that prints to standard output.
    pub fn stdout() -> Self {
        Self::new(io::stdout())
    }
}

impl<W: Write> PluginHost for StdPluginHost<W> {
    fn plugin_names(&self) -> Vec<String> {
        let plugins = self.plugins.lock().expect("plugin registry poisoned");
        let mut names: Vec<String> = plugins.keys().cloned().collect();
        names.sort();
        names
    }

    fn plugin_state(&self, name: &str) -> Hash {
        let plugins = self.plugins.lock().expect("plugin registry poisoned");
        plugins
            .get(name)
            .cloned()
            .unwrap_or_default()
            .to_hash()
    }

    fn plugin_verdict(&self, state: &Hash) -> String {
        verdict(state)
    }

    fn read_manifest_file(&self, path: &str) -> Option<Hash> {
        read_manifest(path)
    }

    fn manifest_missing(&self, manifest: &Hash) -> Vec<String> {
        manifest_missing_fields(manifest)
    }

    fn write_manifest(&self, manifest: &Hash) {
        let name = field_shown(manifest, "name", "unnamed");
        let file_name = sanitize_file_name(&name);
        let path = self.manifest_dir.join(format!("{file_name}.manifest"));

        if let Err(error) = fs::create_dir_all(&self.manifest_dir) {
            self.print_line(&format!(
                "the plugin was not registered: {} could not be created: {error}",
                self.manifest_dir.display()
            ));
            return;
        }

        let text = render_manifest(manifest);
        if let Err(error) = fs::write(&path, text) {
            self.print_line(&format!(
                "the plugin was not registered: {} could not be written: {error}",
                path.display()
            ));
            return;
        }

        let record = PluginRecord::new(manifest.clone());
        let mut plugins = self.plugins.lock().expect("plugin registry poisoned");
        plugins.insert(name, record);
    }

    fn state_apply(&self, spec: &str, install: bool) -> Hash {
        apply_spec(spec, install)
    }

    fn call_plugin(&self, name: &str, call: &str, args: Hash) -> Hash {
        let handler = {
            let handlers = self.handlers.lock().expect("plugin handlers poisoned");
            handlers
                .get(&(name.to_string(), call.to_string()))
                .cloned()
        };

        match handler {
            Some(handler) => handler(args),
            None => error_answer(&format!(
                "the plugin {name} has no handler for the call {call}"
            )),
        }
    }

    fn print_line(&self, line: &str) {
        if let Ok(mut output) = self.output.lock() {
            let _ = writeln!(output, "{line}");
        }
    }
}

/// List the registered plugins with their manifest details.
pub fn plugin_verb(host: &dyn PluginHost, _args: &[String]) {
    let names = host.plugin_names();
    if names.is_empty() {
        host.print_line("the editor knows no plugin: the runfile is not registered here yet");
        return;
    }

    for name in &names {
        let state = host.plugin_state(name);
        let manifest = field_hash(&state, "manifest");
        let version = manifest
            .map(|manifest| field_shown(manifest, "version", "?"))
            .unwrap_or_else(|| "?".to_string());
        let provides = manifest
            .map(|manifest| field_list(manifest, "provides").join(" "))
            .unwrap_or_else(|| "?".to_string());

        host.print_line(&format!(
            "{name}  version: {version}  package: {package}  provides: {provides}",
            package = field_shown(&state, "package", "?"),
        ));
        host.print_line(&format!("  state: {}", host.plugin_verdict(&state)));
    }
}

/// Read a manifest file and register it.
pub fn plugin_register_verb(host: &dyn PluginHost, args: &[String]) {
    let path = match args.first() {
        Some(path) => path,
        None => {
            host.print_line("the plugin was not registered: give the path of its manifest");
            return;
        }
    };

    let manifest = match host.read_manifest_file(path) {
        Some(manifest) => manifest,
        None => {
            host.print_line(&format!(
                "the plugin was not registered: {path} could not be read as a manifest"
            ));
            return;
        }
    };

    let missing = host.manifest_missing(&manifest);
    if missing.is_empty() {
        host.write_manifest(&manifest);
        host.print_line(&format!(
            "the plugin is registered: {}",
            field_shown(&manifest, "name", "unnamed")
        ));
    } else {
        host.print_line(&format!(
            "the plugin was not registered: the manifest misses {}",
            missing.join(", ")
        ));
    }
}

/// Install a registered plugin from its spec.
pub fn plugin_install_verb(host: &dyn PluginHost, args: &[String]) {
    let name = match args.first() {
        Some(name) => name,
        None => {
            host.print_line("the plugin was not installed: give its name");
            return;
        }
    };

    let state = host.plugin_state(name);
    if !field_bool(&state, "known") {
        host.print_line(&format!(
            "the plugin {name} is not registered here: {}",
            field_list(&state, "missing").join(", ")
        ));
        return;
    }

    let spec = field_hash(&state, "manifest")
        .map(|manifest| field_shown(manifest, "spec", ""))
        .unwrap_or_default();
    let answer = host.state_apply(&spec, true);

    if field_bool(&answer, "ok") {
        host.print_line(&format!(
            "state installed the plugin {name}: {}",
            field_shown(&answer, "out", "").trim()
        ));
    } else {
        host.print_line(&format!(
            "the plugin {name} was not installed: {}",
            field_shown(&answer, "err", "").trim()
        ));
    }
}

/// Call one plugin entry point with the remaining words.
pub fn plugin_call_verb(host: &dyn PluginHost, args: &[String]) {
    if args.len() < 2 {
        host.print_line("the plugin was not called: give its name and the call");
        return;
    }

    let name = &args[0];
    let call = &args[1];
    let rest = &args[2..];
    let answer = host.call_plugin(name, call, make_args(rest));

    if field_bool(&answer, "ok") {
        host.print_line(&format!("the plugin {name} answered the call {call}"));
        host.print_line(&describe_answer(field_hash(&answer, "answer")).join(" "));
    } else {
        host.print_line(&field_shown(&answer, "error", "the plugin did not answer"));
    }
}

/// Turn the trailing words into a mapping from each word to itself.
fn make_args(words: &[String]) -> Hash {
    words
        .iter()
        .map(|word| (word.clone(), Value::Text(word.clone())))
        .collect()
}

/// Render an answer mapping as sorted `key: value` lines.
fn describe_answer(answer: Option<&Hash>) -> Vec<String> {
    match answer {
        None => Vec::new(),
        Some(answer) => {
            let mut keys: Vec<&String> = answer.keys().collect();
            keys.sort();
            keys.into_iter()
                .map(|key| format!("{key}: {}", answer[key]))
                .collect()
        }
    }
}

/// A short verdict for a plugin state.
fn verdict(state: &Hash) -> String {
    let known = field_bool(state, "known");
    let missing = field_list(state, "missing");

    if !known {
        if missing.is_empty() {
            "not registered".to_string()
        } else {
            format!("not registered (missing {})", missing.join(", "))
        }
    } else if missing.is_empty() {
        match field_hash(state, "manifest") {
            Some(manifest) => format!("registered ({})", field_shown(manifest, "version", "?")),
            None => "registered".to_string(),
        }
    } else {
        format!("missing {}", missing.join(", "))
    }
}

/// Required manifest fields that are absent.
fn manifest_missing_fields(manifest: &Hash) -> Vec<String> {
    MANIFEST_FIELDS
        .iter()
        .filter(|field| !manifest.contains_key(**field))
        .map(|field| (*field).to_string())
        .collect()
}

/// Make a manifest name safe to use as a file name.
fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| {
            if character.is_alphanumeric() || matches!(character, '-' | '_' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect();

    if cleaned.is_empty() {
        "unnamed".to_string()
    } else {
        cleaned
    }
}

/// Read and parse one manifest file.
fn read_manifest(path: &str) -> Option<Hash> {
    let text = fs::read_to_string(path).ok()?;
    parse_manifest(&text)
}

/// Parse a manifest written either as an s-expression mapping or as simple
/// `key = value` lines.
fn parse_manifest(text: &str) -> Option<Hash> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed.starts_with('(') || trimmed.starts_with('[') || trimmed.starts_with("#hash") {
        let mut parser = SExprParser::new(text);
        if let Some(expression) = parser.parse_expr() {
            return sexp_to_manifest(&expression);
        }
    }

    parse_key_values(text)
}

/// Parse the line-oriented manifest form.
fn parse_key_values(text: &str) -> Option<Hash> {
    let mut hash = Hash::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }

        let (key, raw) = if let Some(pair) = line.split_once('=') {
            pair
        } else if let Some(pair) = line.split_once(':') {
            pair
        } else {
            let mut parts = line.splitn(2, char::is_whitespace);
            (parts.next()?, parts.next()?)
        };

        let key = unquote(key.trim());
        if key.is_empty() {
            continue;
        }
        hash.insert(key, parse_scalar(raw.trim()));
    }

    if hash.is_empty() {
        None
    } else {
        Some(hash)
    }
}

/// Parse one scalar from a line-oriented manifest.
fn parse_scalar(raw: &str) -> Value {
    let raw = raw.trim();

    if raw == "#t" || raw.eq_ignore_ascii_case("true") {
        Value::Bool(true)
    } else if raw == "#f" || raw.eq_ignore_ascii_case("false") {
        Value::Bool(false)
    } else if raw.starts_with('[') && raw.ends_with(']') {
        let inner = &raw[1..raw.len() - 1];
        Value::List(
            inner
                .split(',')
                .map(|item| unquote(item.trim()))
                .filter(|item| !item.is_empty())
                .collect(),
        )
    } else if raw.starts_with('(') && raw.ends_with(')') {
        let inner = &raw[1..raw.len() - 1];
        Value::List(inner.split_whitespace().map(unquote).collect())
    } else {
        Value::Text(unquote(raw))
    }
}

/// Remove one pair of matching quotes.
fn unquote(raw: &str) -> String {
    let raw = raw.trim();
    if raw.len() >= 2 {
        let first = raw.chars().next();
        let last = raw.chars().last();
        if matches!((first, last), (Some('"'), Some('"')) | (Some('\''), Some('\''))) {
            return raw[1..raw.len() - 1].to_string();
        }
    }
    raw.to_string()
}

/// Render a manifest as a canonical s-expression mapping.
fn render_manifest(hash: &Hash) -> String {
    let mut entries: Vec<(&String, &Value)> = hash.iter().collect();
    entries.sort_by(|left, right| left.0.cmp(right.0));

    let entries: Vec<String> = entries
        .into_iter()
        .map(|(key, value)| format!("({} . {})", render_key(key), render_value(value)))
        .collect();

    format!("#hash({})\n", entries.join(" "))
}

/// Render a mapping key.
fn render_key(key: &str) -> String {
    if key
        .chars()
        .all(|character| character.is_alphanumeric() || "_-?!+*/.<>=:".contains(character))
    {
        key.to_string()
    } else {
        render_text(key)
    }
}

/// Render a value in the s-expression manifest form.
fn render_value(value: &Value) -> String {
    match value {
        Value::Bool(true) => "#t".to_string(),
        Value::Bool(false) => "#f".to_string(),
        Value::Text(text) => render_text(text),
        Value::Symbol(symbol) => symbol.clone(),
        Value::List(items) => format!(
            "({})",
            items
                .iter()
                .map(|item| render_text(item))
                .collect::<Vec<String>>()
                .join(" ")
        ),
        Value::Hash(hash) => render_manifest(hash).trim_end().to_string(),
    }
}

/// Render text with quoting and escapes.
fn render_text(text: &str) -> String {
    let mut rendered = String::with_capacity(text.len() + 2);
    rendered.push('"');
    for character in text.chars() {
        match character {
            '"' => rendered.push_str("\\\""),
            '\\' => rendered.push_str("\\\\"),
            '\n' => rendered.push_str("\\n"),
            '\r' => rendered.push_str("\\r"),
            '\t' => rendered.push_str("\\t"),
            other => rendered.push(other),
        }
    }
    rendered.push('"');
    rendered
}

/// Run an installation spec and collect its result.
fn apply_spec(spec: &str, install: bool) -> Hash {
    if !install {
        return error_answer("the plugin is already installed");
    }

    if spec.trim().is_empty() {
        return error_answer("the manifest has no spec to install");
    }

    match Command::new("sh").arg("-c").arg(spec).output() {
        Ok(output) => {
            let mut answer = Hash::new();
            answer.insert("ok".to_string(), Value::Bool(output.status.success()));
            answer.insert(
                "out".to_string(),
                Value::Text(String::from_utf8_lossy(&output.stdout).into_owned()),
            );
            answer.insert(
                "err".to_string(),
                Value::Text(String::from_utf8_lossy(&output.stderr).into_owned()),
            );
            answer
        }
        Err(error) => error_answer(&error.to_string()),
    }
}

/// A failed answer mapping.
fn error_answer(message: &str) -> Hash {
    let mut answer = Hash::new();
    answer.insert("ok".to_string(), Value::Bool(false));
    answer.insert("error".to_string(), Value::Text(message.to_string()));
    answer.insert("err".to_string(), Value::Text(message.to_string()));
    answer
}

/// The s-expression subset used by manifest files.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SExpr {
    Atom(String),
    Text(String),
    Bool(bool),
    List(Vec<SExpr>),
    Hash(Vec<(SExpr, SExpr)>),
}

/// A small reader for manifest s-expressions.
struct SExprParser {
    chars: Vec<char>,
    pos: usize,
}

impl SExprParser {
    fn new(input: &str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn starts_with(&self, needle: &str) -> bool {
        let mut index = self.pos;
        for character in needle.chars() {
            if self.chars.get(index) != Some(&character) {
                return false;
            }
            index += 1;
        }
        true
    }

    fn bump(&mut self) -> Option<char> {
        let character = self.peek();
        if character.is_some() {
            self.pos += 1;
        }
        character
    }

    fn skip_space(&mut self) {
        loop {
            match self.peek() {
                Some(character) if character.is_whitespace() => {
                    self.bump();
                }
                Some(';') => {
                    while let Some(character) = self.bump() {
                        if character == '\n' {
                            break;
                        }
                    }
                }
                _ => break,
            }
        }
    }

    fn parse_expr(&mut self) -> Option<SExpr> {
        self.skip_space();
        match self.peek()? {
            '"' => self.parse_text(),
            '(' => {
                self.bump();
                self.parse_list_body(')')
            }
            '[' => {
                self.bump();
                self.parse_list_body(']')
            }
            '\'' => {
                self.bump();
                self.parse_expr()
            }
            '#' => self.parse_hash_or_bool(),
            ')' | ']' => None,
            _ => Some(SExpr::Atom(self.parse_atom())),
        }
    }

    fn parse_hash_or_bool(&mut self) -> Option<SExpr> {
        if self.starts_with("#hash") {
            self.pos += "#hash".chars().count();
            self.skip_space();
            if self.peek()? != '(' {
                return None;
            }
            self.bump();
            let list = self.parse_list_body(')')?;
            match list {
                SExpr::List(items) => {
                    let mut pairs = Vec::new();
                    for item in items {
                        match item {
                            SExpr::List(mut pair) if pair.len() == 2 => {
                                let value = pair.pop()?;
                                let key = pair.pop()?;
                                pairs.push((key, value));
                            }
                            _ => return None,
                        }
                    }
                    Some(SExpr::Hash(pairs))
                }
                _ => None,
            }
        } else if self.starts_with("#t") {
            self.pos += 2;
            Some(SExpr::Bool(true))
        } else if self.starts_with("#f") {
            self.pos += 2;
            Some(SExpr::Bool(false))
        } else {
            Some(SExpr::Atom(self.parse_atom()))
        }
    }

    fn parse_list_body(&mut self, closing: char) -> Option<SExpr> {
        let mut items = Vec::new();

        loop {
            self.skip_space();
            match self.peek()? {
                character if character == closing => {
                    self.bump();
                    return Some(SExpr::List(items));
                }
                '.' => {
                    let next = self.chars.get(self.pos + 1).copied();
                    let standalone = next
                        .map(|character| character.is_whitespace() || character == closing)
                        .unwrap_or(true);
                    if standalone {
                        self.bump();
                        self.skip_space();
                        items.push(self.parse_expr()?);
                        self.skip_space();
                        if self.peek() == Some(closing) {
                            self.bump();
                            return Some(SExpr::List(items));
                        }
                        return None;
                    }
                    items.push(self.parse_expr()?);
                }
                _ => items.push(self.parse_expr()?),
            }
        }
    }

    fn parse_atom(&mut self) -> String {
        let mut atom = String::new();
        while let Some(character) = self.peek() {
            if character.is_whitespace() || "()[]\";".contains(character) {
                break;
            }
            atom.push(character);
            self.bump();
        }
        atom
    }

    fn parse_text(&mut self) -> Option<SExpr> {
        self.bump();
        let mut text = String::new();

        while let Some(character) = self.bump() {
            match character {
                '"' => return Some(SExpr::Text(text)),
                '\\' => {
                    let escaped = self.bump()?;
                    match escaped {
                        'n' => text.push('\n'),
                        'r' => text.push('\r'),
                        't' => text.push('\t'),
                        '"' => text.push('"'),
                        '\\' => text.push('\\'),
                        other => text.push(other),
                    }
                }
                other => text.push(other),
            }
        }

        None
    }
}

/// Convert one s-expression to a dynamic value.
fn sexp_to_value(expression: &SExpr) -> Value {
    match expression {
        SExpr::Atom(atom) => Value::Symbol(atom.clone()),
        SExpr::Text(text) => Value::Text(text.clone()),
        SExpr::Bool(value) => Value::Bool(*value),
        SExpr::List(items) => Value::List(items.iter().filter_map(sexp_to_text).collect()),
        SExpr::Hash(entries) => Value::Hash(sexp_to_hash(entries)),
    }
}

/// Read an s-expression as text.
fn sexp_to_text(expression: &SExpr) -> Option<String> {
    match expression {
        SExpr::Atom(text) | SExpr::Text(text) => Some(text.clone()),
        SExpr::Bool(value) => Some(if *value { "#t" } else { "#f" }.to_string()),
        _ => None,
    }
}

/// Convert hash entries to a mapping.
fn sexp_to_hash(entries: &[(SExpr, SExpr)]) -> Hash {
    entries
        .iter()
        .filter_map(|(key, value)| {
            sexp_to_text(key).map(|key| (key, sexp_to_value(value)))
        })
        .collect()
}

/// Convert a top-level s-expression to a manifest mapping.
fn sexp_to_manifest(expression: &SExpr) -> Option<Hash> {
    match expression {
        SExpr::Hash(entries) => Some(sexp_to_hash(entries)),
        SExpr::List(items) => {
            let all_pairs = !items.is_empty()
                && items
                    .iter()
                    .all(|item| matches!(item, SExpr::List(pair) if pair.len() == 2));

            if all_pairs {
                let mut hash = Hash::new();
                for item in items {
                    if let SExpr::List(pair) = item {
                        if let Some(key) = sexp_to_text(&pair[0]) {
                            hash.insert(key, sexp_to_value(&pair[1]));
                        }
                    }
                }
                Some(hash)
            } else if items.len() % 2 == 0 {
                let mut hash = Hash::new();
                let mut index = 0;
                while index < items.len() {
                    let key = sexp_to_text(&items[index])?;
                    hash.insert(key, sexp_to_value(&items[index + 1]));
                    index += 2;
                }
                Some(hash)
            } else {
                None
            }
        }
        _ => None,
    }
}
