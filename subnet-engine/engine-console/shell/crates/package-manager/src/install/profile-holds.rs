//! profile-holds -- holds: profile/holds.rktd pins (name slot)
//! pairs so updates leave pinned packages alone. An absent file reads
//! as none held; a torn read refuses with kind `config` rather than
//! guessing; writes are idempotent and never lose other pins.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The holds surface; contracts stay on the facade.
///
/// `read_holds`, `profile_hold`, `profile_unhold` and `profile_held`
/// are the exported functions of this module.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
    Io,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::Config => f.write_str("config"),
            ErrorKind::Io => f.write_str("io"),
        }
    }
}

#[derive(Debug)]
pub struct HoldsError {
    pub kind: ErrorKind,
    pub procedure: &'static str,
    pub message: String,
    pub fields: Vec<(&'static str, String)>,
}

impl HoldsError {
    fn state(
        kind: ErrorKind,
        procedure: &'static str,
        message: &str,
        fields: Vec<(&'static str, String)>,
    ) -> Self {
        HoldsError {
            kind,
            procedure,
            message: message.to_string(),
            fields,
        }
    }

    fn io(procedure: &'static str, err: io::Error) -> Self {
        HoldsError {
            kind: ErrorKind::Io,
            procedure,
            message: err.to_string(),
            fields: Vec::new(),
        }
    }
}

impl fmt::Display for HoldsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error in {}", self.kind, self.procedure)?;
        if !self.message.is_empty() {
            write!(f, ": {}", self.message)?;
        }
        if !self.fields.is_empty() {
            let fields: Vec<String> = self
                .fields
                .iter()
                .map(|(key, value)| format!("{} = {}", key, value))
                .collect();
            write!(f, " ({})", fields.join(", "))?;
        }
        Ok(())
    }
}

impl std::error::Error for HoldsError {}

/// path -> path, the holds file (absent reads as none held)
fn holds_file(profile_root: &Path) -> PathBuf {
    profile_root.join("holds.rktd")
}

/// string string -> void, pins name real non-empty identities
fn check_hold_identity(name: &str, slot: &str) -> Result<(), HoldsError> {
    if name.is_empty() || slot.is_empty() {
        return Err(HoldsError::state(
            ErrorKind::Config,
            "profile-hold",
            "bad hold identity",
            vec![("name", name.to_string()), ("slot", slot.to_string())],
        ));
    }
    Ok(())
}

/// path -> list, (name slot) pairs; torn reads refuse
pub fn read_holds(profile_root: &Path) -> Result<Vec<(String, String)>, HoldsError> {
    let f = holds_file(profile_root);
    if !f.exists() {
        return Ok(Vec::new());
    }
    let datum = read_holds_file(&f)?;
    if holds_datum(&datum) {
        Ok(datum_pairs(&datum))
    } else {
        Err(raise_holds_bad(&f))
    }
}

/// path -> datum, one file read; failures become kind `config`
fn read_holds_file(f: &Path) -> Result<Datum, HoldsError> {
    let source = fs::read(f).map_err(|_| raise_holds_bad(f))?;
    parse_datum(&source)
        .map_err(|_| raise_holds_bad(f))?
        .ok_or_else(|| raise_holds_bad(f))
}

/// path -> error, kind `config` naming the file
fn raise_holds_bad(f: &Path) -> HoldsError {
    HoldsError::state(
        ErrorKind::Config,
        "profile-hold",
        "bad holds file",
        vec![("file", f.display().to_string())],
    )
}

/// any -> boolean, list of two-string lists
fn holds_datum(datum: &Datum) -> bool {
    match datum {
        Datum::List(items) => items.iter().all(holds_pair),
        _ => false,
    }
}

/// any -> boolean, one two-string list
fn holds_pair(h: &Datum) -> bool {
    match h {
        Datum::List(items) => matches!(items.as_slice(), [Datum::Str(_), Datum::Str(_)]),
        _ => false,
    }
}

/// path list -> void
fn write_holds(profile_root: &Path, holds: &[(String, String)]) -> Result<(), HoldsError> {
    fs::create_dir_all(profile_root).map_err(|e| HoldsError::io("write-holds", e))?;
    let mut text = String::from("(");
    for (i, (name, slot)) in holds.iter().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        text.push('(');
        write_string(&mut text, name);
        text.push(' ');
        write_string(&mut text, slot);
        text.push(')');
    }
    text.push(')');
    fs::write(holds_file(profile_root), text).map_err(|e| HoldsError::io("write-holds", e))
}

/// string string string -> void, pin a slot (idempotent)
pub fn profile_hold(profile_root: &Path, name: &str, slot: &str) -> Result<(), HoldsError> {
    check_hold_identity(name, slot)?;
    let mut holds = read_holds(profile_root)?;
    let pair = (name.to_string(), slot.to_string());
    if !holds.contains(&pair) {
        holds.push(pair);
        write_holds(profile_root, &holds)?;
    }
    Ok(())
}

/// string string string -> void, release a pin (idempotent)
pub fn profile_unhold(profile_root: &Path, name: &str, slot: &str) -> Result<(), HoldsError> {
    check_hold_identity(name, slot)?;
    let holds = read_holds(profile_root)?;
    let pair = (name.to_string(), slot.to_string());
    let total = holds.len();
    let kept: Vec<(String, String)> = holds.into_iter().filter(|h| h != &pair).collect();
    if kept.len() != total {
        write_holds(profile_root, &kept)?;
    }
    Ok(())
}

/// path string string -> boolean, is the slot pinned
pub fn profile_held(profile_root: &Path, name: &str, slot: &str) -> Result<bool, HoldsError> {
    let pair = (name.to_string(), slot.to_string());
    Ok(read_holds(profile_root)?.contains(&pair))
}

// ---------------------------------------------------------------------------
// datum reading and writing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Datum {
    List(Vec<Datum>),
    Str(String),
    Atom,
}

fn datum_pairs(datum: &Datum) -> Vec<(String, String)> {
    match datum {
        Datum::List(items) => items
            .iter()
            .filter_map(|h| match h {
                Datum::List(pair) => match pair.as_slice() {
                    [Datum::Str(name), Datum::Str(slot)] => Some((name.clone(), slot.clone())),
                    _ => None,
                },
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_datum(source: &[u8]) -> Result<Option<Datum>, ()> {
    let mut reader = Reader::new(source);
    reader.skip_ws();
    if reader.peek().is_none() {
        return Ok(None);
    }
    reader.datum().map(Some)
}

struct Reader<'a> {
    source: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(source: &'a [u8]) -> Self {
        Reader { source, pos: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.source.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        loop {
            match self.peek() {
                Some(b) if b.is_ascii_whitespace() => self.pos += 1,
                Some(b';') => {
                    while let Some(b) = self.peek() {
                        self.pos += 1;
                        if b == b'\n' {
                            break;
                        }
                    }
                }
                _ => break,
            }
        }
    }

    fn datum(&mut self) -> Result<Datum, ()> {
        self.skip_ws();
        match self.peek() {
            None => Err(()),
            Some(b'(' | b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_ws();
                    match self.peek() {
                        Some(b')' | b']') => {
                            self.pos += 1;
                            return Ok(Datum::List(items));
                        }
                        None => return Err(()),
                        _ => items.push(self.datum()?),
                    }
                }
            }
            Some(b')' | b']') => Err(()),
            Some(b'"') => self.string(),
            Some(b'\'' | b'`' | b',') => {
                let quote = self.peek();
                self.pos += 1;
                if quote == Some(b',') && self.peek() == Some(b'@') {
                    self.pos += 1;
                }
                let inner = self.datum()?;
                Ok(Datum::List(vec![Datum::Atom, inner]))
            }
            Some(_) => {
                self.atom();
                Ok(Datum::Atom)
            }
        }
    }

    fn atom(&mut self) {
        while let Some(b) = self.peek() {
            if b.is_ascii_whitespace()
                || matches!(
                    b,
                    b'(' | b')' | b'[' | b']' | b'"' | b';' | b'\'' | b'`' | b','
                )
            {
                break;
            }
            self.pos += 1;
        }
    }

    fn string(&mut self) -> Result<Datum, ()> {
        self.pos += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let b = *self.source.get(self.pos).ok_or(())?;
            self.pos += 1;
            match b {
                b'"' => return String::from_utf8(out).map(Datum::Str).map_err(|_| ()),
                b'\\' => {
                    let escape = *self.source.get(self.pos).ok_or(())?;
                    self.pos += 1;
                    match escape {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'a' => out.push(0x07),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0c),
                        b'v' => out.push(0x0b),
                        b'e' => out.push(0x1b),
                        b'0' => out.push(0),
                        b'x' => {
                            let mut value = 0u32;
                            for _ in 0..2 {
                                match self.peek().and_then(|c| (c as char).to_digit(16)) {
                                    Some(d) => {
                                        value = value * 16 + d;
                                        self.pos += 1;
                                    }
                                    None => break,
                                }
                            }
                            push_char(&mut out, char::from_u32(value).ok_or(())?);
                        }
                        b'u' => {
                            let mut value = 0u32;
                            for _ in 0..4 {
                                let d = self
                                    .peek()
                                    .and_then(|c| (c as char).to_digit(16))
                                    .ok_or(())?;
                                value = value * 16 + d;
                                self.pos += 1;
                            }
                            push_char(&mut out, char::from_u32(value).ok_or(())?);
                        }
                        b'\n' => {}
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
    }
}

fn push_char(out: &mut Vec<u8>, c: char) {
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}
