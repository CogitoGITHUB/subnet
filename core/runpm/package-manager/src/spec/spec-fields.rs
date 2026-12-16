//! The closed field table and the plumbing every field reader shares:
//! the located failure, the key list, the field accessors, and the
//! converters that turn one field's syntax into plain data.

use std::fmt;

// ---------------------------------------------------------------------------
// Syntax

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Datum {
    Symbol(String),
    String(String),
    Integer(i64),
    Boolean(bool),
    List(Vec<Datum>),
    Other(String),
}

impl Datum {
    pub fn as_symbol(&self) -> Option<&str> {
        match self {
            Self::Symbol(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_string(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum SyntaxKind {
    Symbol(String),
    String(String),
    Integer(i64),
    Boolean(bool),
    List(Vec<Syntax>),
    Other(String),
}

#[derive(Clone, Debug)]
pub struct Syntax {
    pub kind: SyntaxKind,
    pub source: Option<String>,
    pub line: Option<usize>,
    pub column: Option<usize>,
}

impl Syntax {
    pub fn new(kind: SyntaxKind) -> Self {
        Self {
            kind,
            source: None,
            line: None,
            column: None,
        }
    }

    pub fn symbol(name: impl Into<String>) -> Self {
        Self::new(SyntaxKind::Symbol(name.into()))
    }

    pub fn string(value: impl Into<String>) -> Self {
        Self::new(SyntaxKind::String(value.into()))
    }

    pub fn integer(value: i64) -> Self {
        Self::new(SyntaxKind::Integer(value))
    }

    pub fn boolean(value: bool) -> Self {
        Self::new(SyntaxKind::Boolean(value))
    }

    pub fn list(items: Vec<Syntax>) -> Self {
        Self::new(SyntaxKind::List(items))
    }

    pub fn with_location(
        mut self,
        source: impl Into<String>,
        line: usize,
        column: usize,
    ) -> Self {
        self.source = Some(source.into());
        self.line = Some(line);
        self.column = Some(column);
        self
    }
}

pub fn syntax_to_list(stx: &Syntax) -> Option<&[Syntax]> {
    match &stx.kind {
        SyntaxKind::List(items) => Some(items),
        _ => None,
    }
}

pub fn syntax_to_datum(stx: &Syntax) -> Datum {
    match &stx.kind {
        SyntaxKind::Symbol(value) => Datum::Symbol(value.clone()),
        SyntaxKind::String(value) => Datum::String(value.clone()),
        SyntaxKind::Integer(value) => Datum::Integer(*value),
        SyntaxKind::Boolean(value) => Datum::Boolean(*value),
        SyntaxKind::List(items) => Datum::List(items.iter().map(syntax_to_datum).collect()),
        SyntaxKind::Other(value) => Datum::Other(value.clone()),
    }
}

impl fmt::Display for Datum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&datum_display(self))
    }
}

pub fn datum_display(datum: &Datum) -> String {
    let mut output = String::new();
    render_datum(datum, false, &mut output);
    output
}

pub fn datum_write(datum: &Datum) -> String {
    let mut output = String::new();
    render_datum(datum, true, &mut output);
    output
}

fn render_datum(datum: &Datum, write: bool, output: &mut String) {
    match datum {
        Datum::Symbol(value) | Datum::Other(value) => output.push_str(value),
        Datum::String(value) => {
            if write {
                render_string(value, output);
            } else {
                output.push_str(value);
            }
        }
        Datum::Integer(value) => output.push_str(&value.to_string()),
        Datum::Boolean(value) => output.push_str(if *value { "#t" } else { "#f" }),
        Datum::List(items) => {
            output.push('(');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    output.push(' ');
                }
                render_datum(item, write, output);
            }
            output.push(')');
        }
    }
}

fn render_string(value: &str, output: &mut String) {
    output.push('"');
    for ch in value.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            other => output.push(other),
        }
    }
    output.push('"');
}

// ---------------------------------------------------------------------------
// Locations (columns print +1, lines stay raw)

/// The `file:line:column` of `stx`, with a column one greater than the
/// zero-based syntax column.
pub fn loc_string(stx: &Syntax) -> String {
    let source = stx.source.as_deref().unwrap_or("?");
    let line = stx
        .line
        .map(|value| value.to_string())
        .unwrap_or_else(|| "?".to_string());
    let column = stx
        .column
        .map(|value| (value + 1).to_string())
        .unwrap_or_else(|| "?".to_string());
    format!("{source}:{line}:{column}")
}

// ---------------------------------------------------------------------------
// The located failure

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecurityRule {
    id: &'static str,
}

impl SecurityRule {
    pub const fn new(id: &'static str) -> Self {
        Self { id }
    }
}

pub const RULE_SOURCE_TRUST: SecurityRule = SecurityRule::new("S-01");
pub const RULE_ORIGIN: SecurityRule = SecurityRule::new("S-02");

pub fn security_rule_id(rule: SecurityRule) -> &'static str {
    rule.id
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecError {
    pub context: &'static str,
    pub phase: &'static str,
    pub message: &'static str,
    pub fields: Vec<(String, String)>,
    pub hint: String,
}

impl SpecError {
    pub fn field(&self, key: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}: {}", self.context, self.phase, self.message)?;
        for (key, value) in &self.fields {
            write!(f, "\n  {key}: {value}")?;
        }
        if !self.hint.is_empty() {
            write!(f, "\n  hint: {}", self.hint)?;
        }
        Ok(())
    }
}

impl std::error::Error for SpecError {}

/// Build the located failure. `rule` is the named rule the refusal
/// enforces, when there is one.
pub fn fail(
    stx: &Syntax,
    hint: impl Into<String>,
    rule: Option<SecurityRule>,
) -> SpecError {
    let mut fields = vec![("at".to_string(), loc_string(stx))];
    if let Some(rule) = rule {
        fields.push(("rule".to_string(), security_rule_id(rule).to_string()));
    }
    SpecError {
        context: "spec",
        phase: "read-spec",
        message: "invalid declaration",
        fields,
        hint: hint.into(),
    }
}

// ---------------------------------------------------------------------------
// Field table

/// Known single-form keys; when-clauses use the head symbol `when`.
pub const KNOWN_KEYS: &[&str] = &[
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
    "slot",
    "flags",
];

/// Check the key list, rejecting unknown keys and duplicates.
pub fn check_keys(forms: &[Syntax]) -> Result<(), SpecError> {
    let mut seen: Vec<String> = Vec::new();

    for form in forms {
        let Some(parts) = syntax_to_list(form) else {
            return Err(fail(form, "expected a (KEY ...) form", None));
        };
        let Some(head_stx) = parts.first() else {
            return Err(fail(form, "expected a (KEY ...) form", None));
        };

        let head = syntax_to_datum(head_stx);
        if head.as_symbol() == Some("when") {
            continue;
        }

        let Some(name) = head.as_symbol() else {
            return Err(fail(
                head_stx,
                format!("unknown key '{}'", datum_display(&head)),
                None,
            ));
        };

        if !KNOWN_KEYS.contains(&name) {
            let suggestion = suggest_key(KNOWN_KEYS, name);
            return Err(fail(
                head_stx,
                format!("unknown key '{name}{suggestion}'"),
                None,
            ));
        }

        if seen.iter().any(|seen| seen.as_str() == name) {
            return Err(fail(
                head_stx,
                format!("duplicate field '{name}'"),
                None,
            ));
        }

        seen.push(name.to_string());
    }

    Ok(())
}

/// The field form for `key`, if it is present.
pub fn find_field<'a>(forms: &'a [Syntax], key: &str) -> Option<&'a Syntax> {
    for form in forms {
        let Some(parts) = syntax_to_list(form) else {
            continue;
        };
        let Some(head) = parts.first() else {
            continue;
        };
        if syntax_to_datum(head).as_symbol() == Some(key) {
            return Some(form);
        }
    }
    None
}

/// The field form for `key`, or a located error when it is missing.
pub fn need_field<'a>(
    forms: &'a [Syntax],
    key: &str,
    top: &Syntax,
) -> Result<&'a Syntax, SpecError> {
    find_field(forms, key)
        .ok_or_else(|| fail(top, format!("missing required field '{key}'"), None))
}

/// The arity-checked value forms of `form`.
pub fn field_args<'a>(
    form: &'a Syntax,
    n: usize,
    key: &str,
) -> Result<&'a [Syntax], SpecError> {
    let arity_error = || fail(form, format!("field '{key}' takes exactly {n} value"), None);

    let parts = syntax_to_list(form).ok_or_else(arity_error)?;
    let Some((_head, args)) = parts.split_first() else {
        return Err(arity_error());
    };
    if args.len() != n {
        return Err(arity_error());
    }
    Ok(args)
}

// ---------------------------------------------------------------------------
// Value converters

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    raw: String,
}

impl Version {
    pub fn new(raw: impl Into<String>) -> Self {
        Self { raw: raw.into() }
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

pub fn string_to_version(value: &str) -> Result<Version, SpecError> {
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        Err(version_error("version is empty or contains whitespace"))
    } else {
        Ok(Version::new(value))
    }
}

fn version_error(reason: &str) -> SpecError {
    SpecError {
        context: "version",
        phase: "parse",
        message: "invalid version",
        fields: vec![("reason".to_string(), reason.to_string())],
        hint: String::new(),
    }
}

/// Convert a version field, naming the value at its location when it is
/// not a version.
pub fn convert_version(stx: &Syntax) -> Result<Version, SpecError> {
    let value = syntax_to_datum(stx);
    let converted = match &value {
        Datum::String(text) => string_to_version(text),
        _ => Err(fail(stx, "version must be a string", None)),
    };
    converted.map_err(|_| fail(stx, format!("invalid version {}", datum_write(&value)), None))
}

/// Convert a commit-id field, refusing anything that does not pin a
/// source revision.
pub fn convert_commit(stx: &Syntax) -> Result<String, SpecError> {
    let value = syntax_to_datum(stx);
    if !source_pinned(&value) {
        return Err(fail(
            stx,
            format!(
                "[{}] not a commit id {}",
                security_rule_id(RULE_SOURCE_TRUST),
                datum_write(&value)
            ),
            Some(RULE_SOURCE_TRUST),
        ));
    }

    match value {
        Datum::String(text) => Ok(text),
        other => Ok(datum_display(&other)),
    }
}

fn source_pinned(datum: &Datum) -> bool {
    match datum {
        Datum::String(value) => is_commit_id(value),
        _ => false,
    }
}

fn is_commit_id(value: &str) -> bool {
    let length = value.len();
    (length == 40 || length == 64) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Convert a git-URL field, refusing invalid URLs with a located error.
pub fn convert_url(stx: &Syntax) -> Result<String, SpecError> {
    let value = syntax_to_datum(stx);
    let converted = match &value {
        Datum::String(url) => check_git_url(url).map(|()| url.clone()),
        _ => Err(fail(stx, "URL must be a string", None)),
    };

    converted.map_err(|error| {
        let reason = error.field("reason").unwrap_or("?");
        fail(
            stx,
            format!(
                "[{}] rejected git URL {} ({reason}",
                security_rule_id(RULE_ORIGIN),
                datum_write(&value)
            ),
            Some(RULE_ORIGIN),
        )
    })
}

pub fn check_git_url(url: &str) -> Result<(), SpecError> {
    if url.is_empty() {
        return Err(git_url_error("empty URL"));
    }
    if url.trim() != url || url.chars().any(char::is_whitespace) {
        return Err(git_url_error("URL contains whitespace"));
    }
    if !is_git_url(url) {
        return Err(git_url_error("not a git URL"));
    }
    Ok(())
}

fn git_url_error(reason: &str) -> SpecError {
    SpecError {
        context: "spec",
        phase: "read-spec",
        message: "invalid git URL",
        fields: vec![("reason".to_string(), reason.to_string())],
        hint: String::new(),
    }
}

fn is_git_url(url: &str) -> bool {
    if let Some((scheme, rest)) = url.split_once("://") {
        return !rest.is_empty()
            && matches!(
                scheme,
                "https" | "http" | "ssh" | "git" | "git+ssh" | "git+https" | "file"
            );
    }

    // scp-like syntax: user@host:path
    if let Some((host, path)) = url.split_once(':') {
        return !host.is_empty()
            && !path.is_empty()
            && !host.contains('/')
            && !path.starts_with("//");
    }

    false
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageName(String);

impl PackageName {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PackageName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub fn package_name(datum: &Datum) -> Option<PackageName> {
    match datum {
        Datum::Symbol(name) if valid_package_name(name) => Some(PackageName(name.clone())),
        _ => None,
    }
}

fn valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('-')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '+'))
}

/// Convert a package-name field, naming the value at its location when it
/// is invalid.
pub fn convert_name(stx: &Syntax) -> Result<PackageName, SpecError> {
    let value = syntax_to_datum(stx);
    package_name(&value).ok_or_else(|| {
        fail(
            stx,
            format!("invalid package name {}", datum_write(&value)),
            None,
        )
    })
}

// ---------------------------------------------------------------------------
// Suggestions

fn suggest_key(known: &[&str], key: &str) -> String {
    let mut best: Option<(usize, &str)> = None;

    for &candidate in known {
        let distance = edit_distance(key, candidate);
        let prefix = candidate.starts_with(key) || key.starts_with(candidate);
        if distance > 2 && !prefix {
            continue;
        }
        let score = if prefix { distance.min(1) } else { distance };
        if best.map_or(true, |(best_score, _)| score < best_score) {
            best = Some((score, candidate));
        }
    }

    match best {
        Some((_, candidate)) => format!(" (did you mean '{candidate}'?)"),
        None => String::new(),
    }
}

fn edit_distance(left: &str, right: &str) -> usize {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();

    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![0; right.len() + 1];

    for (i, left_ch) in left.iter().enumerate() {
        current[0] = i + 1;
        for (j, right_ch) in right.iter().enumerate() {
            let cost = if left_ch == right_ch { 0 } else { 1 };
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }

    previous[right.len()]
}
