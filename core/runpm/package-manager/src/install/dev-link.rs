//! dev-link.rs -- dev checkouts: link, build against, install from, status
//!
//! (docs/DEV-MODE.org, E-19). A dev package installs from a live checkout
//! instead of a vault pin: the link record lives in the state dir
//! (dev-links.rktd: name, checkout path, branch policy), builds run
//! unmodified with srcdir=checkout, and install forms place symlinks into
//! the checkout instead of copying. The current link points at the prefix as
//! usual, so activation and rollback treat dev and normal packages
//! identically. Fingerprints, branch policy enforcement, strict modes and
//! update flows are later items; the policy string is stored opaque here.
//! No vault writes, no network.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::symlink;

/// Name of the links file inside the state directory.
const DEV_LINKS_FILE: &str = "dev-links.rktd";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// The kind of a state error. Only `config` is used here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Config => "config",
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A user-facing state error: kind, the operation that raised it, a message,
/// named fields and an optional hint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: ErrorKind,
    pub function: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
}

impl StateError {
    pub fn new(kind: ErrorKind, function: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            function,
            message: message.into(),
            fields: Vec::new(),
            hint: None,
        }
    }

    pub fn field(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((key.into(), value.into()));
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} error in {}: {}",
            self.kind.as_str(),
            self.function,
            self.message
        )?;
        if !self.fields.is_empty() {
            let fields: Vec<String> = self
                .fields
                .iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect();
            write!(f, " ({})", fields.join(", "))?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " -- hint: {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Either a state error or an I/O failure from the filesystem.
#[derive(Debug)]
pub enum DevError {
    State(StateError),
    Io(io::Error),
}

impl From<StateError> for DevError {
    fn from(error: StateError) -> Self {
        DevError::State(error)
    }
}

impl From<io::Error> for DevError {
    fn from(error: io::Error) -> Self {
        DevError::Io(error)
    }
}

impl fmt::Display for DevError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DevError::State(error) => error.fmt(f),
            DevError::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for DevError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            DevError::State(error) => Some(error),
            DevError::Io(error) => Some(error),
        }
    }
}

// ---------------------------------------------------------------------------
// S-expression data
// ---------------------------------------------------------------------------

/// A datum as read from `dev-links.rktd` or passed in an install form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Datum {
    Symbol(String),
    Str(String),
    List(Vec<Datum>),
}

impl Datum {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Datum::Str(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_symbol(&self) -> Option<&str> {
        match self {
            Datum::Symbol(value) => Some(value),
            _ => None,
        }
    }
}

/// Render a datum the way Racket's `~s` / `write` does.
pub fn format_datum(datum: &Datum) -> String {
    match datum {
        Datum::Symbol(value) => value.clone(),
        Datum::Str(value) => quote_string(value),
        Datum::List(items) => {
            let parts: Vec<String> = items.iter().map(format_datum).collect();
            format!("({})", parts.join(" "))
        }
    }
}

/// Quote a string for the Racket datum reader.
fn quote_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            ch if (ch as u32) < 0x20 || ch as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04X}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// A minimal reader for the Racket datum syntax this file stores.
struct DatumReader<'a> {
    source: &'a [u8],
    position: usize,
}

impl<'a> DatumReader<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source: source.as_bytes(),
            position: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.position).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.position += 1;
        Some(byte)
    }

    fn skip_atmosphere(&mut self) {
        loop {
            match self.peek() {
                Some(byte) if byte.is_ascii_whitespace() => self.position += 1,
                Some(b';') => {
                    while let Some(byte) = self.bump() {
                        if byte == b'\n' {
                            break;
                        }
                    }
                }
                _ => break,
            }
        }
    }

    fn read(&mut self) -> Result<Datum, String> {
        self.skip_atmosphere();
        match self.bump() {
            None => Err("unexpected end of input".to_string()),
            Some(b'(') => self.read_list(b')'),
            Some(b'[') => self.read_list(b']'),
            Some(b'{') => self.read_list(b'}'),
            Some(b')') | Some(b']') | Some(b'}') => {
                Err("unexpected closing delimiter".to_string())
            }
            Some(b'"') => self.read_string(),
            Some(b'\'') => {
                let datum = self.read()?;
                Ok(Datum::List(vec![
                    Datum::Symbol("quote".to_string()),
                    datum,
                ]))
            }
            Some(b'`') => {
                let datum = self.read()?;
                Ok(Datum::List(vec![
                    Datum::Symbol("quasiquote".to_string()),
                    datum,
                ]))
            }
            Some(b',') => {
                let head = if self.peek() == Some(b'@') {
                    self.position += 1;
                    "unquote-splicing"
                } else {
                    "unquote"
                };
                let datum = self.read()?;
                Ok(Datum::List(vec![Datum::Symbol(head.to_string()), datum]))
            }
            Some(byte) => self.read_symbol(byte),
        }
    }

    fn read_list(&mut self, close: u8) -> Result<Datum, String> {
        let mut items = Vec::new();
        loop {
            self.skip_atmosphere();
            match self.peek() {
                None => return Err("unterminated list".to_string()),
                Some(byte) if byte == close => {
                    self.position += 1;
                    return Ok(Datum::List(items));
                }
                Some(b')') | Some(b']') | Some(b'}') => {
                    return Err("mismatched closing delimiter".to_string())
                }
                Some(_) => items.push(self.read()?),
            }
        }
    }

    fn read_string(&mut self) -> Result<Datum, String> {
        let mut out = Vec::new();
        loop {
            match self.bump() {
                None => return Err("unterminated string".to_string()),
                Some(b'"') => {
                    let value = String::from_utf8(out)
                        .map_err(|_| "invalid utf-8 in string".to_string())?;
                    return Ok(Datum::Str(value));
                }
                Some(b'\\') => self.read_escape(&mut out)?,
                Some(byte) => out.push(byte),
            }
        }
    }

    fn read_escape(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        match self.bump() {
            None => Err("unterminated string escape".to_string()),
            Some(b'a') => {
                out.push(0x07);
                Ok(())
            }
            Some(b'b') => {
                out.push(0x08);
                Ok(())
            }
            Some(b't') => {
                out.push(b'\t');
                Ok(())
            }
            Some(b'n') => {
                out.push(b'\n');
                Ok(())
            }
            Some(b'v') => {
                out.push(0x0b);
                Ok(())
            }
            Some(b'f') => {
                out.push(0x0c);
                Ok(())
            }
            Some(b'r') => {
                out.push(b'\r');
                Ok(())
            }
            Some(b'e') => {
                out.push(0x1b);
                Ok(())
            }
            Some(b'"') => {
                out.push(b'"');
                Ok(())
            }
            Some(b'\'') => {
                out.push(b'\'');
                Ok(())
            }
            Some(b'\\') => {
                out.push(b'\\');
                Ok(())
            }
            Some(first @ b'0'..=b'7') => {
                let mut value = u32::from(first - b'0');
                for _ in 0..2 {
                    match self.peek() {
                        Some(digit @ b'0'..=b'7') => {
                            self.position += 1;
                            value = value * 8 + u32::from(digit - b'0');
                        }
                        _ => break,
                    }
                }
                push_char(out, value)
            }
            Some(b'x') => {
                let mut value = 0u32;
                let mut digits = 0usize;
                while let Some(byte) = self.peek() {
                    match (byte as char).to_digit(16) {
                        Some(digit) => {
                            self.position += 1;
                            value = value.saturating_mul(16).saturating_add(digit);
                            digits += 1;
                        }
                        None => break,
                    }
                }
                if digits == 0 {
                    return Err("empty hex escape".to_string());
                }
                if self.peek() == Some(b';') {
                    self.position += 1;
                }
                push_char(out, value)
            }
            Some(b'u') => {
                let value = self.read_hex(4)?;
                push_char(out, value)
            }
            Some(b'U') => {
                let value = self.read_hex(8)?;
                push_char(out, value)
            }
            Some(byte) => Err(format!("unknown string escape \\{}", byte as char)),
        }
    }

    fn read_hex(&mut self, digits: usize) -> Result<u32, String> {
        let mut value = 0u32;
        for _ in 0..digits {
            let byte = self
                .bump()
                .ok_or_else(|| "truncated hex escape".to_string())?;
            let digit = (byte as char)
                .to_digit(16)
                .ok_or_else(|| "invalid hex escape".to_string())?;
            value = value * 16 + digit;
        }
        Ok(value)
    }

    fn read_symbol(&mut self, first: u8) -> Result<Datum, String> {
        let mut bytes = vec![first];
        while let Some(byte) = self.peek() {
            if is_delimiter(byte) {
                break;
            }
            bytes.push(byte);
            self.position += 1;
        }
        let value =
            String::from_utf8(bytes).map_err(|_| "invalid utf-8 in symbol".to_string())?;
        Ok(Datum::Symbol(value))
    }
}

fn is_delimiter(byte: u8) -> bool {
    byte.is_ascii_whitespace()
        || matches!(
            byte,
            b'(' | b')'
                | b'['
                | b']'
                | b'{'
                | b'}'
                | b'"'
                | b'\''
                | b'`'
                | b','
                | b';'
        )
}

fn push_char(out: &mut Vec<u8>, value: u32) -> Result<(), String> {
    let ch = char::from_u32(value).ok_or_else(|| "invalid character escape".to_string())?;
    let mut buffer = [0u8; 4];
    out.extend_from_slice(ch.encode_utf8(&mut buffer).as_bytes());
    Ok(())
}

// ---------------------------------------------------------------------------
// Link records
// ---------------------------------------------------------------------------

/// One `(name checkout policy)` record of the links file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevLink {
    pub name: String,
    pub checkout: String,
    pub policy: String,
}

impl DevLink {
    fn from_datum(datum: &Datum) -> Option<Self> {
        match datum {
            Datum::List(items) => match items.as_slice() {
                [Datum::Str(name), Datum::Str(checkout), Datum::Str(policy)] => Some(Self {
                    name: name.clone(),
                    checkout: checkout.clone(),
                    policy: policy.clone(),
                }),
                _ => None,
            },
            _ => None,
        }
    }
}

/// The flag of a dev status: presence in the links file is the flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevFlag {
    Dev,
}

impl DevFlag {
    pub fn as_str(self) -> &'static str {
        match self {
            DevFlag::Dev => "dev",
        }
    }
}

impl fmt::Display for DevFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A status datum flagging a package as dev-linked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevStatus {
    pub name: String,
    pub checkout: String,
    pub flag: DevFlag,
}

// ---------------------------------------------------------------------------
// The links file
// ---------------------------------------------------------------------------

/// Validate a package name: real D-8 package names only.
///
/// D-8 names are non-empty, start with an ASCII alphanumeric character and
/// continue with alphanumerics or `-`, `_`, `+` or `.`.
fn check_dev_name(name: &str) -> Result<(), StateError> {
    if !package_name(name) {
        return Err(
            StateError::new(ErrorKind::Config, "dev-link!", "bad package name")
                .field("name", quote_string(name)),
        );
    }
    Ok(())
}

fn package_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(ch) if ch.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '+' | '.'))
}

/// The links file; an absent file reads as nothing linked.
fn dev_links_file(state: &Path) -> PathBuf {
    state.join(DEV_LINKS_FILE)
}

/// Validated link records, or a `config` error.
pub fn dev_links(state: &Path) -> Result<Vec<DevLink>, DevError> {
    let file = dev_links_file(state);
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let datum = read_dev_links_file(&file)?;
    match &datum {
        Datum::List(items) if items.iter().all(dev_record) => {
            Ok(items.iter().filter_map(DevLink::from_datum).collect())
        }
        _ => Err(raise_dev_bad(&file).into()),
    }
}

/// Read one datum from the links file; failures become a `config` error.
fn read_dev_links_file(file: &Path) -> Result<Datum, StateError> {
    let text = fs::read_to_string(file).map_err(|_| raise_dev_bad(file))?;
    let mut reader = DatumReader::new(&text);
    reader.read().map_err(|_| raise_dev_bad(file))
}

/// Whether a datum is one `(name checkout policy)` record of strings.
fn dev_record(datum: &Datum) -> bool {
    match datum {
        Datum::List(items) => matches!(
            items.as_slice(),
            [Datum::Str(_), Datum::Str(_), Datum::Str(_)]
        ),
        _ => false,
    }
}

/// A `config` error naming the offending links file.
fn raise_dev_bad(file: &Path) -> StateError {
    StateError::new(ErrorKind::Config, "dev-links", "bad dev-links file")
        .field("file", file.to_string_lossy())
}

fn write_dev_links(state: &Path, links: &[DevLink]) -> Result<(), DevError> {
    fs::create_dir_all(state)?;
    let datum = Datum::List(
        links
            .iter()
            .map(|link| {
                Datum::List(vec![
                    Datum::Str(link.name.clone()),
                    Datum::Str(link.checkout.clone()),
                    Datum::Str(link.policy.clone()),
                ])
            })
            .collect(),
    );
    fs::write(dev_links_file(state), format_datum(&datum))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Link, unlink, status
// ---------------------------------------------------------------------------

/// Register a checkout. Refuses twice-linking, bad names and missing
/// checkouts loudly.
pub fn dev_link(
    name: &str,
    checkout: &Path,
    policy: &str,
    state: &Path,
) -> Result<(), DevError> {
    check_dev_name(name)?;
    if !checkout.is_dir() {
        return Err(StateError::new(ErrorKind::Config, "dev-link!", "checkout missing")
            .field("package", name)
            .field("checkout", checkout.to_string_lossy())
            .into());
    }
    let mut links = dev_links(state)?;
    if links.iter().any(|link| link.name == name) {
        return Err(StateError::new(ErrorKind::Config, "dev-link!", "already linked")
            .field("package", name)
            .hint("undev first to change it")
            .into());
    }
    links.push(DevLink {
        name: name.to_string(),
        checkout: checkout.to_string_lossy().into_owned(),
        policy: policy.to_string(),
    });
    write_dev_links(state, &links)
}

/// Release a checkout. Idempotent: an unlinked name is already unlinked,
/// never an error.
pub fn dev_unlink(name: &str, state: &Path) -> Result<(), DevError> {
    let links = dev_links(state)?;
    let kept: Vec<DevLink> = links
        .iter()
        .filter(|record| record.name != name)
        .cloned()
        .collect();
    if kept.len() != links.len() {
        write_dev_links(state, &kept)?;
    }
    Ok(())
}

/// Whether the package is dev-linked.
pub fn dev_linked(name: &str, state: &Path) -> Result<bool, DevError> {
    Ok(dev_links(state)?.iter().any(|link| link.name == name))
}

/// Status datum flagging dev. The third field is always `dev`: presence in
/// the links file is the flag.
pub fn dev_status(name: &str, state: &Path) -> Result<DevStatus, DevError> {
    let links = dev_links(state)?;
    let hit = links
        .iter()
        .find(|link| link.name == name)
        .ok_or_else(|| {
            StateError::new(
                ErrorKind::Config,
                "dev-status",
                "package not dev-linked",
            )
            .field("package", name)
        })?;
    Ok(DevStatus {
        name: hit.name.clone(),
        checkout: hit.checkout.clone(),
        flag: DevFlag::Dev,
    })
}

// ---------------------------------------------------------------------------
// Install forms
// ---------------------------------------------------------------------------

/// A path inside `base`, or a `config` error.
///
/// Mirrors `local.rkt`'s confine: dev symlinks must not escape either end.
fn dev_confine(
    base: &Path,
    what: &str,
    rel: &str,
    name: &str,
) -> Result<PathBuf, StateError> {
    let path = Path::new(rel);
    if path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(
            StateError::new(ErrorKind::Config, "dev-install!", "install path escapes")
                .field("package", name)
                .field("field", what)
                .field("path", rel),
        );
    }
    Ok(base.join(rel))
}

/// The parent directory of `path`, falling back to `fallback` when there is
/// none (a bare relative file name).
fn parent_or<'a>(path: &'a Path, fallback: &'a Path) -> &'a Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => fallback,
    }
}

fn link_exists(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
}

#[cfg(unix)]
fn make_file_or_directory_link(source: &Path, destination: &Path) -> io::Result<()> {
    symlink(source, destination)
}

#[cfg(windows)]
fn make_file_or_directory_link(source: &Path, destination: &Path) -> io::Result<()> {
    if source.is_dir() {
        std::os::windows::fs::symlink_dir(source, destination)
    } else {
        std::os::windows::fs::symlink_file(source, destination)
    }
}

fn bad_install_form(form: &Datum) -> StateError {
    StateError::new(ErrorKind::Config, "dev-install!", "bad install form")
        .field("form", format_datum(form))
}

fn form_needs_path(form: &Datum) -> StateError {
    StateError::new(ErrorKind::Config, "dev-install!", "form needs a path")
        .field("form", format_datum(form))
}

fn form_needs_built_tree(form: &Datum) -> StateError {
    StateError::new(
        ErrorKind::Config,
        "dev-install!",
        "form needs a built tree",
    )
    .field("form", format_datum(form))
}

/// Symlink placement for dev.
///
/// Two-arg kind forms link `prefix/DST` at `checkout/SRC`; symlink forms link
/// inside the prefix like normal; mode forms apply to nothing (targets keep
/// checkout modes) so they pass silently by design; one-arg owning forms and
/// unknown heads refuse (untested combos).
pub fn dev_install(
    forms: &[Datum],
    checkout: &Path,
    prefix: &Path,
) -> Result<(), DevError> {
    const NAME: &str = "dev";

    for form in forms {
        let items = match form {
            Datum::List(items) if !items.is_empty() => items,
            _ => return Err(bad_install_form(form).into()),
        };
        let head = match items[0].as_symbol() {
            Some(head) => head,
            None => return Err(bad_install_form(form).into()),
        };
        let strings: Vec<&str> = items[1..].iter().filter_map(Datum::as_str).collect();

        match head {
            "bin" | "lib" | "include" | "share" | "man" | "libexec" => {
                if strings.is_empty() {
                    return Err(form_needs_path(form).into());
                }
                let dst = if strings.len() >= 2 {
                    strings[1]
                } else {
                    strings[0]
                };
                let src = dev_confine(checkout, "src", strings[0], NAME)?;
                let dst_path = dev_confine(prefix, "dst", dst, NAME)?;
                if !(src.is_file() || src.is_dir()) {
                    return Err(StateError::new(
                        ErrorKind::Config,
                        "dev-install!",
                        "checkout source missing",
                    )
                    .field("src", src.to_string_lossy())
                    .into());
                }
                fs::create_dir_all(parent_or(&dst_path, prefix))?;
                if link_exists(&dst_path) || dst_path.is_file() {
                    fs::remove_file(&dst_path)?;
                }
                if dst_path.is_dir() {
                    return Err(StateError::new(
                        ErrorKind::Config,
                        "dev-install!",
                        "link path occupied",
                    )
                    .field("dst", dst_path.to_string_lossy())
                    .into());
                }
                make_file_or_directory_link(&src, &dst_path)?;
            }
            "symlink" => {
                if strings.len() != 2 {
                    return Err(StateError::new(
                        ErrorKind::Config,
                        "dev-install!",
                        "symlink needs LINK TARGET",
                    )
                    .field("form", format_datum(form))
                    .into());
                }
                let link_path = dev_confine(prefix, "link", strings[0], NAME)?;
                fs::create_dir_all(parent_or(&link_path, prefix))?;
                if link_exists(&link_path) || link_path.is_file() {
                    fs::remove_file(&link_path)?;
                }
                make_file_or_directory_link(Path::new(strings[1]), &link_path)?;
            }
            "mode" | "check" => {}
            _ => return Err(form_needs_built_tree(form).into()),
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
