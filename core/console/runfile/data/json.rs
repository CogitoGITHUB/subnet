//! JSON reading, writing, and conversion between RUN documents and JSON.
//!
//! A JSON value is one of: an object, an array, a string, a number, a boolean,
//! or null. Objects keep their members in the order they were written, so a
//! document keeps its shape through a round trip.
//!
//! This is the one place that knows what a JSON value is, so the parser and the
//! writer cannot disagree about a shape.

use std::fmt;

// ---------------------------------------------------------------------------
// JSON values
// ---------------------------------------------------------------------------

/// A JSON value.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    Object(JsonObject),
    Array(Vec<JsonValue>),
    String(String),
    Number(JsonNumber),
    Bool(bool),
    Null,
}

impl JsonValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(flag) => Some(*flag),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&JsonObject> {
        match self {
            JsonValue::Object(obj) => Some(obj),
            _ => None,
        }
    }
}

/// A JSON number: an exact integer, or a real with a fraction or exponent.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonNumber {
    Integer(i128),
    Real(f64),
}

/// The members of a JSON object, in the order they were written.
///
/// A hash map would lose that order, and the order is part of what a round trip
/// must keep.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JsonObject {
    entries: Vec<(String, JsonValue)>,
}

impl JsonObject {
    pub fn new(entries: Vec<(String, JsonValue)>) -> Self {
        JsonObject { entries }
    }

    pub fn entries(&self) -> &[(String, JsonValue)] {
        &self.entries
    }

    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.entries
            .iter()
            .find(|entry| entry.0.as_str() == key)
            .map(|entry| &entry.1)
    }

    /// Put a member into the object, replacing the value of a key that is
    /// already there and keeping the order of the keys either way.
    pub fn set(&mut self, key: impl Into<String>, value: JsonValue) {
        let key = key.into();
        if let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.0.as_str() == key.as_str())
        {
            self.entries[index].1 = value;
        } else {
            self.entries.push((key, value));
        }
    }
}

/// The value that stands for JSON's null.
///
/// It is not false, because false is also a JSON value, and a reader must not
/// confuse the two.
pub const JSON_NULL: JsonValue = JsonValue::Null;

pub const fn json_null() -> JsonValue {
    JsonValue::Null
}

/// Answer whether a value is JSON's null.
pub fn json_null_p(value: &JsonValue) -> bool {
    matches!(value, JsonValue::Null)
}

/// Answer whether a value is one of the shapes this module reads and writes.
pub fn json_value_p(value: &JsonValue) -> bool {
    matches!(
        value,
        JsonValue::Object(_)
            | JsonValue::Array(_)
            | JsonValue::String(_)
            | JsonValue::Number(_)
            | JsonValue::Bool(_)
            | JsonValue::Null
    )
}

pub fn json_object(entries: Vec<(String, JsonValue)>) -> JsonObject {
    JsonObject::new(entries)
}

pub fn json_object_p(value: &JsonValue) -> bool {
    matches!(value, JsonValue::Object(_))
}

pub fn json_object_entries(obj: &JsonObject) -> &[(String, JsonValue)] {
    obj.entries()
}

pub fn json_object_ref<'a>(obj: &'a JsonObject, key: &str) -> Option<&'a JsonValue> {
    obj.get(key)
}

pub fn json_object_set(obj: &mut JsonObject, key: &str, value: JsonValue) {
    obj.set(key, value);
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// An error from the JSON reader or writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    pub message: String,
}

impl JsonError {
    pub fn new(message: impl Into<String>) -> Self {
        JsonError {
            message: message.into(),
        }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for JsonError {}

/// Build the error the reader and writer raise.
pub fn raise_err(message: impl Into<String>) -> JsonError {
    JsonError::new(message)
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

/// Read a JSON text and answer the value it holds.
///
/// The parser is written by hand so every rule it follows is visible: an
/// object, an array, a string, a number, true, false and null; nothing else,
/// and nothing after the value.
pub fn parse_json(text: &str) -> Result<JsonValue, JsonError> {
    let chars: Vec<char> = text.chars().collect();
    let mut pos = 0usize;
    skip_space(&chars, &mut pos);
    if pos >= chars.len() {
        return Err(raise_err(
            "malformed JSON at position 0: the text holds no value",
        ));
    }
    let value = read_value(&chars, &mut pos)?;
    skip_space(&chars, &mut pos);
    if pos != chars.len() {
        return Err(raise_err(format!(
            "malformed JSON at position {}: characters follow the value",
            pos
        )));
    }
    Ok(value)
}

fn peek(chars: &[char], pos: usize) -> Option<char> {
    chars.get(pos).copied()
}

/// Move past the spaces, tabs, newlines and carriage returns JSON allows
/// between any two tokens.
fn skip_space(chars: &[char], pos: &mut usize) {
    while let Some(c) = peek(chars, *pos) {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            *pos += 1;
        } else {
            break;
        }
    }
}

/// Read one JSON value and leave the position after it.
fn read_value(chars: &[char], pos: &mut usize) -> Result<JsonValue, JsonError> {
    skip_space(chars, pos);
    let c = match peek(chars, *pos) {
        Some(c) => c,
        None => {
            return Err(raise_err(format!(
                "malformed JSON at position {}: the text ends where a value was expected",
                *pos
            )))
        }
    };
    match c {
        '{' => read_object(chars, pos),
        '[' => read_array(chars, pos),
        '"' => read_string(chars, pos).map(JsonValue::String),
        't' => read_literal(chars, pos, "true", JsonValue::Bool(true)),
        'f' => read_literal(chars, pos, "false", JsonValue::Bool(false)),
        'n' => read_literal(chars, pos, "null", json_null()),
        c if c.is_ascii_digit() || c == '-' => read_number(chars, pos),
        _ => Err(raise_err(format!(
            "malformed JSON at position {}: {} is not the start of a value",
            *pos, c
        ))),
    }
}

/// Read a JSON object: a `{`, members separated by commas, and a `}`.
///
/// A member is a quoted key, a colon, and a value. An empty object is the one
/// with the closing brace right after the opening one.
fn read_object(chars: &[char], pos: &mut usize) -> Result<JsonValue, JsonError> {
    *pos += 1;
    let mut entries: Vec<(String, JsonValue)> = Vec::new();
    skip_space(chars, pos);
    if peek(chars, *pos) == Some('}') {
        *pos += 1;
        return Ok(JsonValue::Object(JsonObject::new(entries)));
    }
    loop {
        skip_space(chars, pos);
        if *pos >= chars.len() {
            return Err(raise_err(format!(
                "malformed JSON at position {}: the object is not closed",
                *pos
            )));
        }
        if peek(chars, *pos) != Some('"') {
            return Err(raise_err(format!(
                "malformed JSON at position {}: a member must start with a quoted name",
                *pos
            )));
        }
        let key = read_string(chars, pos)?;
        skip_space(chars, pos);
        if peek(chars, *pos) != Some(':') {
            return Err(raise_err(format!(
                "malformed JSON at position {}: a member needs a colon",
                *pos
            )));
        }
        *pos += 1;
        let value = read_value(chars, pos)?;
        entries.push((key, value));
        skip_space(chars, pos);
        if *pos >= chars.len() {
            return Err(raise_err(format!(
                "malformed JSON at position {}: the object is not closed",
                *pos
            )));
        }
        match peek(chars, *pos).unwrap() {
            ',' => *pos += 1,
            '}' => {
                *pos += 1;
                return Ok(JsonValue::Object(JsonObject::new(entries)));
            }
            _ => {
                return Err(raise_err(format!(
                    "malformed JSON at position {}: a member needs a comma or a closing brace",
                    *pos
                )))
            }
        }
    }
}

/// Read a JSON array: a `[`, values separated by commas, and a `]`.
///
/// The comma between two values is accepted as optional, so a value that
/// follows another one straight away is read as well. An empty array is the one
/// with the closing bracket right after the opening one.
fn read_array(chars: &[char], pos: &mut usize) -> Result<JsonValue, JsonError> {
    *pos += 1;
    let mut items: Vec<JsonValue> = Vec::new();
    skip_space(chars, pos);
    if peek(chars, *pos) == Some(']') {
        *pos += 1;
        return Ok(JsonValue::Array(items));
    }
    loop {
        let value = read_value(chars, pos)?;
        items.push(value);
        skip_space(chars, pos);
        if *pos >= chars.len() {
            return Err(raise_err(format!(
                "malformed JSON at position {}: the array is not closed",
                *pos
            )));
        }
        match peek(chars, *pos).unwrap() {
            ',' => *pos += 1,
            ']' => {
                *pos += 1;
                return Ok(JsonValue::Array(items));
            }
            _ => {
                // A value may follow another one without a comma.
            }
        }
    }
}

/// Read a quoted string and give back its text, with the escapes JSON defines:
/// `\" \\ \/ \b \f \n \r \t` and `\uXXXX`.
fn read_string(chars: &[char], pos: &mut usize) -> Result<String, JsonError> {
    *pos += 1;
    let mut out: Vec<char> = Vec::new();
    loop {
        if *pos >= chars.len() {
            return Err(raise_err(format!(
                "malformed JSON at position {}: the string is not closed",
                *pos
            )));
        }
        let c = chars[*pos];
        *pos += 1;
        match c {
            '"' => return Ok(out.into_iter().collect()),
            '\\' => read_escape(chars, pos, &mut out)?,
            _ => out.push(c),
        }
    }
}

/// Read the character after a backslash inside a string and put the text it
/// stands for into the string being built.
fn read_escape(chars: &[char], pos: &mut usize, out: &mut Vec<char>) -> Result<(), JsonError> {
    if *pos >= chars.len() {
        return Err(raise_err(format!(
            "malformed JSON at position {}: the escape holds no character",
            *pos
        )));
    }
    let c = chars[*pos];
    *pos += 1;
    match c {
        '"' => out.push('"'),
        '\\' => out.push('\\'),
        '/' => out.push('/'),
        'b' => out.push('\u{8}'),
        'f' => out.push('\u{c}'),
        'n' => out.push('\n'),
        'r' => out.push('\r'),
        't' => out.push('\t'),
        'u' => {
            let code = read_hex4(chars, pos)?;
            if (0xD800..=0xDBFF).contains(&code) {
                // A high surrogate is only a character together with the low
                // surrogate that follows it.
                if peek(chars, *pos) == Some('\\') && peek(chars, *pos + 1) == Some('u') {
                    *pos += 2;
                    let low = read_hex4(chars, pos)?;
                    if (0xDC00..=0xDFFF).contains(&low) {
                        let scalar = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                        if let Some(character) = char::from_u32(scalar) {
                            out.push(character);
                            return Ok(());
                        }
                    }
                }
                return Err(raise_err(format!(
                    "malformed JSON at position {}: a \\u escape holds a lone surrogate",
                    *pos
                )));
            }
            if (0xDC00..=0xDFFF).contains(&code) {
                return Err(raise_err(format!(
                    "malformed JSON at position {}: a \\u escape holds a lone surrogate",
                    *pos
                )));
            }
            match char::from_u32(code) {
                Some(character) => out.push(character),
                None => {
                    return Err(raise_err(format!(
                        "malformed JSON at position {}: {:04x} is not a character",
                        *pos, code
                    )))
                }
            }
        }
        _ => {
            return Err(raise_err(format!(
                "malformed JSON at position {}: {} is not an escape JSON knows",
                *pos, c
            )))
        }
    }
    Ok(())
}

fn read_hex4(chars: &[char], pos: &mut usize) -> Result<u32, JsonError> {
    let hex: String = chars[*pos..].iter().take(4).copied().collect();
    if hex.chars().count() != 4 {
        return Err(raise_err(format!(
            "malformed JSON at position {}: a \\u escape needs four hex digits",
            *pos
        )));
    }
    *pos += 4;
    u32::from_str_radix(&hex, 16).map_err(|_| {
        raise_err(format!(
            "malformed JSON at position {}: {} is not a hex number",
            *pos, hex
        ))
    })
}

/// Read one of the three words JSON has -- true, false and null -- and give
/// back the value it stands for.
fn read_literal(
    chars: &[char],
    pos: &mut usize,
    word: &str,
    value: JsonValue,
) -> Result<JsonValue, JsonError> {
    let tail: String = chars[*pos..].iter().copied().collect();
    if !tail.starts_with(word) {
        return Err(raise_err(format!(
            "malformed JSON at position {}: {} is not a word JSON knows",
            *pos, word
        )));
    }
    *pos += word.chars().count();
    Ok(value)
}

/// Read a JSON number: an optional minus, then digits, then an optional
/// fraction and an optional exponent.
///
/// A number with no fraction and no exponent stays an exact integer, so `9`
/// does not come back as `9.0`.
fn read_number(chars: &[char], pos: &mut usize) -> Result<JsonValue, JsonError> {
    let start = *pos;
    if peek(chars, *pos) == Some('-') {
        *pos += 1;
    }
    while matches!(peek(chars, *pos), Some(c) if c.is_ascii_digit()) {
        *pos += 1;
    }
    let mut text: String = chars[start..*pos].iter().copied().collect();
    if text.is_empty() {
        return Err(raise_err("malformed JSON: a number needs a digit"));
    }
    if peek(chars, *pos) == Some('.') {
        *pos += 1;
        while matches!(peek(chars, *pos), Some(c) if c.is_ascii_digit()) {
            *pos += 1;
        }
        text = chars[start..*pos].iter().copied().collect();
    }
    if matches!(peek(chars, *pos), Some('e' | 'E')) {
        *pos += 1;
        if matches!(peek(chars, *pos), Some('+' | '-')) {
            *pos += 1;
        }
        while matches!(peek(chars, *pos), Some(c) if c.is_ascii_digit()) {
            *pos += 1;
        }
        text = chars[start..*pos].iter().copied().collect();
    }
    match parse_number(&text) {
        Some(number) => Ok(JsonValue::Number(number)),
        None => Err(raise_err(format!(
            "malformed JSON at position {}: {} is not a number",
            start, text
        ))),
    }
}

fn parse_number(text: &str) -> Option<JsonNumber> {
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text.parse::<f64>().ok().map(JsonNumber::Real)
    } else {
        text.parse::<i128>()
            .ok()
            .map(JsonNumber::Integer)
            .or_else(|| text.parse::<f64>().ok().map(JsonNumber::Real))
    }
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

/// Write a JSON value as JSON text, with two spaces of indent and one member or
/// value on a line.
///
/// The same value always gives the same text, so a caller can compare two texts
/// and know the values are the same.
pub fn json_to_text(value: &JsonValue) -> String {
    let mut out = String::new();
    write_value(&mut out, value, 0);
    out
}

fn write_value(out: &mut String, value: &JsonValue, depth: usize) {
    match value {
        JsonValue::Object(obj) => write_object(out, obj, depth),
        JsonValue::Array(items) => write_array(out, items, depth),
        JsonValue::String(text) => write_string(out, text),
        JsonValue::Number(number) => out.push_str(&number_to_json(number)),
        JsonValue::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        JsonValue::Null => out.push_str("null"),
    }
}

/// Write a JSON object: a `{`, one member per line, and a `}`.
///
/// The members are separated by a comma, and there is no comma after the last
/// one, because a comma after the last member is a member that is not there.
fn write_object(out: &mut String, obj: &JsonObject, depth: usize) {
    let entries = obj.entries();
    if entries.is_empty() {
        out.push_str("{}");
        return;
    }
    out.push('{');
    for (index, (key, value)) in entries.iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        out.push('\n');
        indent(out, depth + 1);
        write_string(out, key);
        out.push_str(": ");
        write_value(out, value, depth + 1);
    }
    out.push('\n');
    indent(out, depth);
    out.push('}');
}

/// Write a JSON array: a `[`, one value per line, and a `]`.
///
/// The values are separated by a comma, and there is no comma after the last
/// one, because a comma after the last value is a value that is not there.
fn write_array(out: &mut String, items: &[JsonValue], depth: usize) {
    if items.is_empty() {
        out.push_str("[]");
        return;
    }
    out.push('[');
    for (index, item) in items.iter().enumerate() {
        if index != 0 {
            out.push(',');
        }
        out.push('\n');
        indent(out, depth + 1);
        write_value(out, item, depth + 1);
    }
    out.push('\n');
    indent(out, depth);
    out.push(']');
}

/// Write the spaces that put the next thing at the right place.
fn indent(out: &mut String, depth: usize) {
    for _ in 0..(depth * 2) {
        out.push(' ');
    }
}

/// Write a quoted string, with the escapes JSON requires.
fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 32 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Write a number the way JSON writes one: a whole number with no dot after
/// it, and a fraction only when the number really has one.
///
/// JSON has no NaN and no infinity, so those are written as null.
pub fn number_to_json(n: &JsonNumber) -> String {
    match n {
        JsonNumber::Integer(i) => i.to_string(),
        JsonNumber::Real(f) => {
            if !f.is_finite() {
                return "null".to_string();
            }
            let mut text = format!("{}", *f);
            if !text.contains('.') && !text.contains('e') && !text.contains('E') {
                text.push_str(".0");
            }
            text
        }
    }
}

/// Write a value as JSON text and answer it as a string, for a caller that
/// wants the text and not a printed line.
pub fn json_write_run(value: &JsonValue) -> String {
    json_to_text(value)
}

// ---------------------------------------------------------------------------
// The document model this module reads from
// ---------------------------------------------------------------------------

/// A node of the outline that may stand for a block.
pub trait BlockNode {
    fn block_node_p(&self) -> bool;
    fn block_node_name(&self) -> &str;
    fn block_node_start(&self) -> usize;
    fn block_node_end(&self) -> usize;
}

/// A parsed document: its outline, its property keywords, and the table
/// reader the model supplies.
pub trait Document {
    type Node: BlockNode;
    type Table: DataTable;

    fn outline_nodes(&self) -> &[Self::Node];
    fn data_keywords(&self) -> &[&str];
    fn read_table(&self, node: &Self::Node) -> Self::Table;
}

/// A table read out of a document.
pub trait DataTable {
    type Column: DataColumn;
    type Cell: TableCell;
    type Row: TableRow;

    fn data_table_caption(&self) -> Option<&str>;
    fn data_table_columns(&self) -> &[Self::Column];
    fn data_table_header(&self) -> Option<&[Self::Cell]>;
    fn data_table_rows(&self) -> &[Self::Row];
}

pub trait DataColumn {
    fn column_name(&self) -> &str;
    fn column_type(&self) -> &str;
    fn column_optional_p(&self) -> bool;
}

pub trait TableCell {
    fn table_cell_value(&self) -> JsonValue;
    fn table_cell_present_p(&self) -> bool;
}

pub trait TableRow {
    type Cell: TableCell;

    fn table_row_id(&self) -> Option<&str>;
    fn table_row_cells(&self) -> &[Self::Cell];
}

/// The keywords a declaration may carry that the data area reads.
///
/// They belong to the document model, so they are reached through
/// [`Document::data_keywords`] instead of being fixed here.
pub fn data_keywords<'a, D: Document>(document: &'a D) -> &'a [&'a str] {
    document.data_keywords()
}

// ---------------------------------------------------------------------------
// Described blocks
// ---------------------------------------------------------------------------

/// What a described block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    Title,
    Paragraph,
    Table,
    Code,
    Data,
}

/// The body of a described block: words, or a described table.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockSpec {
    Value(JsonValue),
    Table(TableSpec),
}

/// A block in the form a caller may write back as a page or as JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub spec: BlockSpec,
}

/// A table described as data: its caption, its columns, its header and its
/// rows.
#[derive(Clone, Debug, PartialEq)]
pub struct TableSpec {
    pub caption: JsonValue,
    pub columns: Vec<ColumnSpec>,
    pub header: JsonValue,
    pub rows: Vec<RowSpec>,
}

impl Default for TableSpec {
    fn default() -> Self {
        TableSpec {
            caption: JsonValue::Bool(false),
            columns: Vec::new(),
            header: JsonValue::Array(Vec::new()),
            rows: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColumnSpec {
    pub name: String,
    pub column_type: String,
    pub optional: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CellSpec {
    pub value: JsonValue,
    pub present: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowSpec {
    pub id: String,
    pub cells: Vec<CellSpec>,
}

// ---------------------------------------------------------------------------
// RUN to JSON
// ---------------------------------------------------------------------------

/// Turn a parsed document into the JSON value that stands for it: an array
/// holding one object per top-level block, in the order the blocks appear.
///
/// The page is the bytes of the file the document came from. The model carries
/// byte offsets and not text, so the words of a block are cut out of the page
/// with those offsets.
pub fn document_to_json<D: Document>(o: &D, page_bytes: &[u8]) -> JsonValue {
    blocks_to_json(&outline_to_blocks(o, page_bytes))
}

/// Read a document into the blocks that stand for it, in the order they
/// appear.
pub fn outline_to_blocks<D: Document>(o: &D, page_bytes: &[u8]) -> Vec<Block> {
    o.outline_nodes()
        .iter()
        .filter(|node| node.block_node_p())
        .map(|node| node_to_block(node, o, page_bytes))
        .collect()
}

/// Describe one block.
///
/// What a block becomes depends on its name: a title and a paragraph become
/// their words, a table becomes its shape, and anything else becomes a data
/// block that holds its words as a string.
pub fn node_to_block<D: Document>(node: &D::Node, o: &D, page_bytes: &[u8]) -> Block {
    let name = node.block_node_name();
    let words = block_words(page_bytes, node, data_keywords(o));
    match name {
        "title" => Block {
            kind: BlockKind::Title,
            spec: BlockSpec::Value(JsonValue::String(words)),
        },
        "paragraph" => Block {
            kind: BlockKind::Paragraph,
            spec: BlockSpec::Value(JsonValue::String(words)),
        },
        "table" => Block {
            kind: BlockKind::Table,
            spec: BlockSpec::Table(table_to_spec(&o.read_table(node))),
        },
        // A code block keeps its own name in the JSON, because a code block is
        // not the same thing as a data block: its body was never read as
        // runfile, and that difference must survive the round trip.
        "code" => Block {
            kind: BlockKind::Code,
            spec: BlockSpec::Value(JsonValue::String(words)),
        },
        _ => Block {
            kind: BlockKind::Data,
            spec: BlockSpec::Value(JsonValue::String(words)),
        },
    }
}

/// Give back the words of a block: the lines between its start line and its
/// end line, with the declaration lines and the comment blocks taken out.
pub fn block_words<N: BlockNode>(page_bytes: &[u8], node: &N, data_keywords: &[&str]) -> String {
    let text = node_text(page_bytes, node);
    content_lines(&text, data_keywords).join("\n")
}

/// Give back the text of a block, cut out of the page with the block's own byte
/// offsets.
pub fn node_text<N: BlockNode>(page_bytes: &[u8], node: &N) -> String {
    let start = node.block_node_start();
    let end = node.block_node_end();
    if end >= start && end <= page_bytes.len() {
        String::from_utf8_lossy(&page_bytes[start..end]).into_owned()
    } else {
        String::new()
    }
}

/// Take the lines of a block and keep the ones that are content: the start line
/// and the end line go, the declaration lines go, and a comment block goes
/// whole.
pub fn content_lines(text: &str, data_keywords: &[&str]) -> Vec<String> {
    let lines: Vec<String> = text.split('\n').map(|line| line.to_string()).collect();
    let inner = if lines.len() >= 2 {
        lines[1..lines.len() - 1].to_vec()
    } else {
        Vec::new()
    };
    keep_content_lines(&inner, false, data_keywords)
}

/// Walk the lines of a block and keep the content ones.
///
/// A line that opens a comment starts a comment block, and the lines until the
/// comment closes are content of the comment, not of the block.
pub fn keep_content_lines(
    lines: &[String],
    in_comment: bool,
    data_keywords: &[&str],
) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_comment = in_comment;
    for line in lines {
        let trimmed = line.trim();
        if !in_comment && trimmed == "comment start" {
            in_comment = true;
            continue;
        }
        if in_comment && trimmed == "comment end" {
            in_comment = false;
            continue;
        }
        if in_comment || declaration_line(line, data_keywords) {
            continue;
        }
        out.push(line.clone());
    }
    out
}

/// Answer whether a line is a declaration, which means the word before its
/// colon is a registered keyword.
pub fn declaration_line(line: &str, data_keywords: &[&str]) -> bool {
    let trimmed = line.trim();
    match trimmed.find(':') {
        Some(colon) if colon > 0 => {
            let word = &trimmed[..colon];
            data_keywords.iter().any(|keyword| *keyword == word)
        }
        _ => false,
    }
}

/// Describe a table as data: its caption, its columns, its header and its rows.
///
/// A cell that is missing keeps that fact, so a JSON reader can tell a missing
/// value from an empty string.
pub fn table_to_spec<T: DataTable>(table: &T) -> TableSpec {
    let caption = match table.data_table_caption() {
        Some(text) => JsonValue::String(text.to_string()),
        None => JsonValue::Bool(false),
    };
    let columns = table
        .data_table_columns()
        .iter()
        .map(|c| ColumnSpec {
            name: c.column_name().to_string(),
            column_type: c.column_type().to_string(),
            optional: c.column_optional_p(),
        })
        .collect();
    let header = match table.data_table_header() {
        Some(cells) => JsonValue::Array(
            cells
                .iter()
                .map(|cell| {
                    JsonValue::Array(vec![
                        cell.table_cell_value(),
                        JsonValue::Bool(cell.table_cell_present_p()),
                    ])
                })
                .collect(),
        ),
        None => JsonValue::Array(Vec::new()),
    };
    let rows = table
        .data_table_rows()
        .iter()
        .map(|row| RowSpec {
            id: row.table_row_id().unwrap_or("").to_string(),
            cells: row
                .table_row_cells()
                .iter()
                .map(|cell| CellSpec {
                    value: cell.table_cell_value(),
                    present: cell.table_cell_present_p(),
                })
                .collect(),
        })
        .collect();
    TableSpec {
        caption,
        columns,
        header,
        rows,
    }
}

/// Turn described blocks into the JSON value that stands for them: an array
/// holding one object per block, in order.
pub fn blocks_to_json(blocks: &[Block]) -> JsonValue {
    JsonValue::Array(
        blocks
            .iter()
            .map(|block| JsonValue::Object(block_to_json(block)))
            .collect(),
    )
}

/// Turn one described block into one JSON object.
pub fn block_to_json(block: &Block) -> JsonObject {
    let key = match block.kind {
        BlockKind::Title => "title",
        BlockKind::Paragraph => "paragraph",
        BlockKind::Table => "table",
        BlockKind::Code => "code",
        BlockKind::Data => "data",
    };
    let value = match (&block.kind, &block.spec) {
        (BlockKind::Table, BlockSpec::Table(spec)) => JsonValue::Object(table_to_json(spec)),
        (_, BlockSpec::Value(value)) => value.clone(),
        (_, BlockSpec::Table(spec)) => JsonValue::Object(table_to_json(spec)),
    };
    let mut obj = JsonObject::new(Vec::new());
    obj.set(key, value);
    obj
}

/// Turn a described table into a JSON object.
pub fn table_to_json(spec: &TableSpec) -> JsonObject {
    let mut obj = JsonObject::new(Vec::new());
    obj.set("caption", spec.caption.clone());
    obj.set(
        "columns",
        JsonValue::Array(
            spec.columns
                .iter()
                .map(|c| {
                    let mut one = JsonObject::new(Vec::new());
                    one.set("name", JsonValue::String(c.name.clone()));
                    one.set("type", JsonValue::String(c.column_type.clone()));
                    one.set("optional", JsonValue::Bool(c.optional));
                    JsonValue::Object(one)
                })
                .collect(),
        ),
    );
    obj.set("header", spec.header.clone());
    obj.set(
        "rows",
        JsonValue::Array(
            spec.rows
                .iter()
                .map(|row| {
                    let mut one = JsonObject::new(Vec::new());
                    one.set("id", JsonValue::String(row.id.clone()));
                    one.set(
                        "cells",
                        JsonValue::Array(
                            row.cells
                                .iter()
                                .map(|cell| {
                                    JsonValue::Array(vec![
                                        cell.value.clone(),
                                        JsonValue::Bool(cell.present),
                                    ])
                                })
                                .collect(),
                        ),
                    );
                    JsonValue::Object(one)
                })
                .collect(),
        ),
    );
    obj
}

// ---------------------------------------------------------------------------
// JSON to RUN
// ---------------------------------------------------------------------------

/// Turn a JSON value into described blocks: the other way round.
///
/// A JSON array of block objects comes back as blocks; anything else is
/// refused, because a reader must not guess what a lone number was meant to be.
pub fn json_to_blocks(value: &JsonValue) -> Result<Vec<Block>, JsonError> {
    match value {
        JsonValue::Array(items) => items.iter().map(json_to_block).collect(),
        _ => Err(raise_err(
            "the JSON value is not an array of blocks; the RUN form of a document is an array, one object per block",
        )),
    }
}

/// Turn one JSON object into one described block.
pub fn json_to_block(item: &JsonValue) -> Result<Block, JsonError> {
    let obj = match item {
        JsonValue::Object(obj) => obj,
        _ => {
            return Err(raise_err(
                "an item of the array is not an object; a block is written as an object with one key",
            ))
        }
    };
    let entries = obj.entries();
    let (key, value) = match entries.first() {
        Some(entry) => entry,
        None => {
            return Err(raise_err(
                "a block object holds no key; a block says what it is",
            ))
        }
    };
    let kind = match key.as_str() {
        "title" => BlockKind::Title,
        "paragraph" => BlockKind::Paragraph,
        "table" => BlockKind::Table,
        "code" => BlockKind::Code,
        "data" => BlockKind::Data,
        _ => {
            return Err(raise_err(format!(
                "{} is not a key a block may hold; the keys are title, paragraph, table, code and data",
                key
            )))
        }
    };
    let spec = if kind == BlockKind::Table {
        match value {
            JsonValue::Object(one) => BlockSpec::Table(json_to_table_spec(one)),
            _ => BlockSpec::Table(TableSpec::default()),
        }
    } else {
        BlockSpec::Value((*value).clone())
    };
    Ok(Block { kind, spec })
}

/// Turn a JSON table object into a described table.
pub fn json_to_table_spec(obj: &JsonObject) -> TableSpec {
    let caption = json_ref(obj, "caption", JsonValue::Bool(false));
    let columns = match json_ref(obj, "columns", JsonValue::Array(Vec::new())) {
        JsonValue::Array(items) => items
            .iter()
            .map(|c| ColumnSpec {
                name: string_field(c, "name", ""),
                column_type: string_field(c, "type", "text"),
                optional: bool_field(c, "optional", false),
            })
            .collect(),
        _ => Vec::new(),
    };
    let header = json_ref(obj, "header", JsonValue::Array(Vec::new()));
    let rows = match json_ref(obj, "rows", JsonValue::Array(Vec::new())) {
        JsonValue::Array(items) => items
            .iter()
            .map(|row| {
                let cells = match json_ref_value(row, "cells", JsonValue::Array(Vec::new())) {
                    JsonValue::Array(cells) => cells.iter().map(cell_from_json).collect(),
                    _ => Vec::new(),
                };
                RowSpec {
                    id: string_field(row, "id", ""),
                    cells,
                }
            })
            .collect(),
        _ => Vec::new(),
    };
    TableSpec {
        caption,
        columns,
        header,
        rows,
    }
}

/// Read one key of a JSON object, or answer the fallback when the object does
/// not hold it.
pub fn json_ref(obj: &JsonObject, key: &str, fallback: JsonValue) -> JsonValue {
    obj.get(key).cloned().unwrap_or(fallback)
}

fn json_ref_value(value: &JsonValue, key: &str, fallback: JsonValue) -> JsonValue {
    match value {
        JsonValue::Object(obj) => json_ref(obj, key, fallback),
        _ => fallback,
    }
}

fn string_field(value: &JsonValue, key: &str, fallback: &str) -> String {
    match json_ref_value(value, key, JsonValue::String(fallback.to_string())) {
        JsonValue::String(text) => text,
        _ => fallback.to_string(),
    }
}

fn bool_field(value: &JsonValue, key: &str, fallback: bool) -> bool {
    match json_ref_value(value, key, JsonValue::Bool(fallback)) {
        JsonValue::Bool(flag) => flag,
        _ => fallback,
    }
}

fn cell_from_json(cell: &JsonValue) -> CellSpec {
    match cell {
        JsonValue::Array(pair) if pair.len() >= 2 => CellSpec {
            value: pair[0].clone(),
            present: json_truthy(&pair[1]),
        },
        _ => CellSpec {
            value: JsonValue::String(String::new()),
            present: false,
        },
    }
}

/// A value is false only when it is the boolean false.
fn json_truthy(value: &JsonValue) -> bool {
    !matches!(value, JsonValue::Bool(false))
}

/// A flat key-and-value description, as used by a described table.
pub type Spec = [(String, JsonValue)];

/// Read one field of a described block or a described table.
///
/// The spec is a flat list of key and value, so the key is looked for by
/// walking the list and the value is what follows it. A key that is not there
/// gives the fallback, because a field the description does not carry is an
/// absence and not a failure.
pub fn spec_ref<'a>(key: &str, spec: &'a Spec, fallback: &'a JsonValue) -> &'a JsonValue {
    for (k, v) in spec {
        if k.as_str() == key {
            return v;
        }
    }
    fallback
}
