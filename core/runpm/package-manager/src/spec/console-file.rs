//! console-file.rs -- package-kind templates (E-25, D-032). Pure: read a
//! validated .rktd from ecosystems/, expand its build steps under spec
//! overrides. An ecosystem EXPANDS into the existing closed build-step
//! vocabulary and adds no new step types: step names and required keys
//! share spec_read's validators, so the two files cannot drift apart.
//! Host tools are DATA here (console_tools); the build backend checks
//! them before spawning anything. Install layout stays per-spec for now
//! (specs already carry install forms); no ecosystem install defaults
//! are read yet.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::Path;

// ---------------------------------------------------------------------------
// State errors

/// The named fields attached to a state error, as (key, value) pairs.
pub type Fields = Vec<(String, String)>;

/// A structured error: what kind of failure, what failed, a message and
/// named fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: String,
    pub name: String,
    pub message: String,
    pub fields: Fields,
}

impl StateError {
    pub fn new(
        kind: impl Into<String>,
        name: impl Into<String>,
        message: impl Into<String>,
        fields: Fields,
    ) -> Self {
        StateError {
            kind: kind.into(),
            name: name.into(),
            message: message.into(),
            fields,
        }
    }

    fn io(file: &str, error: &std::io::Error) -> Self {
        StateError::new(
            "io",
            "read-console-file",
            error.to_string(),
            vec![field("file", file)],
        )
    }

    fn read(file: &str, error: &ParseError) -> Self {
        StateError::new(
            "read",
            "read-console-file",
            error.to_string(),
            vec![field("file", file)],
        )
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error in {}: {}", self.kind, self.name, self.message)?;
        for (key, value) in &self.fields {
            write!(f, "\n  {key}: {value}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

fn field(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// Build the state error the Racket original raises. The caller returns it.
fn raise_state_error(
    kind: &str,
    name: &str,
    message: impl Into<String>,
    fields: Fields,
) -> StateError {
    StateError::new(kind, name, message, fields)
}

// ---------------------------------------------------------------------------
// Data read from .rktd files

/// One datum of the ecosystem language: a symbol, string, number, boolean
/// or list.
#[derive(Debug, Clone, PartialEq)]
pub enum Datum {
    Symbol(String),
    Str(String),
    Number(i64),
    Bool(bool),
    List(Vec<Datum>),
}

impl fmt::Display for Datum {
    /// Print like Racket's `~s`, so error fields read the same.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Datum::Symbol(symbol) => f.write_str(symbol),
            Datum::Str(text) => f.write_str(&quote_string(text)),
            Datum::Number(number) => write!(f, "{number}"),
            Datum::Bool(true) => f.write_str("#t"),
            Datum::Bool(false) => f.write_str("#f"),
            Datum::List(items) => {
                f.write_str("(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str(")")
            }
        }
    }
}

/// Racket's `~s` for a string.
fn quote_string(text: &str) -> String {
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            '\r' => quoted.push_str("\\r"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

/// Racket's `pair?`: a non-empty list, split into its head and tail.
fn as_pair(datum: &Datum) -> Option<(&Datum, &[Datum])> {
    match datum {
        Datum::List(items) if !items.is_empty() => Some((&items[0], &items[1..])),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Datum reader

/// A read error at a character position: the nearest equivalent of
/// Racket's `exn:fail:read`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub position: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (at character {})", self.message, self.position)
    }
}

impl std::error::Error for ParseError {}

fn is_delimiter(c: char) -> bool {
    c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '"' | ';' | '\'' | '`' | ',')
}

/// Reads one datum from a string, with Racket's comment syntax.
struct Reader<'a> {
    source: &'a str,
    position: usize,
}

impl<'a> Reader<'a> {
    fn new(source: &'a str) -> Self {
        Reader {
            source,
            position: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.source[self.position..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.position += c.len_utf8();
        Some(c)
    }

    fn error<T>(&self, message: impl Into<String>) -> Result<T, ParseError> {
        Err(ParseError {
            position: self.position,
            message: message.into(),
        })
    }

    /// Skip whitespace, `;` line comments, `#| ... |#` block comments and
    /// `#;` datum comments.
    fn skip_atmosphere(&mut self) -> Result<(), ParseError> {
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
                Some('#') => match self.source[self.position..].chars().nth(1) {
                    Some('|') => {
                        self.bump();
                        self.bump();
                        self.skip_block_comment()?;
                    }
                    Some(';') => {
                        self.bump();
                        self.bump();
                        if self.read_datum()?.is_none() {
                            return self.error("expected a datum after #;");
                        }
                    }
                    _ => return Ok(()),
                },
                _ => return Ok(()),
            }
        }
    }

    fn skip_block_comment(&mut self) -> Result<(), ParseError> {
        let mut depth = 1usize;
        while depth > 0 {
            match self.bump() {
                None => return self.error("unterminated block comment"),
                Some('|') if self.peek() == Some('#') => {
                    self.bump();
                    depth -= 1;
                }
                Some('#') if self.peek() == Some('|') => {
                    self.bump();
                    depth += 1;
                }
                Some(_) => {}
            }
        }
        Ok(())
    }

    /// Read one datum, or `None` at end of input.
    fn read_datum(&mut self) -> Result<Option<Datum>, ParseError> {
        self.skip_atmosphere()?;
        let next = match self.peek() {
            Some(c) => c,
            None => return Ok(None),
        };
        match next {
            '(' => {
                self.bump();
                self.read_list(')').map(Some)
            }
            '[' => {
                self.bump();
                self.read_list(']').map(Some)
            }
            ')' | ']' => self.error(format!("unexpected '{next}'")),
            '"' => {
                self.bump();
                self.read_string().map(Some)
            }
            '\'' => {
                self.bump();
                match self.read_datum()? {
                    Some(datum) => Ok(Some(Datum::List(vec![
                        Datum::Symbol("quote".to_string()),
                        datum,
                    ]))),
                    None => self.error("expected a datum after '"),
                }
            }
            _ => self.read_atom().map(Some),
        }
    }

    fn read_list(&mut self, close: char) -> Result<Datum, ParseError> {
        let mut items = Vec::new();
        loop {
            self.skip_atmosphere()?;
            match self.peek() {
                None => return self.error(format!("expected '{close}'")),
                Some(c) if c == close => {
                    self.bump();
                    return Ok(Datum::List(items));
                }
                Some(')') | Some(']') => return self.error(format!("expected '{close}'")),
                Some(_) => {
                    if let Some(datum) = self.read_datum()? {
                        items.push(datum);
                    }
                }
            }
        }
    }

    fn read_string(&mut self) -> Result<Datum, ParseError> {
        let mut text = String::new();
        loop {
            match self.bump() {
                None => return self.error("unterminated string"),
                Some('"') => return Ok(Datum::Str(text)),
                Some('\\') => {
                    let escaped = match self.bump() {
                        Some(c) => c,
                        None => return self.error("unterminated string escape"),
                    };
                    match escaped {
                        'n' => text.push('\n'),
                        't' => text.push('\t'),
                        'r' => text.push('\r'),
                        'a' => text.push('\u{7}'),
                        'b' => text.push('\u{8}'),
                        'f' => text.push('\u{c}'),
                        'v' => text.push('\u{b}'),
                        'e' => text.push('\u{1b}'),
                        '0' => text.push('\0'),
                        '"' | '\\' | '\'' => text.push(escaped),
                        'x' => {
                            let code = self.read_hex_digits(2)?;
                            text.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        'u' => {
                            let code = self.read_hex_digits(4)?;
                            text.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                        }
                        other => text.push(other),
                    }
                }
                Some(c) => text.push(c),
            }
        }
    }

    fn read_hex_digits(&mut self, max: usize) -> Result<u32, ParseError> {
        let mut code = 0u32;
        let mut digits = 0usize;
        while digits < max {
            match self.peek().and_then(|c| c.to_digit(16)) {
                Some(value) => {
                    self.bump();
                    code = code * 16 + value;
                    digits += 1;
                }
                None => break,
            }
        }
        if digits == 0 {
            return self.error("expected hex digits after \\x or \\u");
        }
        Ok(code)
    }

    fn read_atom(&mut self) -> Result<Datum, ParseError> {
        let start = self.position;
        while let Some(c) = self.peek() {
            if is_delimiter(c) {
                break;
            }
            self.bump();
        }
        let token = &self.source[start..self.position];
        if token.is_empty() {
            return self.error("unexpected character");
        }
        Ok(match token {
            "#t" | "#true" => Datum::Bool(true),
            "#f" | "#false" => Datum::Bool(false),
            _ => match token.parse::<i64>() {
                Ok(number) => Datum::Number(number),
                Err(_) => Datum::Symbol(token.to_string()),
            },
        })
    }
}

// ---------------------------------------------------------------------------
// Build steps

/// A build step: a name from the closed vocabulary plus its arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildStep {
    name: String,
    args: Vec<Datum>,
}

impl BuildStep {
    pub fn new(name: impl Into<String>, args: Vec<Datum>) -> Self {
        BuildStep {
            name: name.into(),
            args,
        }
    }

    /// The step's name symbol.
    pub fn build_step_name(&self) -> &str {
        &self.name
    }

    /// The step's arguments.
    pub fn build_step_args(&self) -> &[Datum] {
        &self.args
    }
}

/// The closed build-step vocabulary: each step name and the argument names
/// it requires. This is the table spec_read validates with.
pub const BUILD_STEPS: &[(&str, &[&str])] = &[
    ("fetch", &["url"]),
    ("extract", &["archive"]),
    ("patch", &["patch"]),
    ("configure", &["prefix"]),
    ("make", &["target"]),
    ("install", &["prefix"]),
    ("run", &["command"]),
    ("shell", &["command"]),
    ("copy", &["from", "to"]),
    ("mkdir", &["path"]),
    ("env", &["name", "value"]),
    ("check", &["command"]),
];

pub fn valid_build_step(name: &str) -> bool {
    BUILD_STEPS.iter().any(|(step, _)| *step == name)
}

pub fn step_required_keys(name: &str) -> &'static [&'static str] {
    BUILD_STEPS
        .iter()
        .find(|(step, _)| *step == name)
        .map(|(_, keys)| *keys)
        .unwrap_or(&[])
}

// ---------------------------------------------------------------------------
// Specs

/// The part of a spec this module reads: its build steps.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Spec {
    pub build: Vec<BuildStep>,
}

impl Spec {
    pub fn new(build: Vec<BuildStep>) -> Self {
        Spec { build }
    }

    /// The spec's build steps: the overrides `expand_steps` merges.
    pub fn spec_build(&self) -> Vec<BuildStep> {
        self.build.clone()
    }
}

// ---------------------------------------------------------------------------
// Ecosystems

/// A package-kind template read from ecosystems/.
#[derive(Debug, Clone, PartialEq)]
pub struct Ecosystem {
    /// Package kind symbol; matches the file stem.
    pub name: String,
    /// Required host tools, checked at build time.
    pub tools: Vec<String>,
    /// Closed-vocabulary template of build steps.
    pub steps: Vec<BuildStep>,
}

impl Ecosystem {
    /// The struct guard: name is a symbol, tools are strings, steps are
    /// build steps. The last two are guaranteed by the field types.
    pub fn new(
        name: String,
        tools: Vec<String>,
        steps: Vec<BuildStep>,
    ) -> Result<Self, StateError> {
        if !is_symbol(&name) {
            return Err(raise_state_error(
                "spec",
                "ecosystem",
                "name must be a symbol",
                vec![field("value", name)],
            ));
        }
        Ok(Ecosystem { name, tools, steps })
    }

    pub fn console_tools(&self) -> Vec<String> {
        self.tools.clone()
    }

    pub fn console_steps(&self) -> Vec<BuildStep> {
        self.steps.clone()
    }
}

/// Whether `name` is the printed form of a symbol: non-empty, not a number
/// and free of reader delimiters.
fn is_symbol(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        None => false,
        Some(first) => {
            !first.is_whitespace()
                && !first.is_ascii_digit()
                && !is_delimiter(first)
                && !matches!(first, '#')
                && chars.all(|c| !c.is_whitespace() && !is_delimiter(c))
        }
    }
}

// ---------------------------------------------------------------------------
// Reading console files

/// Fail with a state error of kind `spec` naming the file.
fn eco_fail(file: &str, message: impl Into<String>, fields: Fields) -> StateError {
    let mut all = Vec::with_capacity(fields.len() + 1);
    all.push(field("file", file));
    all.extend(fields);
    raise_state_error("spec", "read-console-file", message, all)
}

/// The file stem of `path`; the .rktd suffix is required.
fn eco_stem(path: &Path, file: &str) -> Result<String, StateError> {
    let base = match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => return Err(eco_fail(file, "ecosystem path has no file name", Vec::new())),
    };
    match base.strip_suffix(".rktd") {
        Some(stem) => Ok(stem.to_string()),
        None => Err(eco_fail(
            file,
            "ecosystem file needs .rktd suffix",
            Vec::new(),
        )),
    }
}

/// Read one step: a closed name plus the keys it requires.
fn eco_read_step(step: &Datum, file: &str) -> Result<BuildStep, StateError> {
    let (step_name, args) = match as_pair(step) {
        Some((Datum::Symbol(name), args)) => (name, args),
        _ => {
            return Err(eco_fail(
                file,
                "step must be (NAME ARG ...)",
                vec![field("step", step.to_string())],
            ));
        }
    };
    if !valid_build_step(step_name) {
        return Err(eco_fail(
            file,
            format!("unknown build step '{step_name}'"),
            Vec::new(),
        ));
    }
    for &key in step_required_keys(step_name) {
        let present = args
            .iter()
            .any(|arg| matches!(arg, Datum::Symbol(symbol) if symbol.as_str() == key));
        if !present {
            return Err(eco_fail(
                file,
                format!("step '{step_name}' needs {key}"),
                Vec::new(),
            ));
        }
    }
    Ok(BuildStep::new(step_name.clone(), args.to_vec()))
}

/// Read an ecosystem declaration: exactly name, tools and build, validated.
fn eco_read_datum(datum: Datum, path: &Path) -> Result<Ecosystem, StateError> {
    let file = path.to_string_lossy().into_owned();

    let forms: &[Datum] = match as_pair(&datum) {
        Some((Datum::Symbol(head), rest)) if head.as_str() == "ecosystem" => rest,
        _ => {
            return Err(eco_fail(
                &file,
                "must be an (ecosystem ...) declaration",
                Vec::new(),
            ));
        }
    };

    for form in forms {
        let known = match as_pair(form) {
            Some((Datum::Symbol(head), _)) => {
                matches!(head.as_str(), "name" | "tools" | "build")
            }
            _ => false,
        };
        if !known {
            let shown = match as_pair(form) {
                Some((head, _)) => head,
                None => form,
            };
            return Err(eco_fail(
                &file,
                "unknown ecosystem field",
                vec![field("field", shown.to_string())],
            ));
        }
    }

    fn one_field<'a>(
        forms: &'a [Datum],
        head: &str,
        file: &str,
    ) -> Result<&'a [Datum], StateError> {
        let hits: Vec<&Datum> = forms
            .iter()
            .filter(|form| {
                matches!(as_pair(form), Some((Datum::Symbol(name), _)) if name.as_str() == head)
            })
            .collect();
        if hits.len() != 1 {
            return Err(eco_fail(
                file,
                format!("needs exactly one {head} field"),
                Vec::new(),
            ));
        }
        match as_pair(hits[0]) {
            Some((_, rest)) => Ok(rest),
            None => unreachable!("every form was checked to be a pair"),
        }
    }

    let name = match one_field(forms, "name", &file)? {
        [Datum::Symbol(name)] => name.clone(),
        _ => return Err(eco_fail(&file, "name must be (NAME)", Vec::new())),
    };
    if name != eco_stem(path, &file)? {
        return Err(eco_fail(&file, "name must match the file stem", Vec::new()));
    }

    let tools = match one_field(forms, "tools", &file)? {
        [Datum::List(items), ..] => {
            let mut tools = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Datum::Str(tool) => tools.push(tool.clone()),
                    _ => {
                        return Err(eco_fail(&file, "tools must be (STR ...)", Vec::new()));
                    }
                }
            }
            tools
        }
        _ => return Err(eco_fail(&file, "tools must be (STR ...)", Vec::new())),
    };

    let step_data = match one_field(forms, "build", &file)? {
        [Datum::List(items), ..]
            if !items.is_empty()
                && matches!(&items[0], Datum::Symbol(head) if head.as_str() == "steps") =>
        {
            &items[1..]
        }
        _ => {
            return Err(eco_fail(
                &file,
                "build must be (steps STEP ...)",
                Vec::new(),
            ));
        }
    };

    let steps = step_data
        .iter()
        .map(|step| eco_read_step(step, &file))
        .collect::<Result<Vec<BuildStep>, StateError>>()?;

    Ecosystem::new(name, tools, steps)
}

/// Read and validate an ecosystem file; errors are state errors of kind
/// `spec` naming the file.
pub fn read_console_file(path: impl AsRef<Path>) -> Result<Ecosystem, StateError> {
    let path = path.as_ref();
    let file = path.to_string_lossy().into_owned();
    let text = fs::read_to_string(path).map_err(|error| StateError::io(&file, &error))?;
    let datum = Reader::new(&text)
        .read_datum()
        .map_err(|error| StateError::read(&file, &error))?;
    match datum {
        Some(datum) => eco_read_datum(datum, path),
        None => Err(eco_fail(
            &file,
            "must be an (ecosystem ...) declaration",
            Vec::new(),
        )),
    }
}

// ---------------------------------------------------------------------------
// Expanding

/// Merge a spec's steps into an ecosystem template. Ecosystem order is
/// kept; a spec step with the same name replaces in place; spec-only steps
/// append. Specs override only differences.
pub fn expand_steps(eco: &Ecosystem, overrides: &[BuildStep]) -> Vec<BuildStep> {
    let table: HashMap<&str, &BuildStep> = overrides
        .iter()
        .map(|step| (step.build_step_name(), step))
        .collect();

    let eco_steps = eco.console_steps();
    let kept_steps: Vec<BuildStep> = eco_steps
        .iter()
        .map(|step| {
            table
                .get(step.build_step_name())
                .copied()
                .cloned()
                .unwrap_or_else(|| step.clone())
        })
        .collect();

    let eco_names: Vec<&str> = eco_steps
        .iter()
        .map(|step| step.build_step_name())
        .collect();
    let extra: Vec<BuildStep> = overrides
        .iter()
        .filter(|step| !eco_names.contains(&step.build_step_name()))
        .cloned()
        .collect();

    let mut expanded = kept_steps;
    expanded.extend(extra);
    expanded
}

/// The whole E-25 surface in one call: the tools the backend preflights,
/// then the resolved steps. Pure.
pub fn expand_spec(eco: &Ecosystem, spec: &Spec) -> (Vec<String>, Vec<BuildStep>) {
    (eco.console_tools(), expand_steps(eco, &spec.spec_build()))
}
