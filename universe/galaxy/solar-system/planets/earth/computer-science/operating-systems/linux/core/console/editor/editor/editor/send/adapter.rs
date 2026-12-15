//! Agent session adapter.
//!
//! This module owns the session handle persisted between runs, forwards work
//! to an [`AgentClient`] implementation, and keeps every refusal in one shape.

use std::env;
use std::fmt;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

/// Name of the file that stores the current agent session handle.
pub const SESSION_FILE_NAME: &str = "agent-session";

const REFUSAL_KIND: &str = "err-no-agent";
const REFUSAL_WHO: &str = "opencode";
const REFUSAL_WHAT_TO_DO: &str =
    "attach an agent first: the agent boundary is the one way to reach one";
const NO_SESSION: &str = "no session is open: attach an agent first";
const STOPPED: &str =
    "the stop switch is thrown: every agent session for this project stops";
const NO_BUNDLE: &str = "there is no bundle to send";

// ---------------------------------------------------------------------------
// Values exchanged with a client
// ---------------------------------------------------------------------------

/// An opaque agent session handle.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Handle(String);

impl Handle {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_inner(self) -> String {
        self.0
    }
}

impl fmt::Display for Handle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for Handle {
    type Err = std::convert::Infallible;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(value.to_owned()))
    }
}

/// The payload the adapter knows how to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    text: String,
}

impl Bundle {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

impl From<String> for Bundle {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl From<&str> for Bundle {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Message(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reply(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event(pub String);

/// Everything one turn of an agent session produces.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Turn {
    pub events: Vec<Event>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestId(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decision(pub String);

impl Decision {
    pub fn allow() -> Self {
        Self("allow".to_owned())
    }

    pub fn deny() -> Self {
        Self("deny".to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The versions this adapter is pinned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pins {
    pub boundary: String,
    pub agent: String,
}

/// A structured refusal, in the shape every caller already understands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: &'static str,
    pub who: &'static str,
    pub what: String,
    pub what_to_do: &'static str,
}

impl fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.who, self.what)
    }
}

// ---------------------------------------------------------------------------
// Process-wide switch
// ---------------------------------------------------------------------------

/// A switch that stops every agent session for this project.
#[derive(Debug, Default)]
pub struct StopSwitch(AtomicBool);

impl StopSwitch {
    pub const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    pub fn is_thrown(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    pub fn throw(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }

    pub fn set(&self, thrown: bool) {
        self.0.store(thrown, Ordering::SeqCst);
    }
}

static STOP_SWITCH: StopSwitch = StopSwitch::new();

pub fn stop_switch() -> &'static StopSwitch {
    &STOP_SWITCH
}

pub fn stopped() -> bool {
    stop_switch().is_thrown()
}

pub fn set_stopped(stopped: bool) {
    stop_switch().set(stopped);
}

// ---------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------

/// The directory holding this adapter's state.
///
/// `OMALOUNCHER_STATE_DIR` wins when it is set, then the usual XDG state
/// location, with a temporary directory as the last resort.
pub fn state_dir() -> PathBuf {
    if let Some(directory) = env::var_os("OMALOUNCHER_STATE_DIR") {
        return PathBuf::from(directory);
    }
    if let Some(directory) = env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(directory).join("omalauncher");
    }
    if let Some(home) = env::var_os("HOME") {
        return PathBuf::from(home).join(".local/state/omalauncher");
    }
    env::temp_dir().join("omalauncher")
}

pub fn session_file() -> PathBuf {
    state_dir().join(SESSION_FILE_NAME)
}

pub fn ensure_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

/// Read the saved handle, if there is one.
pub fn read_handle() -> io::Result<Option<Handle>> {
    let file = match fs::File::open(session_file()) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    let mut line = String::new();
    BufReader::new(file).read_line(&mut line)?;
    let text = line.trim();
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(Handle::new(text)))
    }
}

/// Save a handle, replacing any previous one.
pub fn write_handle(handle: &Handle) -> io::Result<()> {
    let directory = state_dir();
    ensure_dir(&directory)?;
    fs::write(directory.join(SESSION_FILE_NAME), handle.as_str())
}

/// Drop the saved handle.
pub fn forget_handle() -> io::Result<()> {
    match fs::remove_file(session_file()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// The version of the agent boundary this build speaks.
pub fn boundary_version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION
        .get_or_init(|| {
            env::var("AGENT_BOUNDARY_VERSION").unwrap_or_else(|_| "unknown".to_owned())
        })
        .as_str()
}

// ---------------------------------------------------------------------------
// Client boundary
// ---------------------------------------------------------------------------

/// Everything the adapter needs from an agent client.
pub trait AgentClient {
    /// The stream of events a subscription produces.
    type Feed;

    fn open(&mut self) -> Result<Handle, Refusal>;

    fn deliver(&mut self, handle: &Handle, text: &str) -> Result<Message, Refusal>;

    fn open_feed(&mut self) -> Self::Feed;

    fn turn(&mut self, feed: &mut Self::Feed, handle: &Handle) -> Result<Turn, Refusal>;

    fn reply(
        &mut self,
        handle: &Handle,
        request_id: &RequestId,
        decision: &Decision,
    ) -> Result<Reply, Refusal>;

    fn cancel(&mut self, handle: &Handle) -> Result<(), Refusal>;

    fn end(&mut self, handle: &Handle) -> Result<(), Refusal>;

    fn version(&self) -> String;
}

/// A failed adapter operation.
#[derive(Debug)]
pub enum AdapterError {
    Io(io::Error),
    Refused(Refusal),
}

impl From<io::Error> for AdapterError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for AdapterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Refused(refusal) => write!(formatter, "{refusal}"),
        }
    }
}

impl std::error::Error for AdapterError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Refused(_) => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Adapter operations
// ---------------------------------------------------------------------------

/// Attach to the saved session, or open a new one and save its handle.
pub fn attach<C: AgentClient>(client: &mut C) -> Result<Handle, AdapterError> {
    if let Some(existing) = read_handle()? {
        return Ok(existing);
    }

    match client.open() {
        Ok(handle) => {
            write_handle(&handle)?;
            Ok(handle)
        }
        Err(refusal) => Err(AdapterError::Refused(refusal)),
    }
}

/// Send a bundle through an attached session.
pub fn deliver<C: AgentClient>(
    client: &mut C,
    handle: Option<&Handle>,
    bundle: Option<&Bundle>,
) -> Result<Message, Refusal> {
    if stopped() {
        return Err(refusal(STOPPED));
    }

    let Some(bundle) = bundle else {
        return Err(refusal(NO_BUNDLE));
    };

    let Some(handle) = handle else {
        return Err(refusal(NO_SESSION));
    };

    let text = redact_text(bundle.text());
    client.deliver(handle, &text)
}

/// Open the event feed of a session.
pub fn subscribe<C: AgentClient>(client: &mut C) -> C::Feed {
    client.open_feed()
}

/// Read one turn from a feed.
pub fn events<C: AgentClient>(
    client: &mut C,
    handle: Option<&Handle>,
    feed: &mut C::Feed,
) -> Result<Turn, Refusal> {
    let Some(handle) = handle else {
        return Err(refusal(NO_SESSION));
    };

    client.turn(feed, handle)
}

/// Answer a permission request.
pub fn answer_permission<C: AgentClient>(
    client: &mut C,
    handle: Option<&Handle>,
    request_id: &RequestId,
    decision: &Decision,
) -> Result<Reply, Refusal> {
    if stopped() {
        return Err(refusal(STOPPED));
    }

    let Some(handle) = handle else {
        return Err(refusal(NO_SESSION));
    };

    client.reply(handle, request_id, decision)
}

/// Cancel the current work in a session.
pub fn cancel<C: AgentClient>(
    client: &mut C,
    handle: Option<&Handle>,
) -> Result<(), Refusal> {
    let Some(handle) = handle else {
        return Err(refusal(NO_SESSION));
    };

    client.cancel(handle)
}

/// End a session and forget its saved handle.
///
/// The handle is forgotten whether or not the client could end the session
/// cleanly, so a dead session is never attached to twice.
pub fn end_session<C: AgentClient>(
    client: &mut C,
    handle: Option<&Handle>,
) -> Result<(), AdapterError> {
    let Some(handle) = handle else {
        return Err(AdapterError::Refused(refusal(NO_SESSION)));
    };

    let ended = client.end(handle);
    forget_handle()?;
    ended.map_err(AdapterError::Refused)
}

/// The versions this adapter and its client are pinned to.
pub fn pins<C: AgentClient>(client: &C) -> Pins {
    Pins {
        boundary: boundary_version().to_owned(),
        agent: client.version(),
    }
}

/// Build a refusal with the fields every caller expects.
pub fn refusal(what: &str) -> Refusal {
    Refusal {
        kind: REFUSAL_KIND,
        who: REFUSAL_WHO,
        what: what.to_owned(),
        what_to_do: REFUSAL_WHAT_TO_DO,
    }
}

// ---------------------------------------------------------------------------
// Redaction
// ---------------------------------------------------------------------------

const REDACTED: &str = "[REDACTED]";

/// Prefixes that introduce a credential.
const SECRET_PREFIXES: &[&str] = &[
    "sk-ant-",
    "sk-",
    "github_pat_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxr-",
    "xoxs-",
    "AIza",
    "AKIA",
    "ASIA",
    "eyJ",
];

/// Names whose values are credentials. Longer names come first so that
/// `access_token` wins over `token` at the same position.
const SECRET_KEYS: &[&str] = &[
    "proxy-authorization",
    "authorization",
    "set-cookie",
    "client_secret",
    "refresh_token",
    "access_token",
    "auth_token",
    "private_key",
    "credentials",
    "credential",
    "session_id",
    "api_key",
    "api-key",
    "apikey",
    "password",
    "passwd",
    "secret",
    "cookie",
    "session",
    "bearer",
    "id_token",
    "token",
];

/// Hide credentials and other secrets in text that leaves the process.
pub fn redact_text(text: &str) -> String {
    let text = redact_private_key_blocks(text);
    let text = redact_authorization_schemes(&text);
    let text = redact_prefixed_tokens(&text);
    redact_key_values(&text)
}

fn redact_private_key_blocks(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut in_block = false;

    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(|character| character == '\n' || character == '\r');
        let ended_with_newline = line.ends_with('\n');

        if in_block {
            if trimmed.starts_with("-----END ") && trimmed.contains("PRIVATE KEY") {
                in_block = false;
                output.push_str(trimmed);
                if ended_with_newline {
                    output.push('\n');
                }
            }
            continue;
        }

        if trimmed.starts_with("-----BEGIN ") && trimmed.contains("PRIVATE KEY") {
            in_block = true;
            output.push_str(trimmed);
            if ended_with_newline {
                output.push('\n');
            }
            output.push_str(REDACTED);
            if ended_with_newline {
                output.push('\n');
            }
            continue;
        }

        output.push_str(line);
    }

    output
}

fn redact_authorization_schemes(text: &str) -> String {
    let mut output = text.to_owned();
    for scheme in ["Bearer", "Basic"] {
        output = redact_after_scheme(&output, scheme);
    }
    output
}

fn redact_after_scheme(text: &str, scheme: &str) -> String {
    let needle = format!("{scheme} ");
    let needle_lower = needle.to_ascii_lowercase();
    let mut output = String::with_capacity(text.len());
    let mut rest = text;

    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(position) = lower.find(&needle_lower) else {
            output.push_str(rest);
            break;
        };

        output.push_str(&rest[..position]);
        output.push_str(&rest[position..position + needle.len()]);

        let after = &rest[position + needle.len()..];
        let end = after
            .char_indices()
            .take_while(|(_, character)| {
                !character.is_whitespace()
                    && !matches!(*character, '"' | '\'' | ',' | ';' | '}' | ']')
            })
            .map(|(index, character)| index + character.len_utf8())
            .last()
            .unwrap_or(0);

        if end == 0 {
            rest = after;
        } else {
            output.push_str(REDACTED);
            rest = &after[end..];
        }
    }

    output
}

fn redact_prefixed_tokens(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;

    loop {
        let mut earliest: Option<(usize, &'static str)> = None;
        for &prefix in SECRET_PREFIXES {
            if let Some(position) = rest.find(prefix) {
                if earliest.map_or(true, |(best, _)| position < best) {
                    earliest = Some((position, prefix));
                }
            }
        }

        let Some((position, prefix)) = earliest else {
            output.push_str(rest);
            break;
        };

        output.push_str(&rest[..position]);
        let after = &rest[position + prefix.len()..];
        let end = after
            .char_indices()
            .take_while(|(_, character)| {
                character.is_ascii_alphanumeric()
                    || matches!(*character, '-' | '_' | '.' | '+')
            })
            .map(|(index, character)| index + character.len_utf8())
            .last()
            .unwrap_or(0);

        output.push_str(prefix);
        if end >= 8 {
            output.push_str(REDACTED);
            rest = &after[end..];
        } else {
            rest = after;
        }
    }

    output
}

fn redact_key_values(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;

    while cursor < bytes.len() {
        let mut found: Option<(usize, usize)> = None;

        for &key in SECRET_KEYS {
            let mut search = cursor;
            while let Some(relative) = lower[search..].find(key) {
                let start = search + relative;
                let end = start + key.len();
                let before_ok =
                    start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
                let after_ok =
                    end == bytes.len() || !bytes[end].is_ascii_alphanumeric();

                if before_ok && after_ok {
                    if found.map_or(true, |(best, _)| start < best) {
                        found = Some((start, end));
                    }
                    break;
                }

                search = end;
            }
        }

        let Some((_, key_end)) = found else {
            output.push_str(&text[cursor..]);
            break;
        };

        output.push_str(&text[cursor..key_end]);
        let mut index = key_end;

        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }

        // A quoted key: `"token": ...`.
        if index < bytes.len() && matches!(bytes[index], b'"' | b'\'') {
            index += 1;
            while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
                index += 1;
            }
        }

        if index >= bytes.len() || !matches!(bytes[index], b':' | b'=') {
            cursor = key_end;
            continue;
        }

        index += 1;
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }

        let quote = if index < bytes.len() && matches!(bytes[index], b'"' | b'\'') {
            let quote = bytes[index];
            index += 1;
            Some(quote)
        } else {
            None
        };

        let value_start = index;

        if let Some(quote) = quote {
            while index < bytes.len()
                && bytes[index] != quote
                && bytes[index] != b'\n'
            {
                index += 1;
            }
        } else {
            while index < bytes.len()
                && !matches!(
                    bytes[index],
                    b',' | b';'
                        | b'}'
                        | b']'
                        | b'\n'
                        | b'\r'
                        | b' '
                        | b'\t'
                        | b'"'
                        | b'\''
                )
            {
                index += 1;
            }
        }

        if index > value_start {
            output.push_str(&text[key_end..value_start]);
            output.push_str(REDACTED);
            cursor = index;
        } else {
            cursor = key_end;
        }
    }

    output
}
