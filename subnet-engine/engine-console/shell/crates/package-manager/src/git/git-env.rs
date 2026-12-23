//! git-env.rs -- git URL validation (pure). Called at spec-read time
//! (file:line:col errors) AND again at the backend boundary (S-1).

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

// ---------------------------------------------------------------------------
// Security rules

/// A security promise a URL can break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityRule {
    /// The URL is outside the origin allowlist.
    Origin,
    /// The URL carries an embedded credential.
    CredentialSafe,
}

/// The allowlist rule: the URL's origin is not allowed.
pub const RULE_ORIGIN: SecurityRule = SecurityRule::Origin;

/// The credential rule: the URL embeds a password.
pub const RULE_CREDENTIAL_SAFE: SecurityRule = SecurityRule::CredentialSafe;

impl SecurityRule {
    /// The rule's name, as diagnostics print it.
    pub fn name(self) -> &'static str {
        match self {
            SecurityRule::Origin => "origin",
            SecurityRule::CredentialSafe => "credential-safe",
        }
    }
}

impl fmt::Display for SecurityRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

// ---------------------------------------------------------------------------
// Errors

/// The kind of a state error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A value broke the specification.
    Spec,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::Spec => f.write_str("spec"),
        }
    }
}

/// An error carrying the fields and the rule that produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateError {
    /// What kind of error this is.
    pub kind: ErrorKind,
    /// The function that refused the value.
    pub function: &'static str,
    /// The human-readable message.
    pub message: String,
    /// Extra key/value context.
    pub fields: Vec<(String, String)>,
    /// The rule that was broken, when one applies.
    pub rule: Option<SecurityRule>,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} error in {}: {}",
            self.kind, self.function, self.message
        )?;
        for (key, value) in &self.fields {
            write!(f, "\n  {key}: {value}")?;
        }
        if let Some(rule) = self.rule {
            write!(f, "\n  rule: {rule}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Build a [`StateError`]; the Rust counterpart of raising one.
pub fn raise_state_error(
    kind: ErrorKind,
    function: &'static str,
    message: impl Into<String>,
    fields: Vec<(String, String)>,
    rule: Option<SecurityRule>,
) -> StateError {
    StateError {
        kind,
        function,
        message: message.into(),
        fields,
        rule,
    }
}

// ---------------------------------------------------------------------------
// Configuration and entry point

/// Tests may enable file:// URLs; production never does (default false).
static ALLOW_FILE_URLS: AtomicBool = AtomicBool::new(false);

/// Whether file:// URLs are currently allowed.
pub fn current_allow_file_urls() -> bool {
    ALLOW_FILE_URLS.load(Ordering::SeqCst)
}

/// Allow or refuse file:// URLs (tests only).
pub fn set_current_allow_file_urls(allow: bool) {
    ALLOW_FILE_URLS.store(allow, Ordering::SeqCst);
}

/// Check `url`: `Ok(())` inside the allowlist, otherwise a spec error.
///
/// The problem travels with the RULE that found it, so the refusal names
/// the promise it broke instead of only the shape it disliked.
pub fn check_git_url(url: &str) -> Result<(), StateError> {
    match url_problem(url) {
        Some((reason, rule)) => Err(raise_state_error(
            ErrorKind::Spec,
            "check-git-url",
            "rejected git URL",
            vec![
                ("url".to_string(), url.to_string()),
                ("reason".to_string(), reason),
            ],
            Some(rule),
        )),
        None => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Allowlist (D-006 git only, D-011 vault promise)

/// Why `url` is not an allowed git URL, and the rule it broke.
///
/// WHY one value and not two: which rule matched and why are the same
/// decision, so a second lookup could drift from the first. Every shape
/// problem here is `RULE_ORIGIN` -- the allowlist IS the origin rule, and
/// `origin_allowed` refuses the same strings -- and an authority carrying a
/// password is `RULE_CREDENTIAL_SAFE`, which is a different promise broken.
/// The reason strings stay exactly as they were.
fn url_problem(url: &str) -> Option<(String, SecurityRule)> {
    if url.is_empty() {
        Some(("empty URL".to_string(), RULE_ORIGIN))
    } else if url.chars().any(is_url_whitespace) {
        Some(("whitespace in URL".to_string(), RULE_ORIGIN))
    } else if url.starts_with('-') {
        Some(("starts with - (option injection)".to_string(), RULE_ORIGIN))
    } else if has_double_colon_transport(url) {
        Some((
            "double-colon transports (like ext::) not allowed".to_string(),
            RULE_ORIGIN,
        ))
    } else if url.starts_with("https://") {
        authority_problem(url, "https://")
    } else if url.starts_with("ssh://") {
        authority_problem(url, "ssh://")
    } else if url.starts_with("file://") {
        // S-01: the test escape is explicit, never environmental.
        if origin_allowed(url, current_allow_file_urls()) {
            None
        } else {
            Some(("file URLs are test-only".to_string(), RULE_ORIGIN))
        }
    } else if is_scp_like(url) {
        None
    } else if has_scheme(url) {
        Some((
            "scheme not allowed (https, ssh, scp-like, or test file only)".to_string(),
            RULE_ORIGIN,
        ))
    } else {
        Some(("unrecognized URL shape".to_string(), RULE_ORIGIN))
    }
}

/// A problem with the authority of `url`, or `None` when it carries no
/// password.
///
/// S-01: the shape of "has a password" is the policy's question, and the
/// rule it breaks is the credential one, not origin.
///
/// The scheme prefix is part of the caller's vocabulary; the authority parse
/// does not need it.
fn authority_problem(url: &str, _scheme_prefix: &str) -> Option<(String, SecurityRule)> {
    if credential_safe(url) {
        None
    } else {
        Some((
            "embedded password in URL (S-8)".to_string(),
            RULE_CREDENTIAL_SAFE,
        ))
    }
}

/// Whether `url`'s origin is allowed.
///
/// File URLs are allowed only when the caller explicitly enables them for
/// tests; every other origin is already narrowed by [`url_problem`].
fn origin_allowed(url: &str, allow_file_urls: bool) -> bool {
    if url.starts_with("file://") {
        allow_file_urls
    } else {
        true
    }
}

/// Whether `url` carries no embedded password in its authority.
fn credential_safe(url: &str) -> bool {
    let rest = match url.find("://") {
        Some(index) => &url[index + 3..],
        None => url,
    };
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    match authority.rsplit_once('@') {
        Some((user_info, _host)) => !user_info.contains(':'),
        None => true,
    }
}

// ---------------------------------------------------------------------------
// URL shape helpers

/// Characters allowed in a URL scheme or transport name.
fn is_transport_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')
}

/// Characters allowed in the user and host parts of an scp-like address.
fn is_host_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')
}

/// The whitespace characters the original URL check refuses.
fn is_url_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n')
}

/// `^[a-zA-Z0-9+.-]*::`
fn has_double_colon_transport(url: &str) -> bool {
    match url.find("::") {
        Some(index) => url[..index].chars().all(is_transport_char),
        None => false,
    }
}

/// Byte length of the leading scheme, if `url` starts with one.
fn scheme_prefix_len(url: &str) -> Option<usize> {
    let mut chars = url.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let mut end = first.len_utf8();
    for (index, c) in chars {
        if is_transport_char(c) {
            end = index + c.len_utf8();
        } else {
            break;
        }
    }
    Some(end)
}

/// `^[a-zA-Z][a-zA-Z0-9+.-]*://`
fn has_scheme(url: &str) -> bool {
    match scheme_prefix_len(url) {
        Some(end) => url[end..].starts_with("://"),
        None => false,
    }
}

/// `^[A-Za-z0-9._-]+@[A-Za-z0-9._-]+:`
fn is_scp_like(url: &str) -> bool {
    let at = match url.find('@') {
        Some(at) => at,
        None => return false,
    };
    let user = &url[..at];
    if user.is_empty() || !user.chars().all(is_host_char) {
        return false;
    }
    let rest = &url[at + 1..];
    let host_len = rest.chars().take_while(|c| is_host_char(*c)).count();
    host_len > 0 && rest[host_len..].starts_with(':')
}
