//! One job: what the boundary sends unasked — a document parsed, a document
//! changed — and the errors that come with them.
//!
//! An answer is asked for; a notice is not. The host is typing, the tree
//! changes, and the boundary says so on its own — there is no call to wait for
//! and no document anybody requested. One event is one notice document, and a
//! document holding two events would ask the reader to tell them apart by
//! counting, which this shape never does.
//!
//! The errors here are the same `stray-text` errors the `check` command prints,
//! each with its line number, and they carry no address: a notice can arrive
//! for a document whose tree was never built, and an address exists only when a
//! tree does. The line number is the position a reader can act on, and it is
//! what `check` has always given.
//!
//! ```text
//!   RUNFILE-NOTICE 1
//!   file "<path>"
//!   notice <kind> "<what>" "<detail>"
//!   error <kind> <line> "<what>" "<whatToDo>"
//!   end
//! ```
//!
//! The kind is one of the two words named below, and a third is refused rather
//! than carried: a host meeting a kind it does not know must hear that the
//! shapes differ instead of reading a line that means nothing. The header is a
//! version of its own, separate from the answer document's, because the two
//! shapes change for different reasons and a reader must be able to refuse one
//! without refusing the other.
//!
//! This file needs the quoting rule and nothing else — no model, no meaning
//! side. A host may read a notice with this file and the contract alone (rule
//! 14).

use std::fmt;

/// The version line of this shape, separate from the answer document's.
pub const NOTICE_HEADER: &str = "RUNFILE-NOTICE 1";

/// One unasked event's kind.
///
/// The two words an unasked event may be. A third is not added here without a
/// root decision: the vocabulary is the owner's, and this file only names the
/// two the boundary already speaks (the README, "report the new parse and its
/// errors").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeKind {
    /// A document was parsed.
    Parsed,
    /// A document changed.
    DidChange,
}

impl NoticeKind {
    /// The word this kind is written as.
    pub fn as_str(self) -> &'static str {
        match self {
            NoticeKind::Parsed => "parsed",
            NoticeKind::DidChange => "did-change",
        }
    }

    /// The kind a word names, or `None` for a word this boundary does not speak.
    pub fn from_word(word: &str) -> Option<NoticeKind> {
        match word {
            "parsed" => Some(NoticeKind::Parsed),
            "did-change" => Some(NoticeKind::DidChange),
            _ => None,
        }
    }
}

impl fmt::Display for NoticeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The two words an unasked event may be, in the order they are announced.
pub const NOTICE_KINDS: [NoticeKind; 2] = [NoticeKind::Parsed, NoticeKind::DidChange];

/// The kinds as the document names them, `(parsed did-change)`, for messages.
fn notice_kinds_text() -> String {
    let words: Vec<&str> = NOTICE_KINDS.iter().map(|kind| kind.as_str()).collect();
    format!("({})", words.join(" "))
}

/// One unasked event: what happened and the detail that makes it useful.
///
/// For `parsed`, the counts the editor shows; for `did-change`, the lines that
/// moved. `detail` is given every time, as `""` when there is nothing more to
/// say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub what: String,
    pub detail: String,
}

/// One error that came with the event.
///
/// The kind the `check` command prints, the line it is on, what is wrong, and
/// what the reader may do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeError {
    pub kind: String,
    pub line: i64,
    pub what: String,
    pub what_to_do: String,
}

/// A notice document that was read.
///
/// The file it is about, the event, and every error sent with it, in the order
/// they were sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notices {
    pub file: String,
    pub event: Notice,
    pub errors: Vec<NoticeError>,
}

/// The error a reader of this shape raises: which vocabulary it belongs to,
/// which file raised it, and what to tell the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaiseErr {
    pub kind: &'static str,
    pub file: &'static str,
    pub message: String,
}

impl fmt::Display for RaiseErr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RaiseErr {}

/// raise-err builds the error a notice reader raises.
fn raise_err(kind: &'static str, file: &'static str, message: String) -> RaiseErr {
    RaiseErr {
        kind,
        file,
        message,
    }
}

/// notice-document prints one event, with its errors, as the frozen text.
pub fn notice_document(n: &Notices) -> String {
    let mut out = String::new();
    out.push_str(NOTICE_HEADER);
    out.push('\n');
    out.push_str(&format!("file {}\n", quoted_field(&n.file)));
    out.push_str(&format!(
        "notice {} {} {}\n",
        n.event.kind,
        quoted_field(&n.event.what),
        quoted_field(&n.event.detail)
    ));
    for error in &n.errors {
        out.push_str(&notice_error_text(error));
    }
    out.push_str("end\n");
    out
}

/// notice-error-text prints one error line: the same things `check` prints, and
/// nothing more.
///
/// It is not the `line` field the `NoticeError` struct already brings in: that
/// one answers the line number, and a reader must never have to ask which of
/// the two a line of this file means.
fn notice_error_text(e: &NoticeError) -> String {
    format!(
        "error {} {} {} {}\n",
        e.kind,
        e.line,
        quoted_field(&e.what),
        quoted_field(&e.what_to_do)
    )
}

/// read-notices reads a notice document back.
///
/// It refuses a version it does not know, a kind it does not speak, an error
/// with nothing to do about it, a document with no event and a document with no
/// `end` line — the same doors the answer reader opens, and for the same
/// reasons: a reader must never skip a line it does not understand.
pub fn read_notices(text: &str) -> Result<Notices, RaiseErr> {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.first().copied() != Some(NOTICE_HEADER) {
        return Err(raise_err(
            "notices",
            "notices.rs",
            format!(
                "the notice does not start with {}, so this reader does not know its shape; ask the host for a notice of the shape {} names, and compare the version lines first",
                NOTICE_HEADER, NOTICE_HEADER
            ),
        ));
    }

    let mut file_path: Option<String> = None;
    let mut event: Option<Notice> = None;
    let mut errors: Vec<NoticeError> = Vec::new();
    let mut ended = false;

    for raw in &lines[1..] {
        if ended {
            break;
        }
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if line == "end" {
            ended = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix("file ") {
            file_path = Some(unquoted_field(rest.trim()));
            continue;
        }
        if line.starts_with("notice ") {
            event = Some(read_notice_line(line)?);
            continue;
        }
        if line.starts_with("error ") {
            errors.push(read_notice_error_line(line)?);
            continue;
        }
        return Err(raise_err(
            "notices",
            "notices.rs",
            format!(
                "the notice holds a line this shape does not define ({}); a reader must not skip a line it does not know — ask the host for a notice of the shape {} names",
                line, NOTICE_HEADER
            ),
        ));
    }

    if !ended {
        return Err(raise_err(
            "notices",
            "notices.rs",
            "the notice has no end line, so it is truncated and half an event would be read; read the whole line the host wrote, and ask again if it stops".to_string(),
        ));
    }

    let event = match event {
        Some(event) => event,
        None => {
            return Err(raise_err(
                "notices",
                "notices.rs",
                format!(
                    "the notice carries no notice line, so nothing was announced; ask the host to send a notice of one of the kinds {}, or to send nothing at all",
                    notice_kinds_text()
                ),
            ))
        }
    };

    Ok(Notices {
        file: file_path.unwrap_or_default(),
        event,
        errors,
    })
}

/// read-notice-line reads `notice <kind> "<what>" "<detail>"` and refuses a
/// kind this boundary does not speak.
fn read_notice_line(line: &str) -> Result<Notice, RaiseErr> {
    let parts = split_fields(line);
    if parts.len() != 4 {
        return Err(refuse_fields(line, &parts, &["kind", "what", "detail"]));
    }
    let kind_text = &parts[1];
    let kind = match NoticeKind::from_word(kind_text) {
        Some(kind) => kind,
        None => {
            let kinds = notice_kinds_text();
            return Err(raise_err(
                "notices",
                "notices.rs",
                format!(
                    "{} is not a kind this boundary announces ({}); the shapes differ — ask the host which kinds it speaks, and send one of {}",
                    kind_text, kinds, kinds
                ),
            ));
        }
    };
    Ok(Notice {
        kind,
        what: unquoted_field(&parts[2]),
        detail: unquoted_field(&parts[3]),
    })
}

/// read-notice-error-line reads `error <kind> <line> "<what>" "<whatToDo>"` and
/// refuses an error that arrives with nothing to do about.
fn read_notice_error_line(line: &str) -> Result<NoticeError, RaiseErr> {
    let parts = split_fields(line);
    if parts.len() != 5 {
        return Err(refuse_fields(
            line,
            &parts,
            &["kind", "line", "what", "what-to-do"],
        ));
    }
    let what = unquoted_field(&parts[3]);
    let what_to_do = unquoted_field(&parts[4]);
    if what.is_empty() || what_to_do.is_empty() {
        return Err(raise_err(
            "notices",
            "notices.rs",
            format!(
                "the {} error on line {} arrives with what {} and what to do {}; an error that cannot say what to do is not an error yet — send both, or leave the line out",
                parts[1], parts[2], what, what_to_do
            ),
        ));
    }
    Ok(NoticeError {
        kind: parts[1].clone(),
        line: field_number(line, &parts[2], "line")?,
        what,
        what_to_do,
    })
}

/// refuse-fields says a line does not hold the fields the shape freezes, and
/// what to do about it.
fn refuse_fields(line: &str, parts: &[String], fields: &[&str]) -> RaiseErr {
    raise_err(
        "notices",
        "notices.rs",
        format!(
            "{} holds {} fields where the shape names ({}); a field is missing or an extra one arrived — send a notice of the shape {} names",
            line,
            parts.len(),
            fields.join(" "),
            NOTICE_HEADER
        ),
    )
}

/// field-number reads a field that must hold a whole number.
///
/// A field that is not a number is a broken shape, not a zero: 0 means "not
/// known" and is only ever written on purpose.
fn field_number(line: &str, field: &str, what: &str) -> Result<i64, RaiseErr> {
    match field.parse::<i64>() {
        Ok(n) => Ok(n),
        Err(_) => Err(raise_err(
            "notices",
            "notices.rs",
            format!(
                "{} is {} in {} where the shape says a whole number — write the field as a number, and send a notice of the shape {} names",
                what, field, line, NOTICE_HEADER
            ),
        )),
    }
}

/// quoted-field writes one field as a quoted word: the quotes around it, and
/// the escapes that let a field hold quotes, backslashes or line breaks.
fn quoted_field(field: &str) -> String {
    let mut out = String::with_capacity(field.len() + 2);
    out.push('"');
    for c in field.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// unquoted-field reads back what quoted-field wrote: a quoted word loses its
/// quotes and its escapes, and anything else is taken as it stands.
fn unquoted_field(field: &str) -> String {
    match field
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        Some(inner) => unescape(inner),
        None => field.to_string(),
    }
}

/// unescape turns the escapes quoted-field writes back into their characters.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// split-fields cuts one line into fields: words separated by whitespace,
/// where a field in quotes keeps its quotes and may hold spaces.
fn split_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut in_field = false;
    let mut quoted = false;
    let mut escaped = false;

    for c in line.chars() {
        if escaped {
            current.push(c);
            escaped = false;
            in_field = true;
            continue;
        }
        if quoted {
            current.push(c);
            if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quoted = false;
            }
            continue;
        }
        if c == '"' {
            current.push(c);
            quoted = true;
            in_field = true;
        } else if c.is_whitespace() {
            if in_field {
                fields.push(std::mem::take(&mut current));
                in_field = false;
            }
        } else {
            current.push(c);
            in_field = true;
        }
    }
    if in_field {
        fields.push(current);
    }
    fields
}
