//! Generations as data: their names (`profile-NNN`), numbers, listing,
//! provenance, and the owner names read off their links, plus
//! [`build_generation`], which writes one generation directory of absolute
//! symlinks and its ledger (G-04). It flips nothing; the profile actions live
//! in the profile-flip module.

use std::collections::HashSet;
use std::error::Error as StdError;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::symlink;
use std::path::{Component, Path, PathBuf};

/// The kind of failure a [`StateError`] describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Activate,
    Config,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::Activate => f.write_str("activate"),
            ErrorKind::Config => f.write_str("config"),
        }
    }
}

/// An error with a stable kind, a context, a message and optional fields,
/// carrying the underlying I/O error when there is one.
#[derive(Debug)]
pub struct StateError {
    pub kind: ErrorKind,
    pub context: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub cause: Option<Box<dyn StdError + Send + Sync>>,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error in {}: {}", self.kind, self.context, self.message)?;
        if !self.fields.is_empty() {
            f.write_str(" (")?;
            for (index, (key, value)) in self.fields.iter().enumerate() {
                if index > 0 {
                    f.write_str(", ")?;
                }
                write!(f, "{key}={value}")?;
            }
            f.write_str(")")?;
        }
        Ok(())
    }
}

impl StdError for StateError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match &self.cause {
            Some(cause) => Some(cause.as_ref()),
            None => None,
        }
    }
}

/// Builds a [`StateError`], keeping the original I/O failure as its cause.
pub fn raise_state_error(
    kind: ErrorKind,
    context: &'static str,
    message: impl Into<String>,
    fields: Vec<(String, String)>,
    cause: Option<io::Error>,
) -> StateError {
    StateError {
        kind,
        context,
        message: message.into(),
        fields,
        cause: cause.map(|error| Box::new(error) as Box<dyn StdError + Send + Sync>),
    }
}

/// A package's link inside a generation: who owns it, where it points, and
/// its path relative to the generation directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub owner: String,
    pub target: PathBuf,
    pub rel: PathBuf,
}

/// The four-element provenance record of a generation.
pub type Provenance = Vec<Sexp>;

/// Formats a generation number as `profile-001`, padded to three digits and
/// sortable as text.
pub fn gen_dir_name(n: i64) -> String {
    format!("profile-{:0>3}", n)
}

/// Returns one past the highest generation number under `profile_root`.
pub fn next_gen_number(profile_root: &Path) -> io::Result<i64> {
    let mut highest: Option<i64> = None;
    for (generation, _) in profile_generations(profile_root)? {
        let Some(name) = generation.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(number) = name.strip_prefix("profile-").and_then(|digits| digits.parse::<i64>().ok())
        else {
            continue;
        };
        highest = Some(match highest {
            Some(current) => current.max(number),
            None => number,
        });
    }
    Ok(match highest {
        Some(highest) => highest + 1,
        None => 1,
    })
}

/// Lists the existing generations under `profile_root`, oldest first, with
/// their provenance when they have one.
pub fn profile_generations(
    profile_root: &Path,
) -> io::Result<Vec<(PathBuf, Option<Provenance>)>> {
    if !profile_root.is_dir() {
        return Ok(Vec::new());
    }
    let mut generations = Vec::new();
    for entry in fs::read_dir(profile_root)? {
        let entry = entry?;
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if !is_generation_name(name) {
            continue;
        }
        let generation = profile_root.join(name);
        let provenance = generation_provenance(&generation);
        generations.push((generation, provenance));
    }
    generations.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(generations)
}

/// Reads a generation's provenance record. A missing or unreadable file, or
/// a datum that is not `(provenance <four-element list>)`, is reported as
/// `None`: a generation without provenance predates it, and that is absence,
/// not an error.
pub fn generation_provenance(generation_dir: &Path) -> Option<Provenance> {
    let bytes = fs::read(generation_dir.join("provenance.rktd")).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let datum = DatumReader::new(&text).read().ok()?;
    match pair_car(&datum)? {
        Sexp::Symbol(name) if name == "provenance" => {}
        _ => return None,
    }
    let rest = pair_cdr(&datum)?;
    let record = pair_car(rest)?;
    let elements = proper_list(record)?;
    if elements.len() != 4 {
        return None;
    }
    Some(elements.into_iter().cloned().collect())
}

/// Writes one generation directory: the standard subdirectories, an
/// absolute symlink for each owned path, and the ledger the generation was
/// built from. One file, one entry per owned path, so an owner query answers
/// from the record instead of re-walking the tree.
pub fn build_generation(triples: &[Entry], generation_dir: &Path) -> Result<(), StateError> {
    let outcome: io::Result<()> = (|| {
        for directory in ["bin", "lib", "include", "share", "libexec", "man"] {
            fs::create_dir_all(generation_dir.join(directory))?;
        }
        let mut done: HashSet<PathBuf> = HashSet::new();
        for entry in triples {
            if !done.insert(entry.rel.clone()) {
                continue;
            }
            let link = generation_dir.join(&entry.rel);
            let parent = link
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(generation_dir);
            fs::create_dir_all(parent)?;
            symlink(&entry.target, &link)?;
        }
        let ledger = ledger_datum(triples);
        let file = fs::File::create(generation_dir.join("ledger.rktd"))?;
        let mut writer = io::BufWriter::new(file);
        write_datum(&mut writer, &ledger)?;
        writer.flush()?;
        Ok(())
    })();

    outcome.map_err(|error| {
        raise_state_error(
            ErrorKind::Activate,
            "profile-activate",
            "cannot build generation",
            vec![("dir".to_string(), generation_dir.to_string_lossy().into_owned())],
            Some(error),
        )
    })
}

/// Returns where the `profile` link points today.
pub fn current_generation(profile_root: &Path) -> Result<PathBuf, StateError> {
    let link = profile_root.join("profile");
    if !link_exists(&link) {
        return Err(raise_state_error(
            ErrorKind::Config,
            "profile-remove",
            "no active generation",
            Vec::new(),
            None,
        ));
    }
    resolve_path(&link).map_err(|error| {
        raise_state_error(
            ErrorKind::Config,
            "profile-remove",
            "cannot resolve the active generation",
            vec![("link".to_string(), link.to_string_lossy().into_owned())],
            Some(error),
        )
    })
}

/// Returns the package names owning links in a generation. Only store-layout
/// targets name anything; anything else names nothing, and the remove guard
/// stays loud about it.
pub fn generation_owner_names(generation_dir: &Path) -> io::Result<Vec<String>> {
    let mut names = HashSet::new();
    walk_owner_names(generation_dir, &mut names)?;
    let mut names: Vec<String> = names.into_iter().collect();
    names.sort();
    Ok(names)
}

fn walk_owner_names(dir: &Path, names: &mut HashSet<String>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let full = dir.join(entry.file_name());
        if link_exists(&full) {
            if let Ok(target) = resolve_path(&full) {
                let target = target.to_string_lossy();
                if let Some(name) = store_package_name(&target) {
                    names.insert(name);
                }
            }
        } else if full.is_dir() {
            walk_owner_names(&full, names)?;
        }
    }
    Ok(())
}

fn store_package_name(target: &str) -> Option<String> {
    const MARK: &str = "/store/";
    let start = target.find(MARK)? + MARK.len();
    let rest = &target[start..];
    let end = rest.find('/')?;
    if end == 0 {
        None
    } else {
        Some(rest[..end].to_string())
    }
}

fn is_generation_name(name: &str) -> bool {
    name.strip_prefix("profile-")
        .map(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or(false)
}

fn link_exists(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
}

/// Makes `path` absolute, removes `.` and `..`, and expands every symbolic
/// link it meets. Unlike canonicalization it does not require the target to
/// exist.
fn resolve_path(path: &Path) -> io::Result<PathBuf> {
    resolve_path_depth(path, 0)
}

fn resolve_path_depth(path: &Path, depth: usize) -> io::Result<PathBuf> {
    if depth > 40 {
        return Err(io::Error::new(
            io::ErrorKind::Other,
            "too many levels of symbolic links",
        ));
    }
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut result = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => result.push(prefix.as_os_str()),
            Component::RootDir => result.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            Component::Normal(name) => {
                let candidate = result.join(name);
                let is_link = fs::symlink_metadata(&candidate)
                    .map(|metadata| metadata.file_type().is_symlink())
                    .unwrap_or(false);
                if is_link {
                    let target = fs::read_link(&candidate)?;
                    let target = if target.is_absolute() {
                        target
                    } else {
                        result.join(target)
                    };
                    result = resolve_path_depth(&target, depth + 1)?;
                } else {
                    result.push(name);
                }
            }
        }
    }
    Ok(result)
}

fn ledger_datum(triples: &[Entry]) -> Sexp {
    let entries = triples
        .iter()
        .map(|entry| {
            list(vec![
                Sexp::String(entry.owner.clone()),
                Sexp::String(entry.target.to_string_lossy().into_owned()),
                Sexp::String(entry.rel.to_string_lossy().into_owned()),
            ])
        })
        .collect();
    Sexp::Pair(
        Box::new(Sexp::Symbol("ledger".to_string())),
        Box::new(list(entries)),
    )
}

/// A datum read from or written to a generation record file.
#[derive(Clone, Debug, PartialEq)]
pub enum Sexp {
    Nil,
    Pair(Box<Sexp>, Box<Sexp>),
    Symbol(String),
    String(String),
    Integer(i64),
    Bool(bool),
    Char(char),
    Vector(Vec<Sexp>),
}

fn list(items: Vec<Sexp>) -> Sexp {
    items
        .into_iter()
        .rev()
        .fold(Sexp::Nil, |tail, item| Sexp::Pair(Box::new(item), Box::new(tail)))
}

fn pair_car(datum: &Sexp) -> Option<&Sexp> {
    match datum {
        Sexp::Pair(car, _) => Some(car),
        _ => None,
    }
}

fn pair_cdr(datum: &Sexp) -> Option<&Sexp> {
    match datum {
        Sexp::Pair(_, cdr) => Some(cdr),
        _ => None,
    }
}

fn proper_list(datum: &Sexp) -> Option<Vec<&Sexp>> {
    let mut items = Vec::new();
    let mut current = datum;
    loop {
        match current {
            Sexp::Nil => return Some(items),
            Sexp::Pair(car, cdr) => {
                items.push(car.as_ref());
                current = cdr.as_ref();
            }
            _ => return None,
        }
    }
}

fn unexpected_eof() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "unexpected end of datum")
}

fn is_token_delimiter(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | '"' | ';' | '\'' | '`' | ','
        )
}

struct DatumReader {
    chars: Vec<char>,
    pos: usize,
}

impl DatumReader {
    fn new(input: &str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn starts_with(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(offset, c)| self.peek_at(offset) == Some(c))
    }

    fn skip_ignored(&mut self) -> io::Result<()> {
        loop {
            while self.peek().map_or(false, |c| c.is_whitespace()) {
                self.next();
            }
            if self.starts_with(";") {
                while let Some(c) = self.next() {
                    if c == '\n' {
                        break;
                    }
                }
            } else if self.starts_with("#|") {
                self.pos += 2;
                self.skip_block_comment()?;
            } else if self.starts_with("#;") {
                self.pos += 2;
                self.read()?;
            } else {
                return Ok(());
            }
        }
    }

    fn skip_block_comment(&mut self) -> io::Result<()> {
        let mut depth = 1usize;
        while depth > 0 {
            if self.starts_with("#|") {
                self.pos += 2;
                depth += 1;
            } else if self.starts_with("|#") {
                self.pos += 2;
                depth -= 1;
            } else if self.next().is_none() {
                return Err(unexpected_eof());
            }
        }
        Ok(())
    }

    fn read(&mut self) -> io::Result<Sexp> {
        self.skip_ignored()?;
        let c = self.next().ok_or_else(unexpected_eof)?;
        match c {
            '(' => self.read_list(')'),
            '[' => self.read_list(']'),
            '{' => self.read_list('}'),
            ')' | ']' | '}' => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unexpected `{c}`"),
            )),
            '"' => self.read_string(),
            '\'' => self.read_quoted("quote"),
            '`' => self.read_quoted("quasiquote"),
            ',' => {
                if self.peek() == Some('@') {
                    self.next();
                    self.read_quoted("unquote-splicing")
                } else {
                    self.read_quoted("unquote")
                }
            }
            '#' => self.read_hash(),
            '|' => self.read_bar_symbol(),
            _ => {
                let mut token = String::new();
                token.push(c);
                while let Some(next) = self.peek() {
                    if is_token_delimiter(next) {
                        break;
                    }
                    token.push(next);
                    self.next();
                }
                Ok(token_to_sexp(token))
            }
        }
    }

    fn read_quoted(&mut self, name: &str) -> io::Result<Sexp> {
        let datum = self.read()?;
        Ok(list(vec![Sexp::Symbol(name.to_string()), datum]))
    }

    fn read_list(&mut self, close: char) -> io::Result<Sexp> {
        let (items, tail) = self.read_sequence(close)?;
        Ok(match tail {
            None => list(items),
            Some(tail) => items
                .into_iter()
                .rev()
                .fold(tail, |tail, item| Sexp::Pair(Box::new(item), Box::new(tail))),
        })
    }

    fn read_sequence(&mut self, close: char) -> io::Result<(Vec<Sexp>, Option<Sexp>)> {
        let mut items = Vec::new();
        loop {
            self.skip_ignored()?;
            match self.peek() {
                None => return Err(unexpected_eof()),
                Some(c) if c == close => {
                    self.next();
                    return Ok((items, None));
                }
                Some('.') if self.dot_is_tail(close) => {
                    self.next();
                    let tail = self.read()?;
                    self.skip_ignored()?;
                    match self.next() {
                        Some(c) if c == close => return Ok((items, Some(tail))),
                        _ => {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "expected a closing delimiter after a dotted tail",
                            ))
                        }
                    }
                }
                _ => items.push(self.read()?),
            }
        }
    }

    fn dot_is_tail(&self, close: char) -> bool {
        if self.peek() != Some('.') {
            return false;
        }
        match self.peek_at(1) {
            None => true,
            Some(c) => {
                c.is_whitespace() || c == close || matches!(c, ')' | ']' | '}')
            }
        }
    }

    fn read_string(&mut self) -> io::Result<Sexp> {
        let mut out = String::new();
        loop {
            let c = self.next().ok_or_else(unexpected_eof)?;
            match c {
                '"' => return Ok(Sexp::String(out)),
                '\\' => {
                    let escaped = self.next().ok_or_else(unexpected_eof)?;
                    match escaped {
                        'a' => out.push('\x07'),
                        'b' => out.push('\x08'),
                        't' => out.push('\t'),
                        'n' => out.push('\n'),
                        'v' => out.push('\x0b'),
                        'f' => out.push('\x0c'),
                        'r' => out.push('\r'),
                        'e' => out.push('\x1b'),
                        '0' => out.push('\0'),
                        '"' | '\\' | '\'' => out.push(escaped),
                        '\n' => {}
                        'x' => {
                            let code = self.read_hex(None)?;
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        'u' => {
                            let code = self.read_hex(Some(4))?;
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        'U' => {
                            let code = self.read_hex(Some(8))?;
                            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        other => out.push(other),
                    }
                }
                other => out.push(other),
            }
        }
    }

    fn read_hex(&mut self, max: Option<usize>) -> io::Result<u32> {
        let mut value = 0u32;
        let mut count = 0usize;
        while let Some(c) = self.peek() {
            if max.map_or(false, |limit| count >= limit) {
                break;
            }
            match c.to_digit(16) {
                Some(digit) => {
                    value = value.saturating_mul(16).saturating_add(digit);
                    self.next();
                    count += 1;
                }
                None => break,
            }
        }
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected hexadecimal digits",
            ));
        }
        Ok(value)
    }

    fn read_bar_symbol(&mut self) -> io::Result<Sexp> {
        let mut out = String::new();
        loop {
            let c = self.next().ok_or_else(unexpected_eof)?;
            match c {
                '|' => return Ok(Sexp::Symbol(out)),
                '\\' => {
                    let escaped = self.next().ok_or_else(unexpected_eof)?;
                    out.push(escaped);
                }
                other => out.push(other),
            }
        }
    }

    fn read_hash(&mut self) -> io::Result<Sexp> {
        match self.peek() {
            Some('t') => {
                self.next();
                Ok(Sexp::Bool(true))
            }
            Some('f') => {
                self.next();
                Ok(Sexp::Bool(false))
            }
            Some('\\') => {
                self.next();
                self.read_char_literal()
            }
            Some('(') => {
                self.next();
                let (items, tail) = self.read_sequence(')')?;
                if tail.is_some() {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "a vector cannot have a dotted tail",
                    ));
                }
                Ok(Sexp::Vector(items))
            }
            Some('|') => {
                self.next();
                self.skip_block_comment()?;
                self.read()
            }
            Some(';') => {
                self.next();
                self.read()?;
                self.read()
            }
            Some('\'') => {
                self.next();
                let datum = self.read()?;
                Ok(list(vec![Sexp::Symbol("syntax".to_string()), datum]))
            }
            Some('`') => {
                self.next();
                let datum = self.read()?;
                Ok(list(vec![Sexp::Symbol("quasisyntax".to_string()), datum]))
            }
            Some(',') => {
                self.next();
                let name = if self.peek() == Some('@') {
                    self.next();
                    "unsyntax-splicing"
                } else {
                    "unsyntax"
                };
                let datum = self.read()?;
                Ok(list(vec![Sexp::Symbol(name.to_string()), datum]))
            }
            _ => {
                let mut token = String::from("#");
                while let Some(c) = self.peek() {
                    if is_token_delimiter(c) {
                        break;
                    }
                    token.push(c);
                    self.next();
                }
                Ok(Sexp::Symbol(token))
            }
        }
    }

    fn read_char_literal(&mut self) -> io::Result<Sexp> {
        let c = self.next().ok_or_else(unexpected_eof)?;
        if !c.is_alphabetic() {
            return Ok(Sexp::Char(c));
        }
        let mut token = String::new();
        token.push(c);
        while let Some(next) = self.peek() {
            if is_token_delimiter(next) {
                break;
            }
            token.push(next);
            self.next();
        }
        let value = match token.as_str() {
            "space" => ' ',
            "newline" | "linefeed" => '\n',
            "tab" => '\t',
            "return" => '\r',
            "nul" | "null" => '\0',
            "backspace" => '\x08',
            "escape" => '\x1b',
            "delete" | "rubout" => '\x7f',
            _ => {
                if token.chars().count() == 1 {
                    token.chars().next().unwrap()
                } else if let Some(hex) = token.strip_prefix('u') {
                    u32::from_str_radix(hex, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .unwrap_or('\u{fffd}')
                } else {
                    token.chars().next().unwrap()
                }
            }
        };
        Ok(Sexp::Char(value))
    }
}

fn token_to_sexp(token: String) -> Sexp {
    match token.parse::<i64>() {
        Ok(number) => Sexp::Integer(number),
        Err(_) => Sexp::Symbol(token),
    }
}

fn write_datum<W: Write>(out: &mut W, datum: &Sexp) -> io::Result<()> {
    match datum {
        Sexp::Nil => out.write_all(b"()"),
        Sexp::Pair(_, _) => {
            out.write_all(b"(")?;
            let mut first = true;
            let mut current = datum;
            loop {
                match current {
                    Sexp::Pair(car, cdr) => {
                        if !first {
                            out.write_all(b" ")?;
                        }
                        write_datum(out, car)?;
                        first = false;
                        current = cdr;
                    }
                    Sexp::Nil => break,
                    other => {
                        out.write_all(b" . ")?;
                        write_datum(out, other)?;
                        break;
                    }
                }
            }
            out.write_all(b")")
        }
        Sexp::Symbol(name) => write_symbol(out, name),
        Sexp::String(text) => write_string(out, text),
        Sexp::Integer(number) => write!(out, "{number}"),
        Sexp::Bool(true) => out.write_all(b"#t"),
        Sexp::Bool(false) => out.write_all(b"#f"),
        Sexp::Char(c) => write_char(out, *c),
        Sexp::Vector(items) => {
            out.write_all(b"#(")?;
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.write_all(b" ")?;
                }
                write_datum(out, item)?;
            }
            out.write_all(b")")
        }
    }
}

fn is_simple_symbol(name: &str) -> bool {
    if name.is_empty() || name == "." {
        return false;
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    if first.is_ascii_digit() || first == '#' {
        return false;
    }
    if matches!(first, '+' | '-' | '.')
        && chars.clone().next().map_or(false, |c| c.is_ascii_digit())
    {
        return false;
    }
    name.chars()
        .all(|c| !is_token_delimiter(c) && !c.is_whitespace() && c != '|' && c != '\\')
}

fn write_symbol<W: Write>(out: &mut W, name: &str) -> io::Result<()> {
    if is_simple_symbol(name) {
        out.write_all(name.as_bytes())
    } else {
        out.write_all(b"|")?;
        for c in name.chars() {
            if c == '|' || c == '\\' {
                out.write_all(b"\\")?;
            }
            write!(out, "{c}")?;
        }
        out.write_all(b"|")
    }
}

fn write_string<W: Write>(out: &mut W, text: &str) -> io::Result<()> {
    out.write_all(b"\"")?;
    for c in text.chars() {
        match c {
            '"' => out.write_all(b"\\\"")?,
            '\\' => out.write_all(b"\\\\")?,
            '\n' => out.write_all(b"\\n")?,
            '\r' => out.write_all(b"\\r")?,
            '\t' => out.write_all(b"\\t")?,
            c if c.is_control() => write!(out, "\\u{:04x}", c as u32)?,
            c => write!(out, "{c}")?,
        }
    }
    out.write_all(b"\"")
}

fn write_char<W: Write>(out: &mut W, c: char) -> io::Result<()> {
    out.write_all(b"#\\")?;
    match c {
        ' ' => out.write_all(b"space"),
        '\n' => out.write_all(b"newline"),
        '\t' => out.write_all(b"tab"),
        '\r' => out.write_all(b"return"),
        '\0' => out.write_all(b"nul"),
        c if c.is_control() => write!(out, "u{:04x}", c as u32),
        c => write!(out, "{c}"),
    }
}
