//! lockfile read and write, atomic and sorted. No network.
//!
//! The lockfile is the pinned-state format: it lives beside the manifest it
//! is read with. The on-disk shape is
//!
//! ```text
//! (lockfile (format-version 2)
//!           (pins (ENTRY ...)))
//! ```
//!
//! with ENTRY = (NAME VERSION COMMIT URL SLOT FLAGS SPEC-HASH INPUT-HASH
//!                (DEPS ...)), sorted by NAME then SLOT for useful diffs.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::error::Error;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

/// Largest lockfile accepted by the reader.
pub const MAX_LOCK_BYTES: usize = 1_000_000;

/// Error class carried by a lockfile failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Spec,
    Config,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Spec => "spec",
            ErrorKind::Config => "config",
        }
    }
}

/// A validation or I/O failure. `kind` mirrors the caller-visible error
/// class, while `fields` carries the structured context used in messages.
#[derive(Debug)]
pub struct StateError {
    pub kind: ErrorKind,
    pub who: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
    pub cause: Option<Box<dyn Error>>,
}

impl StateError {
    pub fn new(kind: ErrorKind, who: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind,
            who: who.into(),
            message: message.into(),
            fields: Vec::new(),
            hint: None,
            cause: None,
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

    pub fn cause(mut self, cause: impl Error + 'static) -> Self {
        self.cause = Some(Box::new(cause));
        self
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.who, self.message)?;
        for (key, value) in &self.fields {
            write!(f, " {key}={value}")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " ({hint})")?;
        }
        Ok(())
    }
}

impl Error for StateError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause.as_deref()
    }
}

pub type LockResult<T> = Result<T, StateError>;

fn state_error(
    kind: ErrorKind,
    who: impl Into<String>,
    message: impl Into<String>,
) -> StateError {
    StateError::new(kind, who, message)
}

fn io_state_error(who: &str, message: &str, error: io::Error) -> StateError {
    state_error(ErrorKind::Spec, who, message).cause(error)
}

/// A package version pin. The original spelling is preserved.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(String);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        if valid_version_string(text) {
            Some(Self(text.to_string()))
        } else {
            None
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for Version {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Version::parse(s).ok_or_else(|| format!("invalid version {s:?}"))
    }
}

fn valid_version_string(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    for part in text.split('.') {
        if part.is_empty() {
            return false;
        }
        let mut chars = part.chars();
        match chars.next() {
            Some(c) if c.is_ascii_digit() => {}
            _ => return false,
        }
        if !chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '+') {
            return false;
        }
    }
    true
}

/// Resolved feature flags, kept in their canonical order.
pub type Flags = Vec<(String, bool)>;

/// One pinned package row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockEntry {
    pub name: String,
    pub version: Version,
    pub commit: String,
    pub url: String,
    pub slot: String,
    pub flags: Flags,
    pub spec_hash: String,
    pub input_hash: String,
    pub deps: Vec<String>,
}

impl LockEntry {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        name: String,
        version: Version,
        commit: String,
        url: String,
        slot: String,
        flags: Flags,
        spec_hash: String,
        input_hash: String,
        deps: Vec<String>,
    ) -> LockResult<Self> {
        if !is_package_name(&name) {
            return Err(state_error(ErrorKind::Spec, "lock-entry", "bad package name")
                .field("value", &name));
        }
        if !is_git_id(&commit) {
            return Err(state_error(ErrorKind::Spec, "lock-entry", "not a commit id")
                .field("value", &commit));
        }
        if url.is_empty() {
            return Err(state_error(ErrorKind::Spec, "lock-entry", "url must be nonempty")
                .field("value", &url));
        }
        if !is_slot_name(&slot) {
            return Err(state_error(ErrorKind::Spec, "lock-entry", "bad slot name")
                .field("value", &slot));
        }
        if flags
            .iter()
            .any(|(name, _)| name.is_empty() || !is_symbol_text(name))
        {
            return Err(state_error(
                ErrorKind::Spec,
                "lock-entry",
                "flags must be name.value",
            )
            .field("value", flags_to_racket(&flags)));
        }
        if spec_hash.is_empty() {
            return Err(state_error(
                ErrorKind::Spec,
                "lock-entry",
                "spec hash must be nonempty",
            )
            .field("value", &spec_hash));
        }
        if input_hash.is_empty() {
            return Err(state_error(
                ErrorKind::Spec,
                "lock-entry",
                "input hash must be nonempty",
            )
            .field("value", &input_hash));
        }
        Ok(Self {
            name,
            version,
            commit,
            url,
            slot,
            flags,
            spec_hash,
            input_hash,
            deps,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> &Version {
        &self.version
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn slot(&self) -> &str {
        &self.slot
    }

    pub fn flags(&self) -> &Flags {
        &self.flags
    }

    pub fn spec_hash(&self) -> &str {
        &self.spec_hash
    }

    pub fn input_hash(&self) -> &str {
        &self.input_hash
    }

    pub fn deps(&self) -> &[String] {
        &self.deps
    }
}

pub fn lock_entry_name(entry: &LockEntry) -> &str {
    entry.name()
}

pub fn lock_entry_version(entry: &LockEntry) -> &Version {
    entry.version()
}

pub fn lock_entry_commit(entry: &LockEntry) -> &str {
    entry.commit()
}

pub fn lock_entry_slot(entry: &LockEntry) -> &str {
    entry.slot()
}

/// The whole pinned set. Entries are kept in canonical order by callers that
/// write or convert them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lockfile {
    pub entries: Vec<LockEntry>,
}

pub fn lockfile_entries(lockfile: &Lockfile) -> &[LockEntry] {
    lockfile.entries()
}

impl Lockfile {
    pub fn new(entries: Vec<LockEntry>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[LockEntry] {
        &self.entries
    }
}

/// A plain datum, the interchange shape used by the datum converters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Datum {
    Symbol(String),
    String(String),
    Integer(i64),
    Boolean(bool),
    List(Vec<Datum>),
    Pair(Box<Datum>, Box<Datum>),
}

impl Datum {
    pub fn symbol(name: impl Into<String>) -> Self {
        Datum::Symbol(name.into())
    }

    pub fn string(value: impl Into<String>) -> Self {
        Datum::String(value.into())
    }

    /// Render the datum in the reader's external representation.
    pub fn to_racket(&self) -> String {
        let mut out = String::new();
        self.write_racket(&mut out);
        out
    }

    pub fn write_racket(&self, out: &mut String) {
        match self {
            Datum::Symbol(name) => write_symbol(name, out),
            Datum::String(value) => write_string(value, out),
            Datum::Integer(value) => out.push_str(&value.to_string()),
            Datum::Boolean(value) => out.push_str(if *value { "#t" } else { "#f" }),
            Datum::List(items) => {
                out.push('(');
                for (index, item) in items.iter().enumerate() {
                    if index != 0 {
                        out.push(' ');
                    }
                    item.write_racket(out);
                }
                out.push(')');
            }
            Datum::Pair(car, cdr) => write_pair(car, cdr, out),
        }
    }
}

fn write_pair(car: &Datum, cdr: &Datum, out: &mut String) {
    out.push('(');
    car.write_racket(out);
    let mut tail = cdr;
    loop {
        match tail {
            Datum::Pair(next_car, next_cdr) => {
                out.push(' ');
                next_car.write_racket(out);
                tail = next_cdr.as_ref();
            }
            Datum::List(items) => {
                for item in items {
                    out.push(' ');
                    item.write_racket(out);
                }
                out.push(')');
                return;
            }
            other => {
                out.push_str(" . ");
                other.write_racket(out);
                out.push(')');
                return;
            }
        }
    }
}

fn write_symbol(name: &str, out: &mut String) {
    let needs_bars = name.is_empty()
        || name == "."
        || name.parse::<i64>().is_ok()
        || name.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | ',' | ';' | '|' | '\\' | '#'
                )
        });
    if !needs_bars {
        out.push_str(name);
        return;
    }
    out.push('|');
    for c in name.chars() {
        if c == '|' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('|');
}

fn write_string(value: &str, out: &mut String) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn flags_to_racket(flags: &Flags) -> String {
    flags_to_datum(flags).to_racket()
}

fn flags_to_datum(flags: &Flags) -> Datum {
    Datum::List(
        flags
            .iter()
            .map(|(name, value)| {
                Datum::Pair(
                    Box::new(Datum::Symbol(name.clone())),
                    Box::new(Datum::Boolean(*value)),
                )
            })
            .collect(),
    )
}

fn deps_to_datum(deps: &[String]) -> Datum {
    Datum::List(deps.iter().cloned().map(Datum::String).collect())
}

fn flags_from_datum(datum: &Datum) -> Option<Flags> {
    let Datum::List(items) = datum else {
        return None;
    };
    let mut flags = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Datum::Pair(car, cdr) => match (&**car, &**cdr) {
                (Datum::Symbol(name), Datum::Boolean(value)) => {
                    flags.push((name.clone(), *value));
                }
                _ => return None,
            },
            _ => return None,
        }
    }
    Some(flags)
}

fn deps_from_datum(datum: &Datum) -> Option<Vec<String>> {
    let Datum::List(items) = datum else {
        return None;
    };
    items
        .iter()
        .map(|item| match item {
            Datum::String(value) => Some(value.clone()),
            _ => None,
        })
        .collect()
}

/// A source location, used to make validation messages point at the datum
/// that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loc {
    pub source: String,
    pub line: usize,
    pub column: usize,
}

impl fmt::Display for Loc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.source, self.line, self.column)
    }
}

/// A parsed datum with its source location.
#[derive(Clone, Debug)]
pub enum Sexp {
    Symbol(String, Loc),
    String(String, Loc),
    Integer(i64, Loc),
    Boolean(bool, Loc),
    List(Vec<Sexp>, Loc),
    Pair(Box<Sexp>, Box<Sexp>, Loc),
}

impl Sexp {
    pub fn loc(&self) -> &Loc {
        match self {
            Sexp::Symbol(_, loc)
            | Sexp::String(_, loc)
            | Sexp::Integer(_, loc)
            | Sexp::Boolean(_, loc)
            | Sexp::List(_, loc)
            | Sexp::Pair(_, _, loc) => loc,
        }
    }

    pub fn to_datum(&self) -> Datum {
        match self {
            Sexp::Symbol(name, _) => Datum::Symbol(name.clone()),
            Sexp::String(value, _) => Datum::String(value.clone()),
            Sexp::Integer(value, _) => Datum::Integer(*value),
            Sexp::Boolean(value, _) => Datum::Boolean(*value),
            Sexp::List(items, _) => Datum::List(items.iter().map(Sexp::to_datum).collect()),
            Sexp::Pair(car, cdr, _) => {
                Datum::Pair(Box::new(car.to_datum()), Box::new(cdr.to_datum()))
            }
        }
    }

    pub fn as_list(&self) -> Option<&[Sexp]> {
        match self {
            Sexp::List(items, _) => Some(items),
            _ => None,
        }
    }

    pub fn as_symbol(&self) -> Option<&str> {
        match self {
            Sexp::Symbol(name, _) => Some(name),
            _ => None,
        }
    }
}

#[derive(Debug)]
struct ReadError {
    loc: Loc,
    message: String,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.loc, self.message)
    }
}

impl Error for ReadError {}

struct Parser {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    column: usize,
    source: String,
}

impl Parser {
    fn new(text: &str, source: String) -> Self {
        Self {
            chars: text.chars().collect(),
            pos: 0,
            line: 1,
            column: 1,
            source,
        }
    }

    fn loc(&self) -> Loc {
        Loc {
            source: self.source.clone(),
            line: self.line,
            column: self.column,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_n(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }

    fn skip_ws_comments(&mut self) -> Result<(), ReadError> {
        loop {
            while matches!(self.peek(), Some(c) if c.is_whitespace()) {
                self.bump();
            }
            match self.peek() {
                Some(';') => {
                    while let Some(c) = self.bump() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                Some('#') if self.peek_n(1) == Some('|') => {
                    let loc = self.loc();
                    self.bump();
                    self.bump();
                    let mut depth = 1usize;
                    while depth > 0 {
                        match self.bump() {
                            None => {
                                return Err(ReadError {
                                    loc,
                                    message: "unterminated block comment".to_string(),
                                });
                            }
                            Some('#') if self.peek() == Some('|') => {
                                self.bump();
                                depth += 1;
                            }
                            Some('|') if self.peek() == Some('#') => {
                                self.bump();
                                depth -= 1;
                            }
                            Some(_) => {}
                        }
                    }
                }
                Some('#') if self.peek_n(1) == Some(';') => {
                    let loc = self.loc();
                    self.bump();
                    self.bump();
                    if self.read()?.is_none() {
                        return Err(ReadError {
                            loc,
                            message: "expected a datum after #;".to_string(),
                        });
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn read(&mut self) -> Result<Option<Sexp>, ReadError> {
        self.skip_ws_comments()?;
        let Some(c) = self.peek() else {
            return Ok(None);
        };
        let loc = self.loc();
        match c {
            '(' => self.read_list(')', loc).map(Some),
            '[' => self.read_list(']', loc).map(Some),
            ')' | ']' => Err(ReadError {
                loc,
                message: format!("unexpected '{c}'"),
            }),
            '"' => self.read_string(loc).map(Some),
            '\'' => {
                self.bump();
                let inner = self.read_required("quoted datum")?;
                Ok(Some(Sexp::List(
                    vec![Sexp::Symbol("quote".to_string(), loc.clone()), inner],
                    loc,
                )))
            }
            _ => self.read_atom(loc).map(Some),
        }
    }

    fn read_required(&mut self, what: &str) -> Result<Sexp, ReadError> {
        match self.read()? {
            Some(value) => Ok(value),
            None => Err(ReadError {
                loc: self.loc(),
                message: format!("expected {what}"),
            }),
        }
    }

    fn read_list(&mut self, close: char, loc: Loc) -> Result<Sexp, ReadError> {
        self.bump();
        let mut items = Vec::new();
        loop {
            self.skip_ws_comments()?;
            match self.peek() {
                None => {
                    return Err(ReadError {
                        loc,
                        message: "unterminated list".to_string(),
                    });
                }
                Some(c) if c == close => {
                    self.bump();
                    return Ok(Sexp::List(items, loc));
                }
                Some(c) if (c == ')' || c == ']') && c != close => {
                    let loc = self.loc();
                    return Err(ReadError {
                        loc,
                        message: format!("unexpected '{c}'"),
                    });
                }
                Some('.') if self.dot_is_token() => {
                    if items.is_empty() {
                        return Err(ReadError {
                            loc,
                            message: "dot before any list element".to_string(),
                        });
                    }
                    self.bump();
                    let tail = self.read_required("pair tail")?;
                    self.skip_ws_comments()?;
                    match self.peek() {
                        Some(c) if c == close => {
                            self.bump();
                            let mut result = tail;
                            for item in items.into_iter().rev() {
                                result = Sexp::Pair(
                                    Box::new(item),
                                    Box::new(result),
                                    loc.clone(),
                                );
                            }
                            return Ok(result);
                        }
                        _ => {
                            return Err(ReadError {
                                loc,
                                message: format!("expected '{close}' after pair tail"),
                            });
                        }
                    }
                }
                _ => {
                    let item = self.read_required("list element")?;
                    items.push(item);
                }
            }
        }
    }

    fn dot_is_token(&self) -> bool {
        match self.peek_n(1) {
            None => true,
            Some(c) => is_delimiter(c),
        }
    }

    fn read_string(&mut self, loc: Loc) -> Result<Sexp, ReadError> {
        self.bump();
        let mut value = String::new();
        loop {
            match self.bump() {
                None => {
                    return Err(ReadError {
                        loc,
                        message: "unterminated string".to_string(),
                    });
                }
                Some('"') => return Ok(Sexp::String(value, loc)),
                Some('\\') => match self.bump() {
                    None => {
                        return Err(ReadError {
                            loc,
                            message: "unterminated string escape".to_string(),
                        });
                    }
                    Some('n') => value.push('\n'),
                    Some('t') => value.push('\t'),
                    Some('r') => value.push('\r'),
                    Some('b') => value.push('\u{8}'),
                    Some('f') => value.push('\u{c}'),
                    Some('a') => value.push('\u{7}'),
                    Some('v') => value.push('\u{b}'),
                    Some('0') => value.push('\0'),
                    Some('"') => value.push('"'),
                    Some('\\') => value.push('\\'),
                    Some('\'') => value.push('\''),
                    Some('u') => {
                        let c = self.read_hex_escape(4)?;
                        value.push(c);
                    }
                    Some('U') => {
                        let c = self.read_hex_escape(8)?;
                        value.push(c);
                    }
                    Some('x') => {
                        let mut hex = String::new();
                        loop {
                            match self.bump() {
                                Some(';') => break,
                                Some(c) if c.is_ascii_hexdigit() => hex.push(c),
                                Some(c) => {
                                    return Err(ReadError {
                                        loc,
                                        message: format!("bad hex escape near '{c}'"),
                                    });
                                }
                                None => {
                                    return Err(ReadError {
                                        loc,
                                        message: "unterminated hex escape".to_string(),
                                    });
                                }
                            }
                        }
                        let code = u32::from_str_radix(&hex, 16).map_err(|_| ReadError {
                            loc: loc.clone(),
                            message: "bad hex escape".to_string(),
                        })?;
                        value.push(char::from_u32(code).ok_or_else(|| ReadError {
                            loc: loc.clone(),
                            message: "invalid character code".to_string(),
                        })?);
                    }
                    Some('\n') => {}
                    Some(c) => value.push(c),
                },
                Some(c) => value.push(c),
            }
        }
    }

    fn read_hex_escape(&mut self, count: usize) -> Result<char, ReadError> {
        let loc = self.loc();
        let mut code = 0u32;
        for _ in 0..count {
            match self.bump() {
                Some(c) if c.is_ascii_hexdigit() => {
                    code = code * 16 + c.to_digit(16).unwrap();
                }
                Some(c) => {
                    return Err(ReadError {
                        loc,
                        message: format!("bad hex digit '{c}'"),
                    });
                }
                None => {
                    return Err(ReadError {
                        loc,
                        message: "unterminated hex escape".to_string(),
                    });
                }
            }
        }
        char::from_u32(code).ok_or_else(|| ReadError {
            loc,
            message: "invalid character code".to_string(),
        })
    }

    fn read_atom(&mut self, loc: Loc) -> Result<Sexp, ReadError> {
        let mut raw = String::new();
        while let Some(c) = self.peek() {
            if is_delimiter(c) {
                break;
            }
            raw.push(self.bump().unwrap());
        }
        if raw.is_empty() {
            return Err(ReadError {
                loc,
                message: "unexpected character".to_string(),
            });
        }
        match raw.as_str() {
            "#t" | "#true" => Ok(Sexp::Boolean(true, loc)),
            "#f" | "#false" => Ok(Sexp::Boolean(false, loc)),
            _ if raw.starts_with('#') => Err(ReadError {
                loc,
                message: format!("unsupported reader syntax {raw:?}"),
            }),
            _ if looks_like_integer(&raw) => raw
                .parse::<i64>()
                .map(|value| Sexp::Integer(value, loc.clone()))
                .map_err(|_| ReadError {
                    loc: loc.clone(),
                    message: "integer out of range".to_string(),
                }),
            _ => Ok(Sexp::Symbol(raw, loc)),
        }
    }
}

fn is_delimiter(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | ',' | ';'
        )
}

fn looks_like_integer(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn lock_loc_string(stx: &Sexp) -> String {
    stx.loc().to_string()
}

fn lock_fail<T>(stx: &Sexp, hint: impl Into<String>) -> LockResult<T> {
    Err(state_error(
        ErrorKind::Spec,
        "read-lockfile",
        "invalid lockfile",
    )
    .field("at", lock_loc_string(stx))
    .hint(hint))
}

fn lock_read_one(path: &Path) -> LockResult<Sexp> {
    let file = File::open(path)
        .map_err(|error| io_state_error("read-lockfile", "cannot read lockfile", error))?;
    let mut limited = file.take(MAX_LOCK_BYTES as u64);
    let mut bytes = Vec::new();
    limited
        .read_to_end(&mut bytes)
        .map_err(|error| io_state_error("read-lockfile", "cannot read lockfile", error))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let mut parser = Parser::new(&text, path_text(path));

    let first = match parser.read() {
        Ok(Some(value)) => value,
        Ok(None) => {
            return Err(state_error(ErrorKind::Spec, "read-lockfile", "empty lockfile")
                .field("file", path_text(path)));
        }
        Err(error) => {
            return Err(
                state_error(ErrorKind::Spec, "read-lockfile", "cannot read lockfile")
                    .field("file", path_text(path))
                    .cause(error),
            );
        }
    };

    match parser.read() {
        Ok(None) => Ok(first),
        Ok(Some(_)) => Err(
            state_error(ErrorKind::Spec, "read-lockfile", "trailing data")
                .field("file", path_text(path))
                .hint("one (lockfile ...) form per file"),
        ),
        Err(error) => Err(
            state_error(ErrorKind::Spec, "read-lockfile", "cannot read lockfile")
                .field("file", path_text(path))
                .cause(error),
        ),
    }
}

fn lock_check_keys(forms: &[Sexp]) -> LockResult<()> {
    let mut seen = Vec::new();
    for form in forms {
        match form.as_list() {
            Some(parts) if !parts.is_empty() => {
                seen = lock_check_one(&parts[0], seen)?;
            }
            _ => return lock_fail(form, "expected a (KEY ...) form"),
        }
    }
    Ok(())
}

fn lock_check_one(key_stx: &Sexp, seen: Vec<String>) -> LockResult<Vec<String>> {
    let head = key_stx.to_datum();
    let name = match &head {
        Datum::Symbol(name) => name.clone(),
        _ => {
            return lock_fail(key_stx, format!("unknown key '{}'", head.to_racket()));
        }
    };
    if name == "format-version" || name == "pins" {
        if seen.iter().any(|seen_name| seen_name == &name) {
            return lock_fail(key_stx, format!("duplicate field '{name}'"));
        }
        let mut seen = seen;
        seen.push(name);
        Ok(seen)
    } else {
        lock_fail(key_stx, format!("unknown key '{name}'"))
    }
}

fn lock_find_field<'a>(forms: &'a [Sexp], key: &str) -> Option<&'a Sexp> {
    forms.iter().find(|form| {
        form.as_list()
            .and_then(|parts| parts.first())
            .and_then(Sexp::as_symbol)
            == Some(key)
    })
}

fn lock_need_field<'a>(forms: &'a [Sexp], key: &str, top: &Sexp) -> LockResult<&'a Sexp> {
    match lock_find_field(forms, key) {
        Some(form) => Ok(form),
        None => lock_fail(top, format!("missing required field '{key}'")),
    }
}

fn lock_one_arg<'a>(form: &'a Sexp, key: &str) -> LockResult<&'a Sexp> {
    match form.as_list() {
        Some(parts) if parts.len() == 2 => Ok(&parts[1]),
        _ => lock_fail(form, format!("field '{key}' takes exactly one value")),
    }
}

fn lock_convert_version(stx: &Sexp) -> LockResult<Version> {
    let datum = stx.to_datum();
    match datum {
        Datum::String(value) => match Version::parse(&value) {
            Some(version) => Ok(version),
            None => lock_fail(
                stx,
                format!("invalid version {}", Datum::String(value).to_racket()),
            ),
        },
        _ => lock_fail(stx, "version must be a string"),
    }
}

fn lock_convert_commit(stx: &Sexp) -> LockResult<String> {
    let datum = stx.to_datum();
    match datum {
        Datum::String(value) if is_git_id(&value) => Ok(value),
        other => lock_fail(stx, format!("not a commit id {}", other.to_racket())),
    }
}

fn lock_convert_slot(stx: &Sexp) -> LockResult<String> {
    let datum = stx.to_datum();
    match datum {
        Datum::Symbol(name) if is_slot_name(&name) => Ok(name),
        other => lock_fail(stx, format!("bad slot name {}", other.to_racket())),
    }
}

fn lock_convert_flags(stx: &Sexp) -> LockResult<Flags> {
    let datum = stx.to_datum();
    match flags_from_datum(&datum) {
        Some(flags) => Ok(flags),
        None => lock_fail(
            stx,
            format!("flags must be name.value pairs, got {}", datum.to_racket()),
        ),
    }
}

fn lock_convert_hash(stx: &Sexp, what: &str) -> LockResult<String> {
    let datum = stx.to_datum();
    match datum {
        Datum::String(value) if !value.is_empty() => Ok(value),
        _ => lock_fail(stx, format!("{what} must be a nonempty string")),
    }
}

fn lock_convert_deps(stx: &Sexp) -> LockResult<Vec<String>> {
    let datum = stx.to_datum();
    match deps_from_datum(&datum) {
        Some(deps) => Ok(deps),
        None => lock_fail(stx, format!("deps must be strings, got {}", datum.to_racket())),
    }
}

fn lock_convert_url(stx: &Sexp) -> LockResult<String> {
    let datum = stx.to_datum();
    match datum {
        Datum::String(url) => match check_source_url(&url) {
            Ok(()) => Ok(url),
            Err(reason) => lock_fail(
                stx,
                format!("rejected git URL {} ({reason})", Datum::String(url).to_racket()),
            ),
        },
        _ => lock_fail(stx, "URL must be a string"),
    }
}

fn lock_convert_name(stx: &Sexp) -> LockResult<String> {
    let datum = stx.to_datum();
    match datum {
        Datum::Symbol(name) if is_package_name(&name) => Ok(name),
        other => lock_fail(stx, format!("invalid package name {}", other.to_racket())),
    }
}

fn lock_read_entry(item: &Sexp) -> LockResult<LockEntry> {
    let parts = match item.as_list() {
        Some(parts) if parts.len() == 9 => parts,
        _ => {
            return lock_fail(
                item,
                "pin must be (NAME VERSION COMMIT URL SLOT FLAGS SPECHASH INPUTHASH (DEPS ...))",
            );
        }
    };
    LockEntry::new(
        lock_convert_name(&parts[0])?,
        lock_convert_version(&parts[1])?,
        lock_convert_commit(&parts[2])?,
        lock_convert_url(&parts[3])?,
        lock_convert_slot(&parts[4])?,
        lock_convert_flags(&parts[5])?,
        lock_convert_hash(&parts[6], "spec hash")?,
        lock_convert_hash(&parts[7], "input hash")?,
        lock_convert_deps(&parts[8])?,
    )
}

/// Read one lockfile. Bad input raises an error of kind `Spec`.
pub fn read_lockfile<P: AsRef<Path>>(path: P) -> LockResult<Lockfile> {
    let path = path.as_ref();
    let top = lock_read_one(path)?;
    let forms = match top.as_list() {
        Some(forms) if !forms.is_empty() => forms,
        _ => return lock_fail(&top, "expected (lockfile ...)"),
    };
    match forms[0].as_symbol() {
        Some("lockfile") => read_lockfile_body(&forms[1..], &top),
        _ => lock_fail(&top, "expected (lockfile ...)"),
    }
}

fn read_lockfile_body(body: &[Sexp], top: &Sexp) -> LockResult<Lockfile> {
    lock_check_keys(body)?;
    let version_form = lock_need_field(body, "format-version", top)?;
    let pins_form = lock_need_field(body, "pins", top)?;
    read_lockfile_checked(version_form, pins_form)
}

fn read_lockfile_checked(version_form: &Sexp, pins_form: &Sexp) -> LockResult<Lockfile> {
    let version_arg = lock_one_arg(version_form, "format-version")?;
    match version_arg.to_datum() {
        Datum::Integer(2) => read_lockfile_pins(pins_form),
        other => lock_fail(
            version_arg,
            format!("unsupported format-version {}", other.to_racket()),
        ),
    }
}

fn read_lockfile_pins(pins_form: &Sexp) -> LockResult<Lockfile> {
    let items_form = lock_one_arg(pins_form, "pins")?;
    let items = match items_form.as_list() {
        Some(items) => items,
        None => return lock_fail(items_form, "pins must be a list"),
    };
    let mut entries = Vec::with_capacity(items.len());
    for item in items {
        entries.push(lock_read_entry(item)?);
    }
    entries.sort_by(lock_entry_cmp);
    Ok(Lockfile::new(entries))
}

/// Order entries by name and then slot, which gives stable, meaningful diffs.
pub fn lock_entry_cmp(a: &LockEntry, b: &LockEntry) -> Ordering {
    a.name.cmp(&b.name).then_with(|| a.slot.cmp(&b.slot))
}

pub fn lock_entry_lt(a: &LockEntry, b: &LockEntry) -> bool {
    lock_entry_cmp(a, b) == Ordering::Less
}

fn lock_entry_to_row(entry: &LockEntry) -> Vec<Datum> {
    vec![
        Datum::Symbol(entry.name.clone()),
        Datum::String(entry.version.to_string()),
        Datum::String(entry.commit.clone()),
        Datum::String(entry.url.clone()),
        Datum::Symbol(entry.slot.clone()),
        flags_to_datum(&entry.flags),
        Datum::String(entry.spec_hash.clone()),
        Datum::String(entry.input_hash.clone()),
        deps_to_datum(&entry.deps),
    ]
}

fn render_lockfile(entries: &[LockEntry]) -> String {
    let pins = entries.iter().map(lock_entry_to_row).collect::<Vec<_>>();
    let datum = Datum::List(vec![
        Datum::Symbol("lockfile".to_string()),
        Datum::List(vec![
            Datum::Symbol("format-version".to_string()),
            Datum::Integer(2),
        ]),
        Datum::List(vec![
            Datum::Symbol("pins".to_string()),
            Datum::List(pins.into_iter().map(Datum::List).collect()),
        ]),
    ]);
    let mut text = datum.to_racket();
    text.push('\n');
    text
}

/// Write a lockfile atomically, with entries sorted by name and slot.
pub fn write_lockfile<P: AsRef<Path>>(path: P, lockfile: &Lockfile) -> LockResult<()> {
    let path = path.as_ref();
    let mut sorted = lockfile.entries.clone();
    sorted.sort_by(lock_entry_cmp);
    step(
        "lock",
        &format!("the resolved set is pinned for {} package(s)", sorted.len()),
        "entries are sorted by name so two resolutions produce one file",
        &path_text(path),
    );
    atomic_write(path, render_lockfile(&sorted).as_bytes())
}

fn step(what: &str, message: &str, detail: &str, how: &str) {
    eprintln!("{what}: {message} -- {detail} [{how}]");
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn atomic_write(path: &Path, bytes: &[u8]) -> LockResult<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lockfile".to_string());

    for _ in 0..1000 {
        let counter = TEMP_COUNTER.fetch_add(1, AtomicOrdering::Relaxed);
        let temp: PathBuf = parent.join(format!(
            ".{}.tmp.{}.{}",
            file_name,
            std::process::id(),
            counter
        ));
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(mut file) => {
                let result = file
                    .write_all(bytes)
                    .and_then(|()| file.flush())
                    .and_then(|()| file.sync_all());
                drop(file);
                if let Err(error) = result {
                    let _ = fs::remove_file(&temp);
                    return Err(io_state_error(
                        "write-lockfile",
                        "cannot write lockfile",
                        error,
                    ));
                }
                match fs::rename(&temp, path) {
                    Ok(()) => return Ok(()),
                    Err(error) => {
                        let _ = fs::remove_file(&temp);
                        return Err(io_state_error(
                            "write-lockfile",
                            "cannot write lockfile",
                            error,
                        ));
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(io_state_error(
                    "write-lockfile",
                    "cannot write lockfile",
                    error,
                ));
            }
        }
    }
    Err(state_error(
        ErrorKind::Spec,
        "write-lockfile",
        "cannot create temporary lockfile",
    ))
}

/// Convert plain entry rows to a validated, sorted lockfile.
pub fn list_to_lock(rows: &[Vec<Datum>]) -> LockResult<Lockfile> {
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        if row.len() != 9 {
            return Err(
                state_error(ErrorKind::Spec, "list->lock", "entry must be 8 plain values")
                    .field("value", Datum::List(row.clone()).to_racket()),
            );
        }
        let name = match &row[0] {
            Datum::Symbol(name) if is_package_name(name) => name.clone(),
            other => {
                return Err(state_error(ErrorKind::Spec, "lock-entry", "bad package name")
                    .field("value", other.to_racket()));
            }
        };
        let version = string_to_version_checked(&row[1], row)?;
        let commit = match &row[2] {
            Datum::String(value) => value.clone(),
            other => {
                return Err(state_error(ErrorKind::Spec, "lock-entry", "not a commit id")
                    .field("value", other.to_racket()));
            }
        };
        let url = match &row[3] {
            Datum::String(value) => value.clone(),
            other => {
                return Err(state_error(ErrorKind::Spec, "lock-entry", "url must be nonempty")
                    .field("value", other.to_racket()));
            }
        };
        let slot = match &row[4] {
            Datum::Symbol(name) => name.clone(),
            other => {
                return Err(state_error(ErrorKind::Spec, "lock-entry", "bad slot name")
                    .field("value", other.to_racket()));
            }
        };
        let flags = match flags_from_datum(&row[5]) {
            Some(flags) => flags,
            None => {
                return Err(state_error(
                    ErrorKind::Spec,
                    "lock-entry",
                    "flags must be name.value",
                )
                .field("value", row[5].to_racket()));
            }
        };
        let spec_hash = match &row[6] {
            Datum::String(value) if !value.is_empty() => value.clone(),
            _ => {
                return Err(state_error(
                    ErrorKind::Spec,
                    "lock-entry",
                    "spec hash must be nonempty",
                )
                .field("value", row[6].to_racket()));
            }
        };
        let input_hash = match &row[7] {
            Datum::String(value) if !value.is_empty() => value.clone(),
            _ => {
                return Err(state_error(
                    ErrorKind::Spec,
                    "lock-entry",
                    "input hash must be nonempty",
                )
                .field("value", row[7].to_racket()));
            }
        };
        let deps = match deps_from_datum(&row[8]) {
            Some(deps) => deps,
            None => {
                return Err(state_error(
                    ErrorKind::Spec,
                    "lock-entry",
                    "deps must be strings",
                )
                .field("value", row[8].to_racket()));
            }
        };
        entries.push(LockEntry::new(
            name,
            version,
            commit,
            url,
            slot,
            flags,
            spec_hash,
            input_hash,
            deps,
        )?);
    }
    check_dup_pins(&entries)?;
    entries.sort_by(lock_entry_cmp);
    Ok(Lockfile::new(entries))
}

fn string_to_version_checked(value: &Datum, row: &[Datum]) -> LockResult<Version> {
    match value {
        Datum::String(text) => match Version::parse(text) {
            Some(version) => Ok(version),
            None => Err(state_error(ErrorKind::Spec, "list->lock", "not a version")
                .field("row", Datum::List(row.to_vec()).to_racket())),
        },
        _ => Err(
            state_error(ErrorKind::Spec, "list->lock", "version must be a string")
                .field("row", Datum::List(row.to_vec()).to_racket()),
        ),
    }
}

fn check_dup_pins(entries: &[LockEntry]) -> LockResult<()> {
    let mut seen: HashMap<(String, String), String> = HashMap::new();
    for entry in entries {
        let key = (entry.name.clone(), entry.slot.clone());
        match seen.get(&key) {
            None => {
                seen.insert(key, entry.commit.clone());
            }
            Some(previous) if previous == &entry.commit => {}
            Some(_) => {
                return Err(state_error(
                    ErrorKind::Config,
                    "list->lock",
                    "same slot pinned twice",
                )
                .field("package", &entry.name)
                .field("slot", &entry.slot));
            }
        }
    }
    Ok(())
}

/// Convert a lockfile back to plain entry rows in canonical sorted order.
pub fn lock_to_list(lockfile: &Lockfile) -> Vec<Vec<Datum>> {
    let mut entries = lockfile.entries.clone();
    entries.sort_by(lock_entry_cmp);
    entries.iter().map(lock_entry_to_row).collect()
}

/// One build step, as carried by a derived package plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildStep {
    pub name: String,
    pub args: Vec<String>,
}

impl BuildStep {
    pub fn new(name: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            name: name.into(),
            args,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn args(&self) -> &[String] {
        &self.args
    }
}

/// Install forms attached to a package plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallSpec {
    pub forms: Vec<Datum>,
}

impl InstallSpec {
    pub fn new(forms: Vec<Datum>) -> Self {
        Self { forms }
    }
}

/// The plan fields the lockfile row needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackagePlan {
    pub name: String,
    pub version: Version,
    pub commit: String,
    pub slot: String,
    pub flags: Flags,
    pub steps: Vec<BuildStep>,
    pub install: InstallSpec,
    pub input_hash: String,
    pub deps: Vec<String>,
}

impl PackagePlan {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> &Version {
        &self.version
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }

    pub fn slot(&self) -> &str {
        &self.slot
    }

    pub fn flags(&self) -> &Flags {
        &self.flags
    }

    pub fn steps(&self) -> &[BuildStep] {
        &self.steps
    }

    pub fn install(&self) -> &InstallSpec {
        &self.install
    }

    pub fn input_hash(&self) -> &str {
        &self.input_hash
    }

    pub fn deps(&self) -> &[String] {
        &self.deps
    }
}

pub fn install_spec_forms(install: &InstallSpec) -> &[Datum] {
    &install.forms
}

/// The lock row for one derived plan. The URL travels beside the plan
/// because plans carry pins, not locations.
pub fn plan_to_lock_entry(plan: &PackagePlan, url: &str) -> Vec<Datum> {
    vec![
        Datum::Symbol(plan.name.clone()),
        Datum::String(plan.version.to_string()),
        Datum::String(plan.commit.clone()),
        Datum::String(url.to_string()),
        Datum::Symbol(plan.slot.clone()),
        flags_to_datum(&plan.flags),
        Datum::String(spec_build_install_hash(
            &plan.steps,
            install_spec_forms(&plan.install),
        )),
        Datum::String(plan.input_hash.clone()),
        deps_to_datum(&plan.deps),
    ]
}

/// SHA-1 over the stable rendering of the build steps and install forms.
pub fn spec_build_install_hash(steps: &[BuildStep], forms: &[Datum]) -> String {
    let steps_datum = Datum::List(
        steps
            .iter()
            .map(|step| {
                Datum::List(vec![
                    Datum::Symbol(step.name.clone()),
                    Datum::List(step.args.iter().cloned().map(Datum::String).collect()),
                ])
            })
            .collect(),
    );
    let forms_datum = Datum::List(forms.to_vec());
    let whole = Datum::List(vec![steps_datum, forms_datum]);
    bytes_to_hex_string(&sha1_bytes(whole.to_racket().as_bytes()))
}

fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xefcd_ab89;
    let mut h2: u32 = 0x98ba_dcfe;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xc3d2_e1f0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (index, word) in chunk.chunks_exact(4).take(16).enumerate() {
            w[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..80 {
            w[index] = (w[index - 3] ^ w[index - 8] ^ w[index - 14] ^ w[index - 16])
                .rotate_left(1);
        }

        let mut a = h0;
        let mut b = h1;
        let mut c = h2;
        let mut d = h3;
        let mut e = h4;

        for (index, word) in w.iter().enumerate() {
            let (f, k) = if index < 20 {
                ((b & c) | ((!b) & d), 0x5a82_7999)
            } else if index < 40 {
                (b ^ c ^ d, 0x6ed9_eba1)
            } else if index < 60 {
                ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc)
            } else {
                (b ^ c ^ d, 0xca62_c1d6)
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut digest = [0u8; 20];
    for (index, word) in [h0, h1, h2, h3, h4].iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

pub fn bytes_to_hex_string(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Validate a package name symbol.
pub fn is_package_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// Validate a version-stream slot name.
pub fn is_slot_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// A full commit id is forty hexadecimal digits.
pub fn is_git_id(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_symbol_text(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(is_delimiter)
}

/// Accept only ordinary remote git URLs. Local paths and transport-helper
/// URLs such as ext:: are rejected.
pub fn check_source_url(url: &str) -> Result<(), String> {
    if url.is_empty() {
        return Err("empty URL".to_string());
    }
    if url.contains("::") {
        return Err("transport helper URLs are not allowed".to_string());
    }
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL contains whitespace or control characters".to_string());
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("not an absolute URL".to_string());
    };
    match scheme.to_ascii_lowercase().as_str() {
        "https" | "http" | "ssh" | "git" => {}
        other => return Err(format!("unsupported URL scheme '{other}'")),
    }
    if rest.is_empty() {
        return Err("missing host".to_string());
    }
    Ok(())
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = match error.kind {
            ErrorKind::Spec => StateKind::Spec,
            ErrorKind::Config => StateKind::Config,
        };
        let message = error.to_string();
        ExnFailState::new(message, kind, error.fields.clone(), error.hint.clone(), None)
    }
}
