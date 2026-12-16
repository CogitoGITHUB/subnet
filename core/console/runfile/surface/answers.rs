//! The surface document: the frozen text an editor reads, and the loader that
//! reads that text back into facts.
//!
//! This module is the boundary in words for a caller that is not Racket and
//! does not run this runfile. It is plain text, one line per fact, UTF-8, a
//! newline after the last line:
//!
//! ```text
//! RUNFILE-SURFACE 1
//! file "<path>"
//! node <address> <kind> <name> <startLine> <startOffset> <endOffset> <children>
//! error <address> <kind> <line> "<what>" "<whatToDo>"
//! end
//! ```
//!
//! The first line is the shape's version. A reader that does not know the
//! number refuses the document and says which shape it wanted: an engine and
//! an editor that disagree refuse each other by version, by name. The last
//! line is `end`; a document without it is truncated, and this reader refuses
//! it rather than answer half a tree.
//!
//! Lines are 1-based and offsets are byte offsets into the file the `file`
//! line names. There is no endLine field: the model holds one line and one
//! span per node and this module does not invent a field the tree does not
//! carry. The shape only grows: a field added later is a new line shape, and a
//! reader that meets one it does not know refuses the document instead of
//! skipping past the line.
//!
//! The loader half reads text and answers plain data. It requires nothing of
//! the model and nothing of the meaning side, so a consumer may take this
//! module, this contract and nothing else and still read a document.

use std::collections::HashSet;
use std::error::Error;
use std::fmt;

/// The version line. The number is the shape's version; a reader that does not
/// know it refuses the document rather than guess the shape.
pub const SURFACE_HEADER: &str = "RUNFILE-SURFACE 1";

/// The fields a node line carries, in order. They are named here so a reader,
/// a writer and a person reading this module cannot disagree about the order,
/// and `read_answers` counts every line against them.
pub const ANSWERS_NODE_FIELDS: [&str; 7] = [
    "address",
    "kind",
    "name",
    "start-line",
    "start-offset",
    "end-offset",
    "children",
];

/// The fields an error line carries, so a reader knows the shape of the
/// answer it is given.
pub const ANSWERS_ERROR_FIELDS: [&str; 5] =
    ["address", "kind", "line", "what", "what-to-do"];

/// The error a refused document raises: the message says what went wrong and
/// what the reader may do next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswersError {
    pub message: String,
}

impl AnswersError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for AnswersError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for AnswersError {}

/// The nearest Rust equivalent of raising: build the refusal a caller gets
/// back as an `Err`.
fn raise_err(message: impl Into<String>) -> AnswersError {
    AnswersError::new(message)
}

/// One node as the editor sees it: where it is (address), what it is (kind,
/// name) and where its bytes are (the span). An answer carries no model node,
/// so nothing of the meaning side crosses the boundary in either direction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub address: String,
    pub kind: String,
    pub name: String,
    pub start_line: i64,
    pub start_offset: i64,
    pub end_offset: i64,
    pub children: i64,
}

/// One error the editor must show, named by the address of the text that
/// caused it. what_to_do is never empty: an error that cannot say what to do
/// is not an error yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerError {
    pub address: String,
    pub kind: String,
    pub line: i64,
    pub what: String,
    pub what_to_do: String,
}

/// A document that was read: the file it describes, the answers in it, and the
/// errors it carried, each list in document order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answers {
    pub file: String,
    pub nodes: Vec<Answer>,
    pub errors: Vec<AnswerError>,
}

/// `answers_document` prints one document back as the frozen text. The writer
/// and the reader are in this module because a shape written in one place and
/// read in another is a shape that drifts; both halves speak the fields above
/// and nothing else.
pub fn answers_document(a: &Answers) -> String {
    let mut out = String::new();
    out.push_str(SURFACE_HEADER);
    out.push('\n');
    out.push_str(&format!("file {}\n", quoted_field(&a.file)));
    for n in &a.nodes {
        out.push_str(&answer_line(n));
    }
    for e in &a.errors {
        out.push_str(&answer_error_text(e));
    }
    out.push_str("end\n");
    out
}

/// `answer_line` prints one node line.
fn answer_line(n: &Answer) -> String {
    format!(
        "node {} {} {} {} {} {} {}\n",
        n.address, n.kind, n.name, n.start_line, n.start_offset, n.end_offset, n.children
    )
}

/// `answer_error_text` prints one error line. It is not the field `line` of
/// `AnswerError`: that one answers the line number, and a reader must never
/// have to ask which of the two a line of this document means.
fn answer_error_text(e: &AnswerError) -> String {
    format!(
        "error {} {} {} {} {}\n",
        e.address,
        e.kind,
        e.line,
        quoted_field(&e.what),
        quoted_field(&e.what_to_do)
    )
}

/// `read_answers` reads the frozen text back into a document. It refuses a
/// version it does not know, a line the shape does not define, a field count
/// that does not match, a number that is not a whole number, an error with
/// nothing to do about it, and a document with no `end` line. Every refusal
/// names what the reader may do next; none of them guesses.
pub fn read_answers(text: &str) -> Result<Answers, AnswersError> {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.first().copied() != Some(SURFACE_HEADER) {
        return Err(raise_err(format!(
            "the document does not start with {SURFACE_HEADER}, so this reader does not know its shape; ask the host for a surface document, compare the version lines first, and send it whole"
        )));
    }

    let mut file_path: Option<String> = None;
    let mut nodes: Vec<Answer> = Vec::new();
    let mut errors: Vec<AnswerError> = Vec::new();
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
        } else if line.starts_with("node ") {
            nodes.push(read_node_line(line)?);
        } else if line.starts_with("error ") {
            errors.push(read_error_line(line)?);
        } else {
            return Err(raise_err(format!(
                "the document holds a line this shape does not define ({line}); a reader must not skip a line it does not know \u{2014} ask the host for a document of the shape {SURFACE_HEADER} names"
            )));
        }
    }

    if !ended {
        return Err(raise_err(
            "the document has no end line, so it is truncated and the answers in it are not whole; read the whole file the host wrote, and ask for the answer again if it stops",
        ));
    }

    let loaded = Answers {
        file: file_path.unwrap_or_default(),
        nodes,
        errors,
    };
    require_distinct_addresses(&loaded)?;
    Ok(loaded)
}

/// `read_node_line` reads
/// `node <address> <kind> <name> <startLine> <startOffset> <endOffset> <children>`
/// and refuses a line that does not hold those fields.
fn read_node_line(line: &str) -> Result<Answer, AnswersError> {
    let parts = split_fields(line)?;
    if parts.len() != 1 + ANSWERS_NODE_FIELDS.len() {
        return Err(refuse_fields(line, &parts, &ANSWERS_NODE_FIELDS));
    }
    Ok(Answer {
        address: parts[1].clone(),
        kind: parts[2].clone(),
        name: parts[3].clone(),
        start_line: field_number(line, &parts[4], "startLine")?,
        start_offset: field_number(line, &parts[5], "startOffset")?,
        end_offset: field_number(line, &parts[6], "endOffset")?,
        children: field_number(line, &parts[7], "children")?,
    })
}

/// `read_error_line` reads
/// `error <address> <kind> <line> "<what>" "<whatToDo>"` and refuses an error
/// that arrives with nothing to say or nothing to do about.
fn read_error_line(line: &str) -> Result<AnswerError, AnswersError> {
    let parts = split_fields(line)?;
    if parts.len() != 1 + ANSWERS_ERROR_FIELDS.len() {
        return Err(refuse_fields(line, &parts, &ANSWERS_ERROR_FIELDS));
    }
    let what = unquoted_field(&parts[4]);
    let what_to_do = unquoted_field(&parts[5]);
    if what.is_empty() || what_to_do.is_empty() {
        return Err(raise_err(format!(
            "the error at {} arrives with what {} and what to do {}; an error that cannot say what to do is not an error yet \u{2014} send both, or leave the line out",
            parts[1], what, what_to_do
        )));
    }
    Ok(AnswerError {
        address: parts[1].clone(),
        kind: parts[2].clone(),
        line: field_number(line, &parts[3], "line")?,
        what,
        what_to_do,
    })
}

/// `refuse_fields` says a line does not hold the fields the shape freezes, and
/// what to do about it. One wording for both kinds of line, so a reader's
/// answer to a drifting document is the same however it drifted.
fn refuse_fields(line: &str, parts: &[String], fields: &[&str]) -> AnswersError {
    raise_err(format!(
        "{} holds {} fields where the shape names {}; a field is missing or an extra one arrived \u{2014} send a document of the shape {} names",
        line,
        parts.len(),
        fields_text(fields),
        SURFACE_HEADER
    ))
}

/// The way a field list reads in a message, the same as the list it names.
fn fields_text(fields: &[&str]) -> String {
    format!("({})", fields.join(" "))
}

/// `field_number` reads a field that must hold a whole number. A field that is
/// not a number is a broken shape, not a zero: 0 means "not known" and is only
/// ever written on purpose.
fn field_number(line: &str, field: &str, what: &str) -> Result<i64, AnswersError> {
    match field.parse::<i64>() {
        Ok(n) => Ok(n),
        Err(_) => Err(raise_err(format!(
            "{what} is {field} in {line} where the shape says a whole number \u{2014} write the field as a number, and send a document of the shape {SURFACE_HEADER} names"
        ))),
    }
}

/// `require_distinct_addresses` refuses a document where two answers claim one
/// address. An address that names two nodes names nothing, and the editor
/// stores exactly this string, so the check happens where the text is read and
/// not only where it is written.
fn require_distinct_addresses(a: &Answers) -> Result<(), AnswersError> {
    let mut seen: HashSet<&str> = HashSet::new();
    for n in &a.nodes {
        if !seen.insert(n.address.as_str()) {
            return Err(raise_err(format!(
                "two answers claim the address {}, so that address names nothing; an editor would store the wrong node \u{2014} ask the host which document answered, and send it again",
                n.address
            )));
        }
    }
    Ok(())
}

/// `answers_at` answers the node one address names, or `None` when the
/// document holds no such node. A miss is an answer and not a refusal: the
/// editor asks for an address it stored a moment ago and must not crash
/// because the node it named has moved or gone.
pub fn answers_at<'a>(a: &'a Answers, address: &str) -> Option<&'a Answer> {
    a.nodes.iter().find(|n| n.address == address)
}

// Quoting is the rule frozen in the README: a quoted field is wrapped in
// double quotes, the spaces inside are kept as written, a double quote inside
// is written twice, and no newline ever appears inside. It is written here once
// for this whole area, and it is written rather than borrowed elsewhere,
// because this module must require nothing of the model to read a document.

/// `quoted_field` writes one field in that form.
pub fn quoted_field(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// `split_fields` reads a line into its fields and keeps a quoted field whole:
/// the spaces inside it belong to the field. This is why the loader does not
/// simply split on spaces.
pub fn split_fields(line: &str) -> Result<Vec<String>, AnswersError> {
    let mut fields: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_field = false;
    let mut quoted = false;
    let mut fresh = true;
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    quoted = false;
                    fields.push(std::mem::take(&mut cur));
                    in_field = false;
                    fresh = true;
                }
            } else {
                cur.push(c);
            }
        } else if fresh {
            if c == ' ' {
                continue;
            }
            fresh = false;
            if c == '"' {
                quoted = true;
                in_field = true;
            } else {
                cur.push(c);
                in_field = true;
            }
        } else if c == ' ' {
            fields.push(std::mem::take(&mut cur));
            in_field = false;
            fresh = true;
        } else {
            cur.push(c);
        }
    }

    if quoted {
        return Err(raise_err(format!(
            "a quoted field in {line} is never closed; send the whole line again, with both quotes around the quoted field"
        )));
    }

    if in_field {
        fields.push(cur);
    }
    Ok(fields)
}

/// `unquoted_field` gives the text a reader wants: the quotes come off and a
/// doubled quote inside becomes one quote.
pub fn unquoted_field(field: &str) -> String {
    let bytes = field.as_bytes();
    if bytes.len() > 1 && bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"' {
        field[1..field.len() - 1].replace("\"\"", "\"")
    } else {
        field.to_string()
    }
}
