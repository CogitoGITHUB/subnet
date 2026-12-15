use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const MANIFEST_FIELDS: [&str; 6] = ["name", "version", "package", "spec", "command", "provides"];

pub static PLUGIN_DIR: LazyLock<PathBuf> = LazyLock::new(|| state_dir().join("plugins"));

fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(dir);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local").join("state");
    }
    PathBuf::from(".")
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Object(object) => Some(object),
            _ => None,
        }
    }
}

pub type Manifest = BTreeMap<String, JsonValue>;

pub fn manifest_path(name: &str) -> PathBuf {
    PLUGIN_DIR.join(format!("{name}.json"))
}

pub fn read_manifest(name: &str) -> Option<Manifest> {
    let path = manifest_path(name);
    if path.is_file() {
        read_manifest_file(path)
    } else {
        None
    }
}

pub fn read_manifest_file(path: impl AsRef<Path>) -> Option<Manifest> {
    let text = fs::read_to_string(path).ok()?;
    match parse_json(&text).ok()? {
        JsonValue::Object(object) => Some(object),
        _ => None,
    }
}

pub fn write_manifest(manifest: Manifest) -> io::Result<Manifest> {
    fs::create_dir_all(&*PLUGIN_DIR)?;

    let name = match manifest.get("name") {
        Some(JsonValue::String(name)) => name.clone(),
        Some(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "manifest name must be a string",
            ))
        }
        None => String::from("unnamed"),
    };

    let path = manifest_path(&name);
    let mut file = File::create(path)?;
    write_json(&JsonValue::Object(manifest.clone()), &mut file)?;
    file.write_all(b"\n")?;
    Ok(manifest)
}

pub fn manifest_field_ok(manifest: &Manifest, field: &str) -> bool {
    let Some(value) = manifest.get(field) else {
        return false;
    };

    if matches!(value, JsonValue::Bool(false)) {
        return false;
    }

    match field {
        "command" | "provides" => matches!(value, JsonValue::Array(_)),
        "name" | "version" | "package" | "spec" => matches!(value, JsonValue::String(_)),
        _ => true,
    }
}

pub fn manifest_missing(manifest: Option<&Manifest>) -> Vec<&'static str> {
    match manifest {
        None => MANIFEST_FIELDS.to_vec(),
        Some(manifest) => MANIFEST_FIELDS
            .iter()
            .copied()
            .filter(|field| !manifest_field_ok(manifest, field))
            .collect(),
    }
}

pub fn plugin_names() -> Vec<String> {
    if !PLUGIN_DIR.is_dir() {
        return Vec::new();
    }

    let Ok(entries) = fs::read_dir(&*PLUGIN_DIR) else {
        return Vec::new();
    };

    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.to_string_lossy().ends_with(".json"))
        .map(|path| plugin_name_of(&path))
        .collect();

    names.sort();
    names
}

pub fn plugin_name_of(path: &Path) -> String {
    let name = path
        .file_name()
        .map_or_else(|| path.to_string_lossy().into_owned(), |name| name.to_string_lossy().into_owned());

    match name.strip_suffix(".json") {
        Some(stem) => stem.to_owned(),
        None => name,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonError {
    message: String,
    offset: usize,
}

impl JsonError {
    fn new(message: impl Into<String>, offset: usize) -> Self {
        Self {
            message: message.into(),
            offset,
        }
    }
}

impl fmt::Display for JsonError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} at byte {}", self.message, self.offset)
    }
}

impl std::error::Error for JsonError {}

pub fn parse_json(input: &str) -> Result<JsonValue, JsonError> {
    JsonParser::new(input).parse()
}

struct JsonParser<'a> {
    input: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input: input.as_bytes(),
            pos: 0,
        }
    }

    fn parse(mut self) -> Result<JsonValue, JsonError> {
        self.skip_whitespace();
        let value = self.parse_value()?;
        self.skip_whitespace();
        if self.pos != self.input.len() {
            return Err(self.error("trailing characters"));
        }
        Ok(value)
    }

    fn error(&self, message: impl Into<String>) -> JsonError {
        JsonError::new(message, self.pos)
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self) -> Result<JsonValue, JsonError> {
        match self.peek() {
            Some(b'n') => self.parse_literal(b"null", JsonValue::Null),
            Some(b't') => self.parse_literal(b"true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal(b"false", JsonValue::Bool(false)),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b'[') => self.parse_array(),
            Some(b'{') => self.parse_object(),
            Some(byte) if byte == b'-' || byte.is_ascii_digit() => {
                self.parse_number().map(JsonValue::Number)
            }
            Some(_) => Err(self.error("unexpected character")),
            None => Err(self.error("unexpected end of input")),
        }
    }

    fn parse_literal(&mut self, expected: &[u8], value: JsonValue) -> Result<JsonValue, JsonError> {
        let end = self.pos + expected.len();
        if self.input.get(self.pos..end) == Some(expected) {
            self.pos = end;
            Ok(value)
        } else {
            Err(self.error("invalid literal"))
        }
    }

    fn parse_string(&mut self) -> Result<String, JsonError> {
        if self.bump() != Some(b'"') {
            return Err(self.error("expected string"));
        }

        let mut value = String::new();
        loop {
            let Some(byte) = self.bump() else {
                return Err(self.error("unterminated string"));
            };

            match byte {
                b'"' => return Ok(value),
                b'\\' => self.parse_escape(&mut value)?,
                byte if byte < 0x20 => return Err(self.error("control character in string")),
                _ => {
                    let start = self.pos - 1;
                    let rest = std::str::from_utf8(&self.input[start..])
                        .map_err(|_| self.error("invalid UTF-8 in string"))?;
                    let character = rest.chars().next().expect("non-empty UTF-8 slice");
                    let width = character.len_utf8();
                    value.push(character);
                    self.pos = start + width;
                }
            }
        }
    }

    fn parse_escape(&mut self, value: &mut String) -> Result<(), JsonError> {
        let Some(escaped) = self.bump() else {
            return Err(self.error("unterminated escape"));
        };

        match escaped {
            b'"' => value.push('"'),
            b'\\' => value.push('\\'),
            b'/' => value.push('/'),
            b'b' => value.push('\u{08}'),
            b'f' => value.push('\u{0c}'),
            b'n' => value.push('\n'),
            b'r' => value.push('\r'),
            b't' => value.push('\t'),
            b'u' => {
                let first = self.parse_hex4()?;
                let code_point = if (0xd800..=0xdbff).contains(&first) {
                    if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
                        return Err(self.error("unpaired high surrogate"));
                    }
                    let second = self.parse_hex4()?;
                    if !(0xdc00..=0xdfff).contains(&second) {
                        return Err(self.error("invalid low surrogate"));
                    }
                    0x10000
                        + (((first as u32 - 0xd800) << 10) | (second as u32 - 0xdc00))
                } else if (0xdc00..=0xdfff).contains(&first) {
                    return Err(self.error("unpaired low surrogate"));
                } else {
                    first as u32
                };

                let character = char::from_u32(code_point)
                    .ok_or_else(|| self.error("invalid Unicode escape"))?;
                value.push(character);
            }
            _ => return Err(self.error("invalid escape")),
        }

        Ok(())
    }

    fn parse_hex4(&mut self) -> Result<u16, JsonError> {
        let mut value = 0u16;
        for _ in 0..4 {
            let Some(byte) = self.bump() else {
                return Err(self.error("incomplete Unicode escape"));
            };
            let digit = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => return Err(self.error("invalid hexadecimal digit")),
            };
            value = value * 16 + u16::from(digit);
        }
        Ok(value)
    }

    fn parse_array(&mut self) -> Result<JsonValue, JsonError> {
        self.pos += 1;
        self.skip_whitespace();

        let mut values = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(values));
        }

        loop {
            self.skip_whitespace();
            values.push(self.parse_value()?);
            self.skip_whitespace();

            match self.bump() {
                Some(b',') => self.skip_whitespace(),
                Some(b']') => return Ok(JsonValue::Array(values)),
                _ => return Err(self.error("expected ',' or ']'")),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, JsonError> {
        self.pos += 1;
        self.skip_whitespace();

        let mut object = BTreeMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(object));
        }

        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected object key"));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            if self.bump() != Some(b':') {
                return Err(self.error("expected ':'"));
            }
            self.skip_whitespace();
            let value = self.parse_value()?;
            object.insert(key, value);
            self.skip_whitespace();

            match self.bump() {
                Some(b',') => self.skip_whitespace(),
                Some(b'}') => return Ok(JsonValue::Object(object)),
                _ => return Err(self.error("expected ',' or '}'")),
            }
        }
    }

    fn parse_number(&mut self) -> Result<f64, JsonError> {
        let start = self.pos;

        if self.peek() == Some(b'-') {
            self.pos += 1;
        }

        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.error("leading zero in number"));
                }
            }
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(self.error("invalid number")),
        }

        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("expected digit after decimal point"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }

        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("expected exponent digit"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }

        let text = std::str::from_utf8(&self.input[start..self.pos])
            .map_err(|_| self.error("invalid number"))?;
        text.parse::<f64>()
            .map_err(|_| self.error("invalid number"))
    }
}

pub fn write_json<W: Write>(value: &JsonValue, writer: &mut W) -> io::Result<()> {
    match value {
        JsonValue::Null => writer.write_all(b"null"),
        JsonValue::Bool(true) => writer.write_all(b"true"),
        JsonValue::Bool(false) => writer.write_all(b"false"),
        JsonValue::Number(number) => {
            if !number.is_finite() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "JSON numbers must be finite",
                ));
            }
            write!(writer, "{number}")
        }
        JsonValue::String(value) => write_json_string(value, writer),
        JsonValue::Array(values) => {
            writer.write_all(b"[")?;
            for (index, value) in values.iter().enumerate() {
                if index != 0 {
                    writer.write_all(b",")?;
                }
                write_json(value, writer)?;
            }
            writer.write_all(b"]")
        }
        JsonValue::Object(object) => {
            writer.write_all(b"{")?;
            for (index, (key, value)) in object.iter().enumerate() {
                if index != 0 {
                    writer.write_all(b",")?;
                }
                write_json_string(key, writer)?;
                writer.write_all(b":")?;
                write_json(value, writer)?;
            }
            writer.write_all(b"}")
        }
    }
}

fn write_json_string<W: Write>(value: &str, writer: &mut W) -> io::Result<()> {
    writer.write_all(b"\"")?;
    for character in value.chars() {
        match character {
            '"' => writer.write_all(b"\\\"")?,
            '\\' => writer.write_all(b"\\\\")?,
            '\u{08}' => writer.write_all(b"\\b")?,
            '\u{0c}' => writer.write_all(b"\\f")?,
            '\n' => writer.write_all(b"\\n")?,
            '\r' => writer.write_all(b"\\r")?,
            '\t' => writer.write_all(b"\\t")?,
            character if (character as u32) < 0x20 => {
                write!(writer, "\\u{:04x}", character as u32)?;
            }
            character => {
                let mut buffer = [0u8; 4];
                writer.write_all(character.encode_utf8(&mut buffer).as_bytes())?;
            }
        }
    }
    writer.write_all(b"\"")
}
