//! version.rs -- versions as labels with numeric compare where needed. Pure, no I/O.

use std::fmt;

// ---------------------------------------------------------------------------
// Errors

/// The error raised for invalid spec input, matching the launcher's
/// `raise-state-error 'spec` convention.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecError {
    pub kind: &'static str,
    pub procedure: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

impl SpecError {
    pub fn new(
        kind: &'static str,
        procedure: &'static str,
        message: impl Into<String>,
        fields: Vec<(String, String)>,
    ) -> Self {
        Self {
            kind,
            procedure,
            message: message.into(),
            fields,
        }
    }
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} ({})", self.kind, self.message, self.procedure)?;
        for (key, value) in &self.fields {
            write!(f, " {key}={value}")?;
        }
        Ok(())
    }
}

impl std::error::Error for SpecError {}

// ---------------------------------------------------------------------------
// Data and parsing

/// A version: the original text, printed verbatim, plus its dotted numeric
/// components when it is numeric.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    /// The original text, printed verbatim.
    pub text: String,
    /// `None` when label-only.
    pub numbers: Option<Vec<u64>>,
}

impl Version {
    pub fn new(text: impl Into<String>, numbers: Option<Vec<u64>>) -> Self {
        Self {
            text: text.into(),
            numbers,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn numbers(&self) -> Option<&[u64]> {
        self.numbers.as_deref()
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// All chars ASCII digits, at least one.
fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Dotted numerics like "2.9.1" or date-based "20250115.1432".
fn parse_numbers(s: &str) -> Option<Vec<u64>> {
    if s.is_empty() {
        return None;
    }
    let mut numbers = Vec::new();
    for part in s.split('.') {
        if !all_digits(part) {
            return None;
        }
        numbers.push(part.parse::<u64>().ok()?);
    }
    Some(numbers)
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// Plain labels like "main" (never "", never "1..2").
fn valid_label(s: &str) -> bool {
    let Some(first) = s.chars().next() else {
        return false;
    };
    let last = s.chars().last().unwrap();
    name_char(first)
        && name_char(last)
        && s.chars()
            .all(|c| name_char(c) || matches!(c, '.' | '_' | '-'))
        && !s.contains("..")
}

/// any -> boolean: whether the text parses as a version.
pub fn version(s: &str) -> bool {
    string_to_version(s).is_ok()
}

/// Parse a version. Bad input returns a `SpecError` of kind `spec` carrying
/// the offending string.
pub fn string_to_version(s: &str) -> Result<Version, SpecError> {
    if let Some(numbers) = parse_numbers(s) {
        return Ok(Version::new(s, Some(numbers)));
    }
    if valid_label(s) {
        return Ok(Version::new(s, None));
    }
    Err(SpecError::new(
        "spec",
        "string->version",
        "invalid version",
        vec![("value".to_string(), s.to_string())],
    ))
}

/// The original text verbatim.
pub fn version_to_string(v: &Version) -> &str {
    &v.text
}

// ---------------------------------------------------------------------------
// Ordering: numeric where both numeric (missing components count as 0,
// so "1.0" == "1.0.0"); numeric sorts before labels; labels by string order.

fn compare_numbers(na: &[u64], nb: &[u64]) -> i32 {
    let len = na.len().max(nb.len());
    for i in 0..len {
        let a = na.get(i).copied().unwrap_or(0);
        let b = nb.get(i).copied().unwrap_or(0);
        if a < b {
            return -1;
        }
        if a > b {
            return 1;
        }
    }
    0
}

/// Compare two versions, returning -1, 0 or 1.
pub fn version_compare(a: &Version, b: &Version) -> i32 {
    match (&a.numbers, &b.numbers) {
        (Some(na), Some(nb)) => compare_numbers(na, nb),
        (None, None) => match a.text.as_str().cmp(b.text.as_str()) {
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Greater => 1,
        },
        (Some(_), None) => -1,
        (None, Some(_)) => 1,
    }
}

pub fn version_eq(a: &Version, b: &Version) -> bool {
    version_compare(a, b) == 0
}

pub fn version_lt(a: &Version, b: &Version) -> bool {
    version_compare(a, b) == -1
}

pub fn version_gt(a: &Version, b: &Version) -> bool {
    version_compare(a, b) == 1
}

pub fn version_le(a: &Version, b: &Version) -> bool {
    version_compare(a, b) != 1
}

pub fn version_ge(a: &Version, b: &Version) -> bool {
    version_compare(a, b) != -1
}

/// D-007 exact: equality only.
pub fn version_matches(constraint: &Version, candidate: &Version) -> bool {
    version_eq(constraint, candidate)
}
