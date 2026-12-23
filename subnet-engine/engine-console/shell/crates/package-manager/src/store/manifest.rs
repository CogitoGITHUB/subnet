//! manifest.rs -- the vault inventory (docs/VAULT-SPEC.org).
//!
//! `manifest.rktd` holds ONE entry per package: name, source url,
//! namespace, added and last-fetched times, fsck-allow ids. NO pin:
//! the spec declares the source url, the lockfile holds resolved pins,
//! the manifest holds the inventory (single owner per datum).
//! Times are exact-integer seconds, data only, never decisions (D-015).
//! All writes are atomic staging+rename appends. Readers re-validate every
//! field (name regex, git-url); a corrupt manifest is kind `config`.

use std::fmt::{self, Write as FmtWrite};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// errors

/// A structured error, the nearest Rust equivalent of Racket's `exn:fail:state`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: String,
    pub context: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub cause: Option<Box<StateError>>,
}

impl StateError {
    pub fn with_cause(mut self, cause: StateError) -> Self {
        self.cause = Some(Box::new(cause));
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}: {}", self.kind, self.context, self.message)?;
        for (name, value) in &self.fields {
            write!(f, " {}={}", name, value)?;
        }
        if let Some(cause) = &self.cause {
            write!(f, " (cause: {})", cause)?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

pub fn raise_state_error(
    kind: &str,
    context: &str,
    message: impl Into<String>,
    fields: Vec<(String, String)>,
) -> StateError {
    StateError {
        kind: kind.to_string(),
        context: context.to_string(),
        message: message.into(),
        fields,
        cause: None,
    }
}

fn field(name: &str, value: &Datum) -> (String, String) {
    (name.to_string(), value.to_string())
}

fn string_field(name: &str, value: &str) -> (String, String) {
    (name.to_string(), Datum::Str(value.to_string()).to_string())
}

fn io_state_error(context: &str, message: &str, path: &Path, err: io::Error) -> StateError {
    raise_state_error(
        "filesystem",
        context,
        message,
        vec![("file".to_string(), path.to_string_lossy().into_owned())],
    )
    .with_cause(raise_state_error("io", context, err.to_string(), Vec::new()))
}

// ---------------------------------------------------------------------------
// datums: the S-expression data written to and read from a manifest

/// One Racket datum as it appears in a manifest file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Datum {
    Bool(bool),
    Int(i64),
    Str(String),
    Symbol(String),
    List(Vec<Datum>),
}

impl Datum {
    pub fn write(&self, out: &mut dyn fmt::Write) -> fmt::Result {
        match self {
            Datum::Bool(true) => out.write_str("#t"),
            Datum::Bool(false) => out.write_str("#f"),
            Datum::Int(n) => write!(out, "{}", n),
            Datum::Str(s) => write_string(s, out),
            Datum::Symbol(s) => out.write_str(s),
            Datum::List(items) => {
                out.write_str("(")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.write_str(" ")?;
                    }
                    item.write(out)?;
                }
                out.write_str(")")
            }
        }
    }
}

impl fmt::Display for Datum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write(f)
    }
}

fn write_string(s: &str, out: &mut dyn fmt::Write) -> fmt::Result {
    out.write_str("\"")?;
    for c in s.chars() {
        match c {
            '"' => out.write_str("\\\"")?,
            '\\' => out.write_str("\\\\")?,
            '\n' => out.write_str("\\n")?,
            '\t' => out.write_str("\\t")?,
            '\r' => out.write_str("\\r")?,
            '\0' => out.write_str("\\0")?,
            c if (c as u32) < 0x20 || (c as u32) == 0x7f => {
                write!(out, "\\u{:04x}", c as u32)?;
            }
            c => out.write_char(c)?,
        }
    }
    out.write_str("\"")
}

/// A syntax error while reading a datum stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatumError {
    pub message: String,
    pub position: usize,
}

impl fmt::Display for DatumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at character {}", self.message, self.position)
    }
}

impl std::error::Error for DatumError {}

impl From<DatumError> for StateError {
    fn from(e: DatumError) -> Self {
        raise_state_error("read", "manifest-read", e.to_string(), Vec::new())
    }
}

struct DatumReader<'a> {
    chars: &'a [char],
    pos: usize,
}

fn is_delimiter(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | '"' | ';' | '\'' | '`' | ','
        )
}

impl<'a> DatumReader<'a> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.chars.get(self.pos + n).copied()
    }

    fn next_char(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn error(&self, message: impl Into<String>) -> DatumError {
        DatumError {
            message: message.into(),
            position: self.pos,
        }
    }

    fn skip_space(&mut self) -> Result<(), DatumError> {
        loop {
            while matches!(self.peek(), Some(c) if c.is_whitespace()) {
                self.pos += 1;
            }
            match self.peek() {
                Some(';') => {
                    while let Some(c) = self.next_char() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                Some('#') if self.peek_at(1) == Some('|') => {
                    self.pos += 2;
                    self.skip_block_comment()?;
                }
                Some('#') if self.peek_at(1) == Some(';') => {
                    self.pos += 2;
                    if self.read_datum()?.is_none() {
                        return Err(self.error("datum comment at end of input"));
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn skip_block_comment(&mut self) -> Result<(), DatumError> {
        let mut depth = 1usize;
        while depth > 0 {
            match (self.peek(), self.peek_at(1)) {
                (None, _) => return Err(self.error("unterminated block comment")),
                (Some('#'), Some('|')) => {
                    depth += 1;
                    self.pos += 2;
                }
                (Some('|'), Some('#')) => {
                    depth -= 1;
                    self.pos += 2;
                }
                _ => self.pos += 1,
            }
        }
        Ok(())
    }

    fn read_datum(&mut self) -> Result<Option<Datum>, DatumError> {
        self.skip_space()?;
        let c = match self.peek() {
            Some(c) => c,
            None => return Ok(None),
        };
        match c {
            '(' | '[' | '{' => {
                let close = match c {
                    '(' => ')',
                    '[' => ']',
                    _ => '}',
                };
                self.pos += 1;
                self.read_list(close).map(Some)
            }
            ')' | ']' | '}' => Err(self.error("unexpected closing delimiter")),
            '"' => {
                self.pos += 1;
                self.read_string().map(|s| Some(Datum::Str(s)))
            }
            '\'' => {
                self.pos += 1;
                let quoted = self
                    .read_datum()?
                    .ok_or_else(|| self.error("quote at end of input"))?;
                Ok(Some(Datum::List(vec![
                    Datum::Symbol("quote".to_string()),
                    quoted,
                ])))
            }
            '#' => self.read_hash().map(Some),
            _ => self.read_atom().map(Some),
        }
    }

    fn read_list(&mut self, close: char) -> Result<Datum, DatumError> {
        let mut items = Vec::new();
        loop {
            self.skip_space()?;
            match self.peek() {
                None => return Err(self.error("unterminated list")),
                Some(c) if c == close => {
                    self.pos += 1;
                    return Ok(Datum::List(items));
                }
                Some(')') | Some(']') | Some('}') => {
                    return Err(self.error("mismatched closing delimiter"))
                }
                Some('.') if self.dot_is_dotted_pair(close) => {
                    return Err(self.error("dotted pairs are not supported in a manifest"));
                }
                _ => {
                    let datum = self
                        .read_datum()?
                        .ok_or_else(|| self.error("unterminated list"))?;
                    items.push(datum);
                }
            }
        }
    }

    fn dot_is_dotted_pair(&self, close: char) -> bool {
        match self.peek_at(1) {
            None => true,
            Some(c) => c.is_whitespace() || c == close,
        }
    }

    fn read_hash(&mut self) -> Result<Datum, DatumError> {
        let rest: String = self.chars[self.pos..].iter().take(6).collect();
        if rest.starts_with("#true") {
            self.pos += 5;
            self.expect_delimiter()?;
            return Ok(Datum::Bool(true));
        }
        if rest.starts_with("#false") {
            self.pos += 6;
            self.expect_delimiter()?;
            return Ok(Datum::Bool(false));
        }
        if rest.starts_with("#t") {
            self.pos += 2;
            self.expect_delimiter()?;
            return Ok(Datum::Bool(true));
        }
        if rest.starts_with("#f") {
            self.pos += 2;
            self.expect_delimiter()?;
            return Ok(Datum::Bool(false));
        }
        Err(self.error("unsupported `#` datum"))
    }

    fn expect_delimiter(&self) -> Result<(), DatumError> {
        match self.peek() {
            None => Ok(()),
            Some(c) if is_delimiter(c) => Ok(()),
            Some(_) => Err(self.error("bad `#` syntax")),
        }
    }

    fn read_atom(&mut self) -> Result<Datum, DatumError> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if is_delimiter(c) {
                break;
            }
            self.pos += 1;
        }
        let token: String = self.chars[start..self.pos].iter().collect();
        if token.is_empty() {
            return Err(self.error("unexpected character"));
        }
        if let Ok(n) = token.parse::<i64>() {
            return Ok(Datum::Int(n));
        }
        Ok(Datum::Symbol(token))
    }

    fn read_hex(&mut self, max: usize) -> Result<u32, DatumError> {
        let mut hex = String::new();
        while hex.len() < max {
            match self.peek() {
                Some(h) if h.is_ascii_hexdigit() => {
                    hex.push(h);
                    self.pos += 1;
                }
                _ => break,
            }
        }
        if hex.is_empty() {
            return Err(self.error("missing hex digits"));
        }
        u32::from_str_radix(&hex, 16).map_err(|_| self.error("bad hex escape"))
    }

    fn read_string(&mut self) -> Result<String, DatumError> {
        let mut out = String::new();
        loop {
            let c = self
                .next_char()
                .ok_or_else(|| self.error("unterminated string"))?;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let e = self
                        .next_char()
                        .ok_or_else(|| self.error("unterminated escape"))?;
                    match e {
                        'a' => out.push('\x07'),
                        'b' => out.push('\x08'),
                        't' => out.push('\t'),
                        'n' => out.push('\n'),
                        'v' => out.push('\x0b'),
                        'f' => out.push('\x0c'),
                        'r' => out.push('\r'),
                        'e' => out.push('\x1b'),
                        '\\' => out.push('\\'),
                        '"' => out.push('"'),
                        '\'' => out.push('\''),
                        'x' => {
                            let n = self.read_hex(2)?;
                            out.push(
                                char::from_u32(n).ok_or_else(|| self.error("bad `\\x` escape"))?,
                            );
                        }
                        'u' => {
                            let n = self.read_hex(4)?;
                            out.push(
                                char::from_u32(n).ok_or_else(|| self.error("bad `\\u` escape"))?,
                            );
                        }
                        'U' => {
                            let n = self.read_hex(8)?;
                            out.push(
                                char::from_u32(n).ok_or_else(|| self.error("bad `\\U` escape"))?,
                            );
                        }
                        '0'..='7' => {
                            let mut digits = String::new();
                            digits.push(e);
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ '0'..='7') => {
                                        digits.push(d);
                                        self.pos += 1;
                                    }
                                    _ => break,
                                }
                            }
                            let n = u32::from_str_radix(&digits, 8)
                                .map_err(|_| self.error("bad octal escape"))?;
                            out.push(
                                char::from_u32(n)
                                    .ok_or_else(|| self.error("bad octal escape"))?,
                            );
                        }
                        '\n' => {
                            while matches!(self.peek(), Some(c) if c.is_whitespace()) {
                                self.pos += 1;
                            }
                        }
                        other => {
                            return Err(self.error(format!("bad escape `\\{}`", other)));
                        }
                    }
                }
                c => out.push(c),
            }
        }
    }
}

/// input-port -> (listof any/c), every datum in the file
pub fn read_all_datums<R: BufRead>(mut input: R) -> Result<Vec<Datum>, DatumError> {
    let mut text = String::new();
    input.read_to_string(&mut text).map_err(|e| DatumError {
        message: e.to_string(),
        position: 0,
    })?;
    let chars: Vec<char> = text.chars().collect();
    let mut reader = DatumReader {
        chars: &chars,
        pos: 0,
    };
    let mut datums = Vec::new();
    while let Some(datum) = reader.read_datum()? {
        datums.push(datum);
    }
    Ok(datums)
}

// ---------------------------------------------------------------------------
// manifest-entry

/// A manifest is the list of declarations it holds.
pub type Manifest = Vec<ManifestEntry>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestEntry {
    pub name: String,
    pub url: String,
    pub namespace: String,
    pub added: i64,
    pub last_fetched: Option<i64>,
    pub fsck_allow: Vec<String>,
    pub allow_large: bool,
}

impl ManifestEntry {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

/// D-8 package name: non-empty ASCII letters, digits, `-`, `_` and `.`,
/// starting and ending with a letter or digit (so it is a safe path component).
pub fn package_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 128 {
        return false;
    }
    let first = name.chars().next().unwrap();
    let last = name.chars().last().unwrap();
    if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
        return false;
    }
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Validate a manifest entry's fields, the guard of the `manifest-entry` struct.
pub fn manifest_entry(
    name: &Datum,
    url: &Datum,
    namespace: &Datum,
    added: &Datum,
    last_fetched: &Datum,
    fsck_allow: &Datum,
    allow_large: &Datum,
) -> Result<ManifestEntry, StateError> {
    let name = match name {
        Datum::Str(s) if package_name(s) => s.clone(),
        _ => {
            return Err(raise_state_error(
                "spec",
                "manifest-entry",
                "bad package name",
                vec![field("name", name)],
            ))
        }
    };

    let url = match url {
        Datum::Str(s) => s.clone(),
        _ => {
            return Err(raise_state_error(
                "spec",
                "manifest-entry",
                "url must be a string",
                vec![field("url", url)],
            ))
        }
    };

    let namespace = match namespace {
        Datum::Str(s) => s.clone(),
        _ => {
            return Err(raise_state_error(
                "spec",
                "manifest-entry",
                "namespace must be a string",
                vec![field("namespace", namespace)],
            ))
        }
    };

    let added = match added {
        Datum::Int(n) => *n,
        _ => {
            return Err(raise_state_error(
                "spec",
                "manifest-entry",
                "added must be integer seconds",
                vec![field("added", added)],
            ))
        }
    };

    let last_fetched = match last_fetched {
        Datum::Bool(false) => None,
        Datum::Int(n) => Some(*n),
        _ => {
            return Err(raise_state_error(
                "spec",
                "manifest-entry",
                "last-fetched must be integer seconds or #f",
                vec![field("last-fetched", last_fetched)],
            ))
        }
    };

    let fsck_allow = match fsck_allow {
        Datum::List(items) => {
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Datum::Str(s) => ids.push(s.clone()),
                    _ => {
                        return Err(raise_state_error(
                            "spec",
                            "manifest-entry",
                            "fsck-allow must be a list of strings",
                            vec![field("fsck-allow", fsck_allow)],
                        ))
                    }
                }
            }
            ids
        }
        _ => {
            return Err(raise_state_error(
                "spec",
                "manifest-entry",
                "fsck-allow must be a list of strings",
                vec![field("fsck-allow", fsck_allow)],
            ))
        }
    };

    let allow_large = match allow_large {
        Datum::Bool(b) => *b,
        _ => {
            return Err(raise_state_error(
                "spec",
                "manifest-entry",
                "allow-large? must be a boolean",
                vec![field("allow-large?", allow_large)],
            ))
        }
    };

    Ok(ManifestEntry {
        name,
        url,
        namespace,
        added,
        last_fetched,
        fsck_allow,
        allow_large,
    })
}

/// any -> manifest-entry, one datum validated or kind `config`
pub fn read_entry(datum: &Datum) -> Result<ManifestEntry, StateError> {
    let parts = match datum {
        Datum::List(items)
            if items.len() == 8
                && matches!(items.first(), Some(Datum::Symbol(s)) if s == "package") =>
        {
            &items[1..]
        }
        _ => {
            return Err(raise_state_error(
                "config",
                "manifest-read",
                "bad manifest entry",
                vec![field("datum", datum)],
            ))
        }
    };
    manifest_entry(
        &parts[0], &parts[1], &parts[2], &parts[3], &parts[4], &parts[5], &parts[6],
    )
}

/// Validate a package source url: a `scheme://host/path` url or a scp-like
/// `[user@]host:path` git url, with no whitespace or control characters.
pub fn check_source_url(url: &str) -> Result<(), StateError> {
    let bad = || {
        raise_state_error(
            "spec",
            "source-url",
            "bad source url",
            vec![string_field("url", url)],
        )
    };

    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad());
    }

    if let Some((scheme, rest)) = url.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if !matches!(
            scheme.as_str(),
            "http" | "https" | "ssh" | "git" | "file" | "git+ssh" | "git+https"
        ) {
            return Err(bad());
        }
        if scheme == "file" {
            return if rest.is_empty() { Err(bad()) } else { Ok(()) };
        }
        let (authority, path) = match rest.split_once('/') {
            Some((authority, path)) => (authority, path),
            None => (rest, ""),
        };
        let host = authority
            .rsplit_once('@')
            .map(|(_, host)| host)
            .unwrap_or(authority);
        let host = host.split_once(':').map(|(host, _)| host).unwrap_or(host);
        return if host.is_empty() || path.is_empty() {
            Err(bad())
        } else {
            Ok(())
        };
    }

    if let Some((authority, path)) = url.split_once(':') {
        if authority.is_empty() || path.is_empty() {
            return Err(bad());
        }
        let host = authority
            .rsplit_once('@')
            .map(|(_, host)| host)
            .unwrap_or(authority);
        if host.is_empty() {
            return Err(bad());
        }
        return Ok(());
    }

    Err(bad())
}

/// path-string -> (listof manifest-entry?), missing file reads empty
pub fn manifest_read<P: AsRef<Path>>(path: P) -> Result<Vec<ManifestEntry>, StateError> {
    let p = path.as_ref();
    if !p.exists() {
        return Ok(Vec::new());
    }

    let file = File::open(p)
        .map_err(|e| io_state_error("manifest-read", "cannot open manifest", p, e))?;

    let datums = read_all_datums(BufReader::new(file)).map_err(|e| {
        raise_state_error(
            "config",
            "manifest-read",
            "cannot read manifest",
            vec![("file".to_string(), p.to_string_lossy().into_owned())],
        )
        .with_cause(e.into())
    })?;

    let mut entries = Vec::with_capacity(datums.len());
    for datum in &datums {
        let entry = read_entry(datum)?;
        check_source_url(&entry.url).map_err(|bad| {
            raise_state_error(
                "config",
                "manifest-read",
                "bad package url",
                vec![string_field("name", &entry.name)],
            )
            .with_cause(bad)
        })?;
        entries.push(entry);
    }
    Ok(entries)
}

/// manifest-entry -> datum, plain data for write
pub fn entry_to_datum(e: &ManifestEntry) -> Datum {
    Datum::List(vec![
        Datum::Symbol("package".to_string()),
        Datum::Str(e.name.clone()),
        Datum::Str(e.url.clone()),
        Datum::Str(e.namespace.clone()),
        Datum::Int(e.added),
        match e.last_fetched {
            Some(n) => Datum::Int(n),
            None => Datum::Bool(false),
        },
        Datum::List(e.fsck_allow.iter().cloned().map(Datum::Str).collect()),
        Datum::Bool(e.allow_large),
    ])
}

/// path-string (listof manifest-entry?) -> void, atomic staging+rename
pub fn manifest_write<P: AsRef<Path>>(
    path: P,
    entries: &[ManifestEntry],
) -> Result<(), StateError> {
    let p = path.as_ref();
    let mut staging = p.as_os_str().to_os_string();
    staging.push(".tmp");
    let staging = PathBuf::from(staging);

    let file = File::create(&staging).map_err(|e| {
        io_state_error(
            "manifest-write",
            "cannot create staging manifest",
            &staging,
            e,
        )
    })?;
    {
        let mut out = BufWriter::new(file);
        for entry in entries {
            writeln!(out, "{}", entry_to_datum(entry)).map_err(|e| {
                io_state_error("manifest-write", "cannot write manifest", &staging, e)
            })?;
        }
        out.flush().map_err(|e| {
            io_state_error("manifest-write", "cannot write manifest", &staging, e)
        })?;
    }

    // rename(2) replaces the destination atomically on Unix.
    fs::rename(&staging, p)
        .map_err(|e| io_state_error("manifest-write", "cannot replace manifest", p, e))?;
    Ok(())
}

/// (listof manifest-entry?) manifest-entry? -> (listof manifest-entry?)
pub fn manifest_upsert(
    mut entries: Vec<ManifestEntry>,
    e: ManifestEntry,
) -> Vec<ManifestEntry> {
    match entries.iter().position(|entry| entry.name == e.name) {
        Some(pos) => entries[pos] = e,
        None => entries.push(e),
    }
    entries
}

/// (listof manifest-entry?) string? -> (or/c manifest-entry? #f)
pub fn manifest_get<'a>(entries: &'a [ManifestEntry], name: &str) -> Option<&'a ManifestEntry> {
    entries.iter().find(|entry| entry.name == name)
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = StateKind::from(error.kind.as_str());
        let message = error.to_string();
        ExnFailState::new(message, kind, error.fields.clone(), None, Some(Box::new(error)))
    }
}
