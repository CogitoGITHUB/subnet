//! Reading and validating `.rktd` spec files.
//!
//! No parser generator runs at validation time: a hand-written, table-driven
//! validator walks the read syntax so every error carries file:line:column.
//!
//! [`read_spec_file`] is the entry point and the facade. It reads every field
//! in order and hands each one to the parser that owns it. It also owns the
//! fields nobody else wanted -- format-version, extends, slot, flags, variants,
//! whens -- because those are read straight into the [`Spec`] struct.
//!
//! The public promise is [`read_spec_file`], [`valid_build_step_p`] and
//! [`step_required_keys`].

use std::fmt;
use std::path::Path;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Errors

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The declaration is malformed or does not follow the spec vocabulary.
    Spec,
    /// The declaration could not be read.
    Io,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::Spec => f.write_str("spec"),
            ErrorKind::Io => f.write_str("io"),
        }
    }
}

/// The located failure every refusal carries: what went wrong, where, and the
/// extra fields the renderer writes out as `  key: value` lines.
#[derive(Clone, Debug)]
pub struct StateError {
    pub kind: ErrorKind,
    pub function: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
    pub cause: Option<String>,
}

impl StateError {
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = match error.kind {
            ErrorKind::Spec => StateKind::Spec,
            ErrorKind::Io => StateKind::Config,
        };
        let fields = error.fields.clone();
        let hint = error.hint.clone();
        let message = error.to_string();
        ExnFailState::new(message, kind, fields, hint, Some(Box::new(error)))
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.function, self.message)?;
        for (key, value) in &self.fields {
            write!(f, "\n  {}: {}", key, value)?;
        }
        if let Some(hint) = &self.hint {
            write!(f, "\n  hint: {}", hint)?;
        }
        if let Some(cause) = &self.cause {
            write!(f, "\n  cause: {}", cause)?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// A refusal that points at one syntax object: the message plus the location
/// fields (file, line, column).
fn fail(stx: &Syntax, message: impl Into<String>) -> StateError {
    let loc = &stx.loc;
    StateError {
        kind: ErrorKind::Spec,
        function: "read-spec",
        message: message.into(),
        fields: vec![
            ("file".to_string(), loc.file.to_string()),
            ("line".to_string(), loc.line.to_string()),
            ("column".to_string(), loc.column.to_string()),
        ],
        hint: None,
        cause: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn raise_state_error(
    kind: ErrorKind,
    function: &'static str,
    message: impl Into<String>,
    fields: Vec<(String, String)>,
    hint: Option<String>,
    cause: Option<String>,
) -> StateError {
    StateError {
        kind,
        function,
        message: message.into(),
        fields,
        hint,
        cause,
    }
}

// ---------------------------------------------------------------------------
// Read syntax

/// A source location: the file it came from and the 1-based line and column.
#[derive(Clone, Debug)]
pub struct SrcLoc {
    pub file: Arc<str>,
    pub line: u32,
    pub column: u32,
    pub offset: u32,
}

impl fmt::Display for SrcLoc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.column)
    }
}

/// A datum without locations, the shape every field parser reasons about.
#[derive(Clone, Debug, PartialEq)]
pub enum Datum {
    Symbol(String),
    Keyword(String),
    Str(String),
    Integer(i64),
    Boolean(bool),
    List(Vec<Datum>),
}

impl Datum {
    /// Render like `~a`: strings print as their text.
    pub fn display_a(&self) -> String {
        self.to_string()
    }

    /// Render like `~s`: strings print quoted and escaped.
    pub fn display_s(&self) -> String {
        match self {
            Datum::Str(text) => format!("{:?}", text),
            Datum::List(items) => {
                let rendered: Vec<String> = items.iter().map(Datum::display_s).collect();
                format!("({})", rendered.join(" "))
            }
            other => other.to_string(),
        }
    }
}

impl fmt::Display for Datum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Datum::Symbol(name) => f.write_str(name),
            Datum::Keyword(name) => write!(f, "#:{}", name),
            Datum::Str(text) => f.write_str(text),
            Datum::Integer(value) => write!(f, "{}", value),
            Datum::Boolean(true) => f.write_str("#t"),
            Datum::Boolean(false) => f.write_str("#f"),
            Datum::List(items) => {
                f.write_str("(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{}", item)?;
                }
                f.write_str(")")
            }
        }
    }
}

/// A datum as it was read: like [`Datum`], but a list keeps its located
/// elements.
#[derive(Clone, Debug)]
pub enum SyntaxDatum {
    Symbol(String),
    Keyword(String),
    Str(String),
    Integer(i64),
    Boolean(bool),
    List(Vec<Syntax>),
}

/// A datum with the location it was read from.
#[derive(Clone, Debug)]
pub struct Syntax {
    pub datum: SyntaxDatum,
    pub loc: SrcLoc,
}

impl Syntax {
    fn as_list(&self) -> Option<&[Syntax]> {
        match &self.datum {
            SyntaxDatum::List(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    fn symbol_name(&self) -> Option<&str> {
        match &self.datum {
            SyntaxDatum::Symbol(name) => Some(name),
            _ => None,
        }
    }
}

/// Drop locations, recursively.
fn syntax_to_datum(x: &Syntax) -> Datum {
    match &x.datum {
        SyntaxDatum::Symbol(name) => Datum::Symbol(name.clone()),
        SyntaxDatum::Keyword(name) => Datum::Keyword(name.clone()),
        SyntaxDatum::Str(text) => Datum::Str(text.clone()),
        SyntaxDatum::Integer(value) => Datum::Integer(*value),
        SyntaxDatum::Boolean(value) => Datum::Boolean(*value),
        SyntaxDatum::List(items) => Datum::List(items.iter().map(syntax_to_datum).collect()),
    }
}

/// The elements of a syntax holding a list, or `None`.
fn syntax_list(x: &Syntax) -> Option<&[Syntax]> {
    x.as_list()
}

#[allow(dead_code)]
fn syntax_list_p(x: &Syntax) -> bool {
    syntax_list(x).is_some()
}

// ---------------------------------------------------------------------------
// The reader

/// A read failure inside the declaration file.
#[derive(Debug)]
pub struct ReadError {
    pub loc: SrcLoc,
    pub message: String,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.loc, self.message)
    }
}

impl std::error::Error for ReadError {}

struct Reader<'a> {
    file: Arc<str>,
    src: &'a str,
    pos: usize,
    line: u32,
    column: u32,
    limit: usize,
}

impl<'a> Reader<'a> {
    fn new(file: &str, src: &'a str, limit: usize) -> Reader<'a> {
        Reader {
            file: Arc::from(file),
            src,
            pos: 0,
            line: 1,
            column: 1,
            limit,
        }
    }

    fn loc(&self) -> SrcLoc {
        SrcLoc {
            file: self.file.clone(),
            line: self.line,
            column: self.column,
            offset: self.pos as u32,
        }
    }

    fn error(&self, message: impl Into<String>) -> ReadError {
        ReadError {
            loc: self.loc(),
            message: message.into(),
        }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.src.len() || self.pos >= self.limit
    }

    fn peek(&self) -> Option<char> {
        if self.at_end() {
            return None;
        }
        self.src[self.pos..].chars().next()
    }

    fn peek_second(&self) -> Option<char> {
        if self.at_end() {
            return None;
        }
        self.src[self.pos..].chars().nth(1)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        if c == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(c)
    }

    fn skip_space(&mut self) -> Result<(), ReadError> {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => {
                    self.bump();
                }
                Some(';') => {
                    while let Some(c) = self.bump() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                Some('#') if self.peek_second() == Some(';') => {
                    self.bump();
                    self.bump();
                    if self.read_datum()?.is_none() {
                        return Err(self.error("expected a datum after #;"));
                    }
                }
                Some('#') if self.peek_second() == Some('|') => {
                    self.bump();
                    self.bump();
                    let mut depth = 1usize;
                    while depth > 0 {
                        match self.bump() {
                            None => return Err(self.error("unterminated block comment")),
                            Some('|') if self.peek() == Some('#') => {
                                self.bump();
                                depth -= 1;
                            }
                            Some('#') if self.peek() == Some('|') => {
                                self.bump();
                                depth += 1;
                            }
                            _ => {}
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn read_syntax(&mut self) -> Result<Option<Syntax>, ReadError> {
        self.read_datum()
    }

    fn read_datum(&mut self) -> Result<Option<Syntax>, ReadError> {
        self.skip_space()?;
        let loc = self.loc();
        let c = match self.peek() {
            Some(c) => c,
            None => return Ok(None),
        };
        match c {
            '(' | '[' => self.read_list(c, loc).map(Some),
            ')' | ']' => Err(self.error(format!("unexpected '{}'", c))),
            '"' => {
                self.bump();
                self.read_string(loc).map(Some)
            }
            '\'' => {
                self.bump();
                match self.read_datum()? {
                    Some(datum) => Ok(Some(Syntax {
                        datum: SyntaxDatum::List(vec![
                            Syntax {
                                datum: SyntaxDatum::Symbol("quote".to_string()),
                                loc: loc.clone(),
                            },
                            datum,
                        ]),
                        loc,
                    })),
                    None => Err(self.error("expected a datum after quote")),
                }
            }
            '#' => self.read_hash(loc).map(Some),
            _ => {
                let token = self.read_token()?;
                Ok(Some(Syntax {
                    datum: parse_atom(&token),
                    loc,
                }))
            }
        }
    }

    fn read_list(&mut self, open: char, loc: SrcLoc) -> Result<Syntax, ReadError> {
        let close = if open == '(' { ')' } else { ']' };
        self.bump();
        let mut items = Vec::new();
        loop {
            self.skip_space()?;
            match self.peek() {
                None => return Err(self.error(format!("expected '{}'", close))),
                Some(c) if c == close => {
                    self.bump();
                    break;
                }
                Some(_) => match self.read_datum()? {
                    Some(item) => items.push(item),
                    None => return Err(self.error(format!("expected '{}'", close))),
                },
            }
        }
        Ok(Syntax {
            datum: SyntaxDatum::List(items),
            loc,
        })
    }

    fn read_string(&mut self, loc: SrcLoc) -> Result<Syntax, ReadError> {
        let mut text = String::new();
        loop {
            match self.bump() {
                None => {
                    return Err(ReadError {
                        loc,
                        message: "unterminated string".to_string(),
                    })
                }
                Some('"') => break,
                Some('\\') => match self.bump() {
                    None => {
                        return Err(ReadError {
                            loc,
                            message: "unterminated string".to_string(),
                        })
                    }
                    Some('n') => text.push('\n'),
                    Some('t') => text.push('\t'),
                    Some('r') => text.push('\r'),
                    Some('0') => text.push('\0'),
                    Some('\\') => text.push('\\'),
                    Some('"') => text.push('"'),
                    Some('\'') => text.push('\''),
                    Some(other) => {
                        text.push('\\');
                        text.push(other);
                    }
                },
                Some(c) => text.push(c),
            }
        }
        Ok(Syntax {
            datum: SyntaxDatum::Str(text),
            loc,
        })
    }

    fn read_hash(&mut self, loc: SrcLoc) -> Result<Syntax, ReadError> {
        self.bump(); // the '#'
        match self.peek() {
            Some('t') => {
                self.bump();
                Ok(Syntax {
                    datum: SyntaxDatum::Boolean(true),
                    loc,
                })
            }
            Some('f') => {
                self.bump();
                Ok(Syntax {
                    datum: SyntaxDatum::Boolean(false),
                    loc,
                })
            }
            Some(':') => {
                self.bump();
                let name = self.read_token()?;
                Ok(Syntax {
                    datum: SyntaxDatum::Keyword(name),
                    loc,
                })
            }
            Some('\\') => {
                self.bump();
                let c = match self.bump() {
                    Some(c) => c,
                    None => return Err(self.error("expected a character after #\\")),
                };
                Ok(Syntax {
                    datum: SyntaxDatum::Symbol(format!("#\\{}", c)),
                    loc,
                })
            }
            _ => {
                let rest = self.read_token()?;
                Ok(Syntax {
                    datum: SyntaxDatum::Symbol(format!("#{}", rest)),
                    loc,
                })
            }
        }
    }

    fn read_token(&mut self) -> Result<String, ReadError> {
        let mut token = String::new();
        while let Some(c) = self.peek() {
            if c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '"' | ';' | '\'') {
                break;
            }
            token.push(c);
            self.bump();
        }
        if token.is_empty() {
            return Err(self.error("expected a datum"));
        }
        Ok(token)
    }
}

fn parse_atom(token: &str) -> SyntaxDatum {
    match token.parse::<i64>() {
        Ok(value) => SyntaxDatum::Integer(value),
        Err(_) => SyntaxDatum::Symbol(token.to_string()),
    }
}

// ---------------------------------------------------------------------------
// Reading the declaration file

/// 1MB cap: a declaration is read without executing any code, but it still
/// should not be able to exhaust memory.
const MAX_SPEC_BYTES: usize = 1_000_000;

/// The readable-declaration security rule, quoted in every refusal.
const RULE_READABLE_DECLARATION: &str = "readable-declaration";

/// The fields every refusal carries: the file it refused, and the rule.
fn declaration_rule_fields(file: &str) -> Vec<(String, String)> {
    vec![
        ("file".to_string(), file.to_string()),
        ("rule".to_string(), RULE_READABLE_DECLARATION.to_string()),
    ]
}

/// Read exactly one datum, safely, with source locations.
fn read_one(path: &Path) -> Result<Syntax, StateError> {
    let file = path_string(path);
    let (first, second) = crate::spec::run_file::call_with_spec(path, |input| {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(input, &mut text);
        let mut reader = Reader::new(&file, &text, MAX_SPEC_BYTES);
        let first = reader.read_syntax();
        let second = if matches!(&first, Ok(Some(_))) {
            Some(reader.read_syntax())
        } else {
            None
        };
        (first, second)
    })
    .map_err(|error| {
        raise_state_error(
            ErrorKind::Io,
            "read-spec",
            format!("cannot open '{}'", path.display()),
            declaration_rule_fields(&file),
            None,
            Some(error.to_string()),
        )
    })?;
    match first {
        Err(error) => Err(raise_state_error(
            ErrorKind::Spec,
            "read-spec",
            "cannot read declaration",
            declaration_rule_fields(&file),
            None,
            Some(error.to_string()),
        )),
        Ok(None) => Err(raise_state_error(
            ErrorKind::Spec,
            "read-spec",
            "empty declaration",
            declaration_rule_fields(&file),
            None,
            None,
        )),
        Ok(Some(first_datum)) => match second {
            None | Some(Ok(None)) => Ok(first_datum),
            Some(Ok(Some(_))) => Err(raise_state_error(
                ErrorKind::Spec,
                "read-spec",
                "trailing data",
                declaration_rule_fields(&file),
                Some("one (spec ...) form per file".to_string()),
                None,
            )),
            Some(Err(error)) => Err(raise_state_error(
                ErrorKind::Spec,
                "read-spec",
                "cannot read declaration",
                declaration_rule_fields(&file),
                None,
                Some(error.to_string()),
            )),
        },
    }
}

/// The file name as text, for fields.
fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

// ---------------------------------------------------------------------------
// The spec data

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub raw: String,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GitPin {
    pub url: String,
    pub commit: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SourceSpec {
    Git(GitPin),
    Url(String),
    Local(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dependency {
    pub name: String,
    pub constraint: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuildStep {
    pub name: String,
    pub args: Vec<Datum>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InstallItem {
    pub kind: String,
    pub from: String,
    pub to: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InstallSpec {
    pub items: Vec<InstallItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlagSpec {
    pub name: String,
    pub default: bool,
    pub doc: String,
    pub conflicts: Vec<String>,
    pub requires: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VariantSpec {
    pub name: String,
    pub overrides: Vec<Datum>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WhenSpec {
    pub condition: Datum,
    pub fields: Vec<Datum>,
}

/// One immutable spec, read from one data file.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub name: String,
    pub version: Version,
    pub summary: String,
    pub source: SourceSpec,
    pub deps: Vec<Dependency>,
    pub build_deps: Vec<Dependency>,
    pub build: Vec<BuildStep>,
    pub install: InstallSpec,
    pub license: Datum,
    pub homepage: String,
    pub extends: Option<String>,
    pub variants: Vec<VariantSpec>,
    pub whens: Vec<WhenSpec>,
    pub slot: String,
    pub flags: Vec<FlagSpec>,
}

fn flag_spec(
    name: String,
    default: bool,
    doc: String,
    conflicts: Vec<String>,
    requires: Vec<String>,
) -> FlagSpec {
    FlagSpec {
        name,
        default,
        doc,
        conflicts,
        requires,
    }
}

fn flag_spec_name(flag: &FlagSpec) -> &str {
    &flag.name
}

fn variant_spec(name: String, overrides: Vec<Datum>) -> VariantSpec {
    VariantSpec { name, overrides }
}

fn when_spec(condition: Datum, fields: Vec<Datum>) -> WhenSpec {
    WhenSpec { condition, fields }
}

#[allow(clippy::too_many_arguments)]
fn spec(
    name: String,
    version: Version,
    summary: String,
    source: SourceSpec,
    deps: Vec<Dependency>,
    build_deps: Vec<Dependency>,
    build: Vec<BuildStep>,
    install: InstallSpec,
    license: Datum,
    homepage: String,
    extends: Option<String>,
    variants: Vec<VariantSpec>,
    whens: Vec<WhenSpec>,
    slot: String,
    flags: Vec<FlagSpec>,
) -> Spec {
    Spec {
        name,
        version,
        summary,
        source,
        deps,
        build_deps,
        build,
        install,
        license,
        homepage,
        extends,
        variants,
        whens,
        slot,
        flags,
    }
}

// ---------------------------------------------------------------------------
// Names

/// A package name: a leading letter or digit, then letters, digits and `-_.+`.
pub fn package_name_p(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
}

/// A version-stream name: like a package name, without the `+`.
pub fn slot_name_p(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

// ---------------------------------------------------------------------------
// Keys and fields

/// Every field a top-level `(spec ...)` form may hold.
const SPEC_FIELD_KEYS: &[&str] = &[
    "format-version",
    "name",
    "version",
    "summary",
    "source",
    "deps",
    "build-deps",
    "build",
    "install",
    "license",
    "homepage",
    "extends",
    "variants",
    "when",
    "slot",
    "flags",
];

/// Every field a variant may override.
const VARIANT_OVERRIDE_KEYS: &[&str] = &[
    "version",
    "summary",
    "source",
    "deps",
    "build-deps",
    "build",
    "install",
    "license",
    "homepage",
    "when",
    "slot",
    "flags",
];

/// Levenshtein distance, for "did you mean".
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let substitution = prev[j - 1] + if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(substitution);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

fn closest_key<'a>(name: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let mut best: Option<(&'a str, usize)> = None;
    for &candidate in candidates {
        let distance = edit_distance(name, candidate);
        if distance <= 2 && best.map_or(true, |(_, best_distance)| distance < best_distance) {
            best = Some((candidate, distance));
        }
    }
    best.map(|(candidate, _)| candidate)
}

/// Reject unknown keys and repeated ones; `when` may repeat.
fn check_keys(body: &[Syntax]) -> Result<(), StateError> {
    let mut seen: Vec<String> = Vec::new();
    for form in body {
        let parts = match syntax_list(form) {
            Some(parts) if !parts.is_empty() => parts,
            _ => return Err(fail(form, "field must be (KEY ...)")),
        };
        let head = &parts[0];
        let key = match syntax_to_datum(head) {
            Datum::Symbol(name) => name,
            other => {
                return Err(fail(
                    head,
                    format!("field name must be a symbol, got {}", other.display_s()),
                ))
            }
        };
        if !SPEC_FIELD_KEYS.contains(&key.as_str()) {
            let mut error = fail(head, format!("unknown key '{}'", key));
            if let Some(closest) = closest_key(&key, SPEC_FIELD_KEYS) {
                error.hint = Some(format!("did you mean '{}'?", closest));
            }
            return Err(error);
        }
        if key != "when" && seen.contains(&key) {
            return Err(fail(head, format!("duplicate field '{}'", key)));
        }
        seen.push(key);
    }
    Ok(())
}

fn find_field<'a>(body: &'a [Syntax], key: &str) -> Option<&'a Syntax> {
    body.iter().find(|field| {
        field
            .as_list()
            .and_then(|parts| parts.first())
            .and_then(|head| head.symbol_name())
            == Some(key)
    })
}

fn need_field<'a>(
    body: &'a [Syntax],
    key: &str,
    top: &Syntax,
) -> Result<&'a Syntax, StateError> {
    find_field(body, key).ok_or_else(|| fail(top, format!("missing required field '{}'", key)))
}

/// The arguments after a field's keyword, requiring at least `min` of them.
fn field_args<'a>(form: &'a Syntax, min: usize, key: &str) -> Result<&'a [Syntax], StateError> {
    let parts = match syntax_list(form) {
        Some(parts) if !parts.is_empty() => parts,
        _ => return Err(fail(form, format!("{} must be a field form", key))),
    };
    let args = &parts[1..];
    if args.len() < min {
        return Err(fail(
            form,
            format!("{} needs at least {} argument(s)", key, min),
        ));
    }
    Ok(args)
}

// ---------------------------------------------------------------------------
// The fields this file reads itself: everything that goes straight into the
// spec struct.

fn read_format_version(form: &Syntax) -> Result<i64, StateError> {
    let args = field_args(form, 1, "format-version")?;
    let value = &args[0];
    let n = syntax_to_datum(value);
    match n {
        Datum::Integer(number) if number == 2 => Ok(number),
        other => Err(fail(
            value,
            format!(
                "unsupported format-version {} (neutral spec needs 2; see {})",
                other, "docs/SPEC-NEUTRAL.org section 9"
            ),
        )),
    }
}

fn read_extends(form: &Syntax) -> Result<Option<String>, StateError> {
    let args = field_args(form, 1, "extends")?;
    let value = &args[0];
    match syntax_to_datum(value) {
        Datum::Boolean(false) => Ok(None),
        Datum::Symbol(name) if package_name_p(&name) => Ok(Some(name)),
        other => Err(fail(
            value,
            format!("extends must be a name or #f, got {}", other.display_s()),
        )),
    }
}

/// The version stream: one `(slot NAME)` per spec.
fn read_slot(form: &Syntax) -> Result<String, StateError> {
    let args = field_args(form, 1, "slot")?;
    let value = &args[0];
    match syntax_to_datum(value) {
        Datum::Symbol(name) if slot_name_p(&name) => Ok(name),
        other => Err(fail(
            value,
            format!("slot must be a stream name, got {}", other.display_s()),
        )),
    }
}

/// USE-style flag declarations, one wrapped list like deps: `(flags ())` reads
/// as none.
fn read_flags(form: &Syntax) -> Result<Vec<FlagSpec>, StateError> {
    let args = field_args(form, 1, "flags")?;
    let value = &args[0];
    let items = match syntax_list(value) {
        Some(items) => items,
        None => return Err(fail(value, "flags must be a list")),
    };
    let mut seen: Vec<String> = Vec::new();
    let mut flags = Vec::with_capacity(items.len());
    for item in items {
        let flag = read_one_flag(item, &seen)?;
        seen.push(flag_spec_name(&flag).to_string());
        flags.push(flag);
    }
    Ok(flags)
}

/// The value of `key` in a `#:key value` sequence, if present.
fn kv_opt<'a>(kvs: &'a [Syntax], key: &str) -> Option<&'a Syntax> {
    let mut index = 0;
    while index + 1 < kvs.len() {
        if syntax_to_datum(&kvs[index]) == Datum::Keyword(key.to_string()) {
            return Some(&kvs[index + 1]);
        }
        index += 2;
    }
    None
}

fn count_keyword(keys: &[Datum], wanted: &str) -> usize {
    keys.iter()
        .filter(|key| matches!(key, Datum::Keyword(name) if name.as_str() == wanted))
        .count()
}

fn flag_name_list(
    kvs: &[Syntax],
    key: &str,
    flag: &str,
) -> Result<Vec<String>, StateError> {
    let value = match kv_opt(kvs, key) {
        Some(value) => value,
        None => return Ok(Vec::new()),
    };
    match syntax_to_datum(value) {
        Datum::List(names) => {
            let mut out = Vec::with_capacity(names.len());
            for name in names {
                match name {
                    Datum::Symbol(name) if package_name_p(&name) => out.push(name),
                    _ => {
                        return Err(fail(
                            value,
                            format!("flag '{}' #:{} must be flag names", flag, key),
                        ))
                    }
                }
            }
            Ok(out)
        }
        _ => Err(fail(
            value,
            format!("flag '{}' #:{} must be flag names", flag, key),
        )),
    }
}

/// One `(NAME #:default BOOL #:doc STR [#:conflicts (N ...)] [#:requires (N ...)])`
/// flag. Every complaint names the exact subform, so the srcloc points at the
/// culprit, not the file.
fn read_one_flag(item: &Syntax, seen_before: &[String]) -> Result<FlagSpec, StateError> {
    let parts = match syntax_list(item) {
        Some(parts) if !parts.is_empty() => parts,
        _ => return Err(fail(item, "flag must be (NAME #:default BOOL #:doc STR ...)")),
    };
    let name_stx = &parts[0];
    let name = match syntax_to_datum(name_stx) {
        Datum::Symbol(name) => name,
        _ => return Err(fail(item, "flag must be (NAME #:default BOOL #:doc STR ...)")),
    };
    if !package_name_p(&name) {
        return Err(fail(
            name_stx,
            format!("bad flag name {}", Datum::Symbol(name).display_s()),
        ));
    }
    if seen_before.contains(&name) {
        return Err(fail(name_stx, format!("duplicate flag '{}'", name)));
    }
    let kvs = &parts[1..];
    if kvs.len() % 2 != 0 {
        return Err(fail(
            item,
            format!("flag '{}' needs #:key value pairs", name),
        ));
    }
    let keys: Vec<Datum> = kvs.iter().step_by(2).map(syntax_to_datum).collect();
    for key in &keys {
        match key {
            Datum::Keyword(name)
                if name.as_str() == "default"
                    || name.as_str() == "doc"
                    || name.as_str() == "conflicts"
                    || name.as_str() == "requires" => {}
            _ => {
                return Err(fail(
                    item,
                    format!("flag '{}' has unknown key '{}'", name, key),
                ))
            }
        }
    }
    if count_keyword(&keys, "default") > 1 {
        return Err(fail(item, format!("flag '{}' repeats #:default", name)));
    }
    if count_keyword(&keys, "doc") > 1 {
        return Err(fail(item, format!("flag '{}' repeats #:doc", name)));
    }
    let default_stx = match kv_opt(kvs, "default") {
        Some(value) => value,
        None => return Err(fail(item, format!("flag '{}' needs #:default BOOL", name))),
    };
    let default = match syntax_to_datum(default_stx) {
        Datum::Boolean(value) => value,
        _ => {
            return Err(fail(
                default_stx,
                format!("flag '{}' #:default must be #t or #f", name),
            ))
        }
    };
    let doc_stx = match kv_opt(kvs, "doc") {
        Some(value) => value,
        None => return Err(fail(item, format!("flag '{}' needs #:doc STR", name))),
    };
    let doc = match syntax_to_datum(doc_stx) {
        Datum::Str(text) if !text.is_empty() => text,
        _ => {
            return Err(fail(
                doc_stx,
                format!("flag '{}' #:doc must be a nonempty string", name),
            ))
        }
    };
    let conflicts = flag_name_list(kvs, "conflicts", &name)?;
    let requires = flag_name_list(kvs, "requires", &name)?;
    Ok(flag_spec(name, default, doc, conflicts, requires))
}

/// Overrides exclude name/extends/variants.
fn read_variants(form: &Syntax) -> Result<Vec<VariantSpec>, StateError> {
    let args = field_args(form, 1, "variants")?;
    let value = &args[0];
    match syntax_list(value) {
        None => Err(fail(value, "variants must be a list")),
        Some(items) => items.iter().map(read_one_variant).collect(),
    }
}

/// One `(NAME FIELD ...)` variant.
fn read_one_variant(item: &Syntax) -> Result<VariantSpec, StateError> {
    let parts = match syntax_list(item) {
        Some(parts) if !parts.is_empty() => parts,
        _ => return Err(fail(item, "variant must be (NAME FIELD ...)")),
    };
    let name = match syntax_to_datum(&parts[0]) {
        Datum::Symbol(name) => name,
        _ => return Err(fail(item, "variant must be (NAME FIELD ...)")),
    };
    read_variant_fields(item, name, &parts[1..])
}

fn read_variant_fields(
    item: &Syntax,
    name: String,
    overrides: &[Syntax],
) -> Result<VariantSpec, StateError> {
    for override_form in overrides {
        if let Some(verdict) = variant_override_verdict(override_form) {
            return Err(fail(item, verdict));
        }
    }
    Ok(variant_spec(
        name,
        overrides.iter().map(syntax_to_datum).collect(),
    ))
}

/// A complaint about one override, or `None` when it is allowed.
fn variant_override_verdict(override_form: &Syntax) -> Option<String> {
    let head = syntax_list(override_form)
        .and_then(|parts| parts.first())
        .map(syntax_to_datum);
    match head {
        Some(Datum::Symbol(name)) if ["name", "extends", "variants"].contains(&name.as_str()) => {
            Some(format!("variant must not override '{}'", name))
        }
        Some(Datum::Symbol(name)) if VARIANT_OVERRIDE_KEYS.contains(&name.as_str()) => None,
        Some(other) => Some(format!("unknown key '{}'", other)),
        None => Some(format!("unknown key '{}'", Datum::Boolean(false))),
    }
}

/// A `(when COND FIELD ...)` form. A `(flag NAME)` cond names a USE flag the
/// spec must declare; naming anything else is kind `spec` on the NAME, not the
/// file.
fn read_when(form: &Syntax, known_flags: &[String]) -> Result<WhenSpec, StateError> {
    let parts = match syntax_list(form) {
        Some(parts) => parts,
        None => return Err(fail(form, "when needs (when COND FIELD ...)")),
    };
    if parts.len() < 2 {
        return Err(fail(form, "when needs (when COND FIELD ...)"));
    }
    let cond_stx = &parts[1];
    let cond_parts = match syntax_list(cond_stx) {
        Some(cond_parts) if !cond_parts.is_empty() => cond_parts,
        _ => return Err(fail(cond_stx, "condition must be a list")),
    };
    let head = syntax_to_datum(&cond_parts[0]);
    match &head {
        Datum::Symbol(name) if name.as_str() == "platform" => {
            let valid = cond_parts.len() == 2 && {
                let platform = syntax_to_datum(&cond_parts[1]);
                matches!(&platform, Datum::Symbol(name)
                    if name.as_str() == "linux"
                        || name.as_str() == "darwin"
                        || name.as_str() == "windows")
            };
            if !valid {
                return Err(fail(
                    cond_stx,
                    "platform is (platform linux|darwin|windows)",
                ));
            }
        }
        Datum::Symbol(name) if name.as_str() == "feature" => {
            if cond_parts.len() != 2 {
                return Err(fail(cond_stx, "feature cond is (feature NAME)"));
            }
        }
        Datum::Symbol(name) if name.as_str() == "flag" => {
            if cond_parts.len() != 2 {
                return Err(fail(cond_stx, "flag cond is (flag NAME)"));
            }
            let named = syntax_to_datum(&cond_parts[1]);
            let known = match &named {
                Datum::Symbol(flag) => known_flags.contains(flag),
                _ => false,
            };
            if !known {
                return Err(fail(cond_stx, format!("unknown flag '{}'", named)));
            }
        }
        other => {
            return Err(fail(
                &cond_parts[0],
                format!("unknown condition '{}'", other),
            ))
        }
    }
    Ok(when_spec(
        syntax_to_datum(cond_stx),
        parts[2..].iter().map(syntax_to_datum).collect(),
    ))
}

// ---------------------------------------------------------------------------
// The other field parsers

fn convert_name(stx: &Syntax) -> Result<String, StateError> {
    match syntax_to_datum(stx) {
        Datum::Symbol(name) if package_name_p(&name) => Ok(name),
        other => Err(fail(
            stx,
            format!("name must be a package name, got {}", other.display_s()),
        )),
    }
}

fn convert_version(stx: &Syntax) -> Result<Version, StateError> {
    match syntax_to_datum(stx) {
        Datum::Str(raw) if !raw.is_empty() => Ok(Version { raw }),
        Datum::Symbol(raw) if !raw.is_empty() => Ok(Version { raw }),
        Datum::Integer(value) => Ok(Version {
            raw: value.to_string(),
        }),
        other => Err(fail(
            stx,
            format!("version must be a string, got {}", other.display_s()),
        )),
    }
}

fn string_arg(stx: &Syntax) -> Result<String, StateError> {
    match syntax_to_datum(stx) {
        Datum::Str(text) => Ok(text),
        other => Err(fail(
            stx,
            format!("expected a string, got {}", other.display_s()),
        )),
    }
}

/// The git pin: `(source (git URL COMMIT))`, `(source (local PATH))` or
/// `(source URL)`.
fn read_source(form: &Syntax) -> Result<SourceSpec, StateError> {
    let args = field_args(form, 1, "source")?;
    let first = &args[0];
    match syntax_list(first) {
        Some(items) if !items.is_empty() => match syntax_to_datum(&items[0]) {
            Datum::Symbol(kind) if kind == "git" => {
                if items.len() < 3 {
                    return Err(fail(form, "source git needs a URL and a COMMIT"));
                }
                let url = string_arg(&items[1])?;
                let commit = string_arg(&items[2])?;
                Ok(SourceSpec::Git(GitPin { url, commit }))
            }
            Datum::Symbol(kind) if kind == "local" => match items.get(1) {
                Some(path) => Ok(SourceSpec::Local(string_arg(path)?)),
                None => Err(fail(form, "source local needs a PATH")),
            },
            other => Err(fail(
                first,
                format!(
                    "source must be (git URL COMMIT), (local PATH) or a URL string, got ({})",
                    other.display_s()
                ),
            )),
        },
        _ => match syntax_to_datum(first) {
            Datum::Str(url) => Ok(SourceSpec::Url(url)),
            other => Err(fail(
                first,
                format!(
                    "source must be (git URL COMMIT), (local PATH) or a URL string, got {}",
                    other.display_s()
                ),
            )),
        },
    }
}

fn read_deps(form: &Syntax) -> Result<Vec<Dependency>, StateError> {
    let args = field_args(form, 0, "deps")?;
    args.iter().map(read_one_dependency).collect()
}

fn read_build_deps(form: &Syntax) -> Result<Vec<Dependency>, StateError> {
    let args = field_args(form, 0, "build-deps")?;
    args.iter().map(read_one_dependency).collect()
}

/// `NAME` or `(NAME CONSTRAINT ...)`.
fn read_one_dependency(stx: &Syntax) -> Result<Dependency, StateError> {
    match syntax_to_datum(stx) {
        Datum::Symbol(name) if package_name_p(&name) => Ok(Dependency {
            name,
            constraint: None,
        }),
        Datum::List(items) if !items.is_empty() => {
            let name = match &items[0] {
                Datum::Symbol(name) if package_name_p(name) => name.clone(),
                other => {
                    return Err(fail(
                        stx,
                        format!("dependency name must be a package name, got {}", other.display_s()),
                    ))
                }
            };
            let constraint = if items.len() > 1 {
                Some(
                    items[1..]
                        .iter()
                        .map(|item| item.to_string())
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            } else {
                None
            };
            Ok(Dependency { name, constraint })
        }
        other => Err(fail(
            stx,
            format!(
                "dependency must be NAME or (NAME CONSTRAINT ...), got {}",
                other.display_s()
            ),
        )),
    }
}

/// The closed build vocabulary, shared with ecosystem files so no second
/// vocabulary can drift.
pub const BUILD_STEP_NAMES: &[&str] = &[
    "fetch", "unpack", "patch", "configure", "build", "compile", "check", "install", "copy", "run",
    "clean",
];

/// Membership in the closed build vocabulary.
pub fn valid_build_step_p(name: &str) -> bool {
    BUILD_STEP_NAMES.contains(&name)
}

/// The keyword arguments a step requires; the shared step-argument contract.
pub fn step_required_keys(name: &str) -> &'static [&'static str] {
    match name {
        "fetch" => &["#:url"],
        "patch" => &["#:file"],
        "copy" => &["#:from", "#:to"],
        "run" => &["#:command"],
        _ => &[],
    }
}

fn read_build(form: &Syntax) -> Result<Vec<BuildStep>, StateError> {
    let args = field_args(form, 0, "build")?;
    // `(build (steps STEP ...))` and `(build STEP ...)` both mean a list of steps.
    let steps: &[Syntax] = match args {
        [one] => match syntax_list(one) {
            Some(parts)
                if !parts.is_empty()
                    && matches!(syntax_to_datum(&parts[0]), Datum::Symbol(ref name) if name == "steps") =>
            {
                &parts[1..]
            }
            _ => args,
        },
        _ => args,
    };
    steps.iter().map(read_one_build_step).collect()
}

fn read_one_build_step(stx: &Syntax) -> Result<BuildStep, StateError> {
    let parts = match syntax_list(stx) {
        Some(parts) if !parts.is_empty() => parts,
        _ => return Err(fail(stx, "build step must be (STEP ARG ...)")),
    };
    let name = match syntax_to_datum(&parts[0]) {
        Datum::Symbol(name) => name,
        other => {
            return Err(fail(
                &parts[0],
                format!("build step name must be a symbol, got {}", other.display_s()),
            ))
        }
    };
    if !valid_build_step_p(&name) {
        let mut error = fail(&parts[0], format!("unknown build step '{}'", name));
        if let Some(closest) = closest_key(&name, BUILD_STEP_NAMES) {
            error.hint = Some(format!("did you mean '{}'?", closest));
        }
        return Err(error);
    }
    Ok(BuildStep {
        name,
        args: parts[1..].iter().map(syntax_to_datum).collect(),
    })
}

fn read_install(form: &Syntax) -> Result<InstallSpec, StateError> {
    let args = field_args(form, 0, "install")?;
    // `(install (prefix ITEM ...))` and `(install ITEM ...)` both mean a list of items.
    let items: &[Syntax] = match args {
        [one] => match syntax_list(one) {
            Some(parts)
                if !parts.is_empty()
                    && matches!(syntax_to_datum(&parts[0]), Datum::Symbol(ref name) if name == "prefix") =>
            {
                &parts[1..]
            }
            _ => args,
        },
        _ => args,
    };
    let items = items
        .iter()
        .map(read_one_install)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(InstallSpec { items })
}

/// One install kind: `bin`, `lib`, `include`, `share`, `man`, `libexec`,
/// `copy-tree` or `symlink`.
fn install_kind(name: &str) -> bool {
    matches!(
        name,
        "bin" | "lib" | "include" | "share" | "man" | "libexec" | "copy-tree" | "symlink"
    )
}

/// `PATH`, `(FROM TO)` or `(KIND FROM TO)`.
fn read_one_install(stx: &Syntax) -> Result<InstallItem, StateError> {
    let bin = || "bin".to_string();
    match syntax_to_datum(stx) {
        Datum::Str(from) => Ok(InstallItem {
            kind: bin(),
            from,
            to: None,
        }),
        Datum::List(items) => match items.as_slice() {
            [Datum::Symbol(kind), Datum::Str(from), Datum::Str(to)] if install_kind(kind) => {
                Ok(InstallItem {
                    kind: kind.clone(),
                    from: from.clone(),
                    to: Some(to.clone()),
                })
            }
            [Datum::Symbol(kind), Datum::Str(from)] if install_kind(kind) => Ok(InstallItem {
                kind: kind.clone(),
                from: from.clone(),
                to: None,
            }),
            [Datum::Str(from), Datum::Str(to)] => Ok(InstallItem {
                kind: bin(),
                from: from.clone(),
                to: Some(to.clone()),
            }),
            [Datum::Str(from)] => Ok(InstallItem {
                kind: bin(),
                from: from.clone(),
                to: None,
            }),
            _ => Err(fail(stx, "install must be PATH or (FROM TO)")),
        },
        _ => Err(fail(stx, "install must be PATH or (FROM TO)")),
    }
}

// ---------------------------------------------------------------------------
// Entry point

/// Read one `.rktd` declaration into one immutable [`Spec`].
pub fn read_spec_file(path: &Path) -> Result<Spec, StateError> {
    let top = read_one(path)?;
    let forms = match syntax_list(&top) {
        Some(forms) if !forms.is_empty() => forms,
        _ => return Err(fail(&top, "expected (spec ...)")),
    };
    if !matches!(&forms[0].datum, SyntaxDatum::Symbol(name) if name.as_str() == "spec") {
        return Err(fail(&top, "expected (spec ...)"));
    }
    let body = &forms[1..];
    check_keys(body)?;

    fn req<'a>(body: &'a [Syntax], key: &str, top: &Syntax) -> Result<&'a Syntax, StateError> {
        need_field(body, key, top)
    }

    fn one(form: &Syntax) -> Result<&Syntax, StateError> {
        let key = match form
            .as_list()
            .and_then(|parts| parts.first())
            .map(syntax_to_datum)
        {
            Some(head) => head.to_string(),
            None => "field".to_string(),
        };
        let args = field_args(form, 1, &key)?;
        Ok(&args[0])
    }

    read_format_version(req(body, "format-version", &top)?)?;
    let name_value = convert_name(one(req(body, "name", &top)?)?)?;
    let version_value = convert_version(one(req(body, "version", &top)?)?)?;
    let summary_stx = one(req(body, "summary", &top)?)?;
    let summary_value = match syntax_to_datum(summary_stx) {
        Datum::Str(text) => text,
        _ => return Err(fail(summary_stx, "summary must be a string")),
    };
    let source_value = read_source(req(body, "source", &top)?)?;
    let extend_form = find_field(body, "extends");
    let variant_form = find_field(body, "variants");
    // Flags read before whens: a (flag NAME) cond is checked against the names
    // declared here, so use before declaration cannot slip through.
    let flags_value = if find_field(body, "flags").is_some() {
        read_flags(req(body, "flags", &top)?)?
    } else {
        Vec::new()
    };
    let known_flags: Vec<String> = flags_value
        .iter()
        .map(|flag| flag_spec_name(flag).to_string())
        .collect();
    let slot_value = if find_field(body, "slot").is_some() {
        read_slot(req(body, "slot", &top)?)?
    } else {
        "default".to_string()
    };
    let deps = if find_field(body, "deps").is_some() {
        read_deps(req(body, "deps", &top)?)?
    } else {
        Vec::new()
    };
    let build_deps = if find_field(body, "build-deps").is_some() {
        read_build_deps(req(body, "build-deps", &top)?)?
    } else {
        Vec::new()
    };
    let build = read_build(req(body, "build", &top)?)?;
    let install = read_install(req(body, "install", &top)?)?;
    let license = syntax_to_datum(one(req(body, "license", &top)?)?);
    let homepage_stx = one(req(body, "homepage", &top)?)?;
    let homepage = match syntax_to_datum(homepage_stx) {
        Datum::Str(text) => text,
        _ => return Err(fail(homepage_stx, "homepage must be a string")),
    };
    let extends = match extend_form {
        Some(form) => read_extends(form)?,
        None => None,
    };
    let variants = match variant_form {
        Some(form) => read_variants(form)?,
        None => Vec::new(),
    };
    let mut whens = Vec::new();
    for form in body {
        if form
            .as_list()
            .and_then(|parts| parts.first())
            .and_then(|head| head.symbol_name())
            == Some("when")
        {
            whens.push(read_when(form, &known_flags)?);
        }
    }
    Ok(spec(
        name_value,
        version_value,
        summary_value,
        source_value,
        deps,
        build_deps,
        build,
        install,
        license,
        homepage,
        extends,
        variants,
        whens,
        slot_value,
        flags_value,
    ))
}
