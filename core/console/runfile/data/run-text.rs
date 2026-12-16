//! One job: write RUN text - the `.run` form - from blocks that are described
//! as data.
//!
//! The two ways to move between RUN and JSON need both directions; this module
//! holds the RUN side of the JSON-to-RUN direction: JSON comes back as blocks
//! described as data, and this module writes those blocks as a `.run` page. A
//! page written this way is a page a person can read, and the reader is the
//! reason the format exists.
//!
//! Blocks are described with [`Value`], the Rust stand-in for the plain lists
//! the original data model used, so a caller may build them by hand or read
//! them from JSON without this module knowing where they came from:
//!
//! ```text
//! Value::list([sym("title"), Value::string("The first page")])
//! Value::list([sym("paragraph"), Value::string("The body of the page.")])
//! Value::list([
//!     sym("table"),
//!     Value::list([
//!         sym("caption"), Value::string("Prices"),
//!         sym("columns"), Value::list([
//!             Value::list([
//!                 sym("name"), Value::string("name"),
//!                 sym("type"), Value::string("text"),
//!                 sym("optional"), Value::Bool(false),
//!             ]),
//!         ]),
//!         sym("header"), Value::list([Value::string("name")]),
//!         sym("rows"), Value::list([
//!             Value::list([
//!                 sym("id"), Value::string("r1"),
//!                 sym("cells"), Value::list([
//!                     Value::list([Value::string("Widget"), Value::Bool(true)]),
//!                 ]),
//!             ]),
//!         ]),
//!     ]),
//! ])
//! Value::list([sym("data"), json_value])
//! ```
//!
//! Who calls it: the from-json command, and any caller that holds blocks as
//! data and wants a page.

use std::fmt;

/// A small dynamic value: the nearest Rust equivalent of the Racket lists,
/// symbols and JSON values this module reads and writes.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// JSON null.
    Null,
    /// A Racket boolean / JSON boolean.
    Bool(bool),
    /// A JSON number.
    Number(f64),
    /// A Racket string / JSON string.
    String(String),
    /// A Racket symbol, used for the keys of described blocks.
    Symbol(String),
    /// A proper list: a Racket list or a JSON array.
    List(Vec<Value>),
    /// A JSON object, kept in insertion order.
    Object(Vec<(String, Value)>),
}

impl Value {
    /// Make a symbol.
    pub fn symbol(name: impl Into<String>) -> Self {
        Self::Symbol(name.into())
    }

    /// Make a string.
    pub fn string(text: impl Into<String>) -> Self {
        Self::String(text.into())
    }

    /// Make a list.
    pub fn list(items: impl Into<Vec<Value>>) -> Self {
        Self::List(items.into())
    }

    /// Racket truthiness: only `#f` is false.
    pub fn is_truthy(&self) -> bool {
        !matches!(self, Self::Bool(false))
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(true) => f.write_str("#t"),
            Self::Bool(false) => f.write_str("#f"),
            Self::Number(number) => write!(f, "{number}"),
            Self::String(text) | Self::Symbol(text) => f.write_str(text),
            Self::List(items) => {
                f.write_str("(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str(")")
            }
            Self::Object(entries) => {
                f.write_str("{")?;
                for (index, (key, value)) in entries.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{key}: {value}")?;
                }
                f.write_str("}")
            }
        }
    }
}

/// The error `raise-err` raises in the original: a kind, a source file and a
/// message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunTextError {
    pub kind: String,
    pub source: String,
    pub message: String,
}

impl RunTextError {
    pub fn new(
        kind: impl Into<String>,
        source: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            source: source.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for RunTextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} (in {})", self.kind, self.message, self.source)
    }
}

impl std::error::Error for RunTextError {}

fn malformed(message: impl Into<String>) -> RunTextError {
    RunTextError::new("data", "run-text.rkt", message)
}

fn sym(name: &str) -> Value {
    Value::Symbol(name.to_owned())
}

/// `blocks->run-text` writes a list of blocks as a `.run` page. Each block is
/// written in the three-line form: the name and start, the content on its own
/// lines, then the name and end.
pub fn blocks_to_run_text(blocks: &[Value]) -> Result<String, RunTextError> {
    let mut written = Vec::with_capacity(blocks.len());
    for block in blocks {
        written.push(block_to_run_text(block)?);
    }
    Ok(written.join("\n\n"))
}

/// `block->run-text` writes one block as a `.run` block. A block of a kind
/// nobody registered is refused rather than written out in a form the parser
/// would not read back.
pub fn block_to_run_text(block: &Value) -> Result<String, RunTextError> {
    let items = match block {
        Value::List(items) => items.as_slice(),
        _ => return Err(malformed(format!("a block must be a list, got {block}"))),
    };
    let kind = items
        .first()
        .ok_or_else(|| malformed("a block needs a kind"))?;

    let kind_name = match kind {
        Value::Symbol(name) => Some(name.as_str()),
        _ => None,
    };

    match kind_name {
        Some("title") => Ok(simple_block("title", &text_payload(items, "title")?)),
        Some("paragraph") => Ok(simple_block(
            "paragraph",
            &text_payload(items, "paragraph")?,
        )),
        Some("table") => table_text(block_payload(items, "table")?),
        // A code block is written as a code block, with its body exactly as it
        // was, because the body of a code block is text the parser never read.
        Some("code") => Ok(simple_block("code", &text_payload(items, "code")?)),
        Some("data") => Ok(data_text(block_payload(items, "data")?)),
        _ => Err(malformed(format!(
            "{kind} is not a block this file can write; the blocks that exist are title, paragraph, table, code and data"
        ))),
    }
}

fn block_payload<'a>(items: &'a [Value], kind: &str) -> Result<&'a Value, RunTextError> {
    items
        .get(1)
        .ok_or_else(|| malformed(format!("the {kind} block needs a value")))
}

fn text_payload(items: &[Value], kind: &str) -> Result<String, RunTextError> {
    match block_payload(items, kind)? {
        Value::String(text) => Ok(text.clone()),
        other => Err(malformed(format!(
            "the {kind} block needs text, got {other}"
        ))),
    }
}

/// `simple-block` writes a block that holds nothing but its words.
pub fn simple_block(name: &str, text: &str) -> String {
    vec![
        format!("{name} start"),
        text.trim().to_owned(),
        format!("{name} end"),
    ]
    .join("\n")
}

/// `table-text` writes a table block: the caption, the columns, the header and
/// the rows, each on its own line with its keyword.
pub fn table_text(spec: &Value) -> Result<String, RunTextError> {
    let caption = lookup(&sym("caption"), spec, Value::Bool(false));
    let columns = lookup(&sym("columns"), spec, Value::list(Vec::<Value>::new()));
    let header = lookup(&sym("header"), spec, Value::list(Vec::<Value>::new()));
    let rows = lookup(&sym("rows"), spec, Value::list(Vec::<Value>::new()));

    let mut lines = vec!["table start".to_owned()];

    if caption.is_truthy() {
        lines.push(format!("caption: {caption}"));
    }

    for column in as_list(&columns, "columns")? {
        let name = lookup(&sym("name"), column, Value::string(""));
        let kind = lookup(&sym("type"), column, Value::string("text"));
        let optional = lookup(&sym("optional"), column, Value::Bool(false));
        lines.push(format!(
            "column: {name} {kind}{}",
            if optional.is_truthy() {
                " optional"
            } else {
                ""
            }
        ));
    }

    if let Value::List(header_items) = &header {
        if !header_items.is_empty() {
            lines.push("header start".to_owned());
            for cell in header_items {
                lines.push(format!("cell: {}", cell_value(cell)));
            }
            lines.push("header end".to_owned());
        }
    }

    for row in as_list(&rows, "rows")? {
        lines.push("row start".to_owned());
        let id = lookup(&sym("id"), row, Value::Bool(false));
        if id.is_truthy() {
            let id_text = match &id {
                Value::String(text) => text.as_str(),
                other => {
                    return Err(malformed(format!(
                        "a row id must be a string, got {other}"
                    )))
                }
            };
            if !id_text.trim().is_empty() {
                lines.push(format!("row-id: {id_text}"));
            }
        }
        let cells = lookup(&sym("cells"), row, Value::list(Vec::<Value>::new()));
        for cell in as_list(&cells, "cells")? {
            lines.push(format!("cell: {}", cell_value(cell)));
        }
        lines.push("row end".to_owned());
    }

    lines.push("table end".to_owned());
    Ok(lines.join("\n"))
}

/// `data-text` writes a data block: a block whose body is any JSON value. The
/// body is written as JSON, so the block keeps what it holds.
pub fn data_text(value: &Value) -> String {
    vec!["data start".to_owned(), json_to_text(value), "data end".to_owned()].join("\n")
}

/// `lookup` reads one field of a described block. The description is a flat
/// list of key and value, so the key is looked for by walking the list and the
/// value is what follows it. A field the description does not hold answers the
/// fallback, so a caller may leave a field out.
pub fn lookup(key: &Value, spec: &Value, fallback: Value) -> Value {
    let Value::List(items) = spec else {
        return fallback;
    };

    for index in 0..items.len() {
        if eq_value(&items[index], key) {
            return items
                .get(index + 1)
                .cloned()
                .unwrap_or(fallback);
        }
    }

    fallback
}

/// Racket `eq?`: the same symbol, boolean, null or number.
fn eq_value(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Symbol(left), Value::Symbol(right)) => left == right,
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::Null, Value::Null) => true,
        (Value::Number(left), Value::Number(right)) => left == right,
        _ => false,
    }
}

/// `cell-value` reads the value of a described cell. A cell is a pair of the
/// value and whether the value is there, and a cell that is not there is
/// written with an empty value, because a missing value is an empty cell.
pub fn cell_value(cell: &Value) -> String {
    match cell {
        Value::List(items) if items.len() >= 2 && items[1].is_truthy() => items[0].to_string(),
        _ => String::new(),
    }
}

fn as_list<'a>(value: &'a Value, field: &str) -> Result<&'a [Value], RunTextError> {
    match value {
        Value::List(items) => Ok(items),
        other => Err(malformed(format!("{field} must be a list, got {other}"))),
    }
}

/// `json->text`: write a JSON value as compact JSON text.
pub fn json_to_text(value: &Value) -> String {
    let mut text = String::new();
    write_json(value, &mut text);
    text
}

fn write_json(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(true) => out.push_str("true"),
        Value::Bool(false) => out.push_str("false"),
        Value::Number(number) => out.push_str(&json_number_text(*number)),
        Value::String(text) | Value::Symbol(text) => write_json_string(text, out),
        Value::List(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Value::Object(entries) => {
            out.push('{');
            for (index, (key, value)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json_string(key, out);
                out.push(':');
                write_json(value, out);
            }
            out.push('}');
        }
    }
}

fn json_number_text(number: f64) -> String {
    if !number.is_finite() {
        return "null".to_owned();
    }
    if number.fract() == 0.0 && number >= i64::MIN as f64 && number <= i64::MAX as f64 {
        return format!("{}", number as i64);
    }
    format!("{number}")
}

fn write_json_string(text: &str, out: &mut String) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            character if (character as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
}
