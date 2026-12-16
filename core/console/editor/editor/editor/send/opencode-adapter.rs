use std::collections::BTreeMap;
use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

pub const DEFAULT_URL: &str = "http://127.0.0.1:4096";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenCodeClient {
    pub base_url: String,
    pub user: String,
    pub password: String,
    pub directory: String,
}

impl OpenCodeClient {
    pub fn new(
        base_url: impl Into<String>,
        user: impl Into<String>,
        password: impl Into<String>,
        directory: impl Into<String>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            user: user.into(),
            password: password.into(),
            directory: directory.into(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn user(&self) -> &str {
        &self.user
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    pub fn directory(&self) -> &str {
        &self.directory
    }
}

pub fn client_from_environment() -> OpenCodeClient {
    OpenCodeClient::new(
        env_text("CONSOLE_AGENT_URL", DEFAULT_URL),
        env_text("CONSOLE_AGENT_USER", "opencode"),
        env_text("CONSOLE_AGENT_PASSWORD", ""),
        env_text("CONSOLE_AGENT_DIRECTORY", "."),
    )
}

fn env_text(name: &str, fallback: &str) -> String {
    match env::var(name) {
        Ok(value) if !value.is_empty() => value,
        _ => fallback.to_string(),
    }
}

pub fn client_name(_client: &OpenCodeClient) -> &'static str {
    "opencode"
}

pub fn client_headers(client: &OpenCodeClient) -> Vec<(String, String)> {
    vec![
        (
            "Host".to_string(),
            url_host_part(client.base_url()),
        ),
        (
            "Authorization".to_string(),
            basic_authorization(client.user(), client.password()),
        ),
        ("Content-Type".to_string(), "application/json".to_string()),
        (
            "X-Opencode-Directory".to_string(),
            client.directory().to_string(),
        ),
    ]
}

pub fn url_host_part(base_url: &str) -> String {
    let mut without_scheme = base_url;
    if let Some(scheme_end) = base_url.find("://") {
        let scheme = &base_url[..scheme_end];
        if !scheme.is_empty() && scheme.bytes().all(|byte| byte.is_ascii_lowercase()) {
            without_scheme = &base_url[scheme_end + 3..];
        }
    }
    without_scheme
        .split(':')
        .next()
        .unwrap_or("")
        .to_string()
}

pub fn basic_authorization(user: &str, password: &str) -> String {
    let joined = format!("{}:{}", user, password);
    let encoded = base64_encode(joined.as_bytes()).replace("\r\n", "");
    format!("Basic {}", encoded)
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);

        out.push(TABLE[(first >> 2) as usize] as char);
        out.push(TABLE[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(third & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn client_version(client: &OpenCodeClient) -> String {
    let reply = call(client, "GET", "/api/info", None);
    if let Some(reply) = reply {
        if let Some(parsed) = json_of(&reply.body) {
            if parsed.as_object().is_some() {
                return parsed
                    .get("version")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("unverified")
                    .to_string();
            }
        }
    }
    "unverified".to_string()
}

fn call(
    client: &OpenCodeClient,
    method: &str,
    path: &str,
    body: Option<&JsonValue>,
) -> Option<HttpReply> {
    let headers = client_headers(client);
    let body_text = body.map(json_text).unwrap_or_default();
    http_call(client.base_url(), method, path, &headers, &body_text)
}

fn json_text(value: &JsonValue) -> String {
    let mut out = String::new();
    write_json(value, &mut out);
    out
}

fn json_of(text: &str) -> Option<JsonValue> {
    JsonParser::new(text).parse().ok()
}

pub fn client_open(client: &OpenCodeClient) -> (Option<String>, Option<JsonValue>) {
    let permissions = JsonValue::Array(vec![
        object(vec![
            ("action", string("edit")),
            ("resource", string("*")),
            ("effect", string("ask")),
        ]),
        object(vec![
            ("action", string("bash")),
            ("resource", string("*")),
            ("effect", string("ask")),
        ]),
        object(vec![
            ("action", string("webfetch")),
            ("resource", string("*")),
            ("effect", string("ask")),
        ]),
    ]);
    let body = object(vec![
        ("title", string("the run editor")),
        ("permissions", permissions),
    ]);

    let reply = call(client, "POST", "/api/session", Some(&body));
    if let Some(reply) = reply {
        if is_success(reply.status) {
            let parsed = json_of(&reply.body);
            let data = parsed.as_ref().and_then(|value| value.get("data"));
            let id = data
                .and_then(|value| value.get("id"))
                .and_then(JsonValue::as_str)
                .map(str::to_string);
            if let Some(id) = id {
                return (Some(id), None);
            }
            return (
                None,
                Some(client_refusal("the server did not answer with a session")),
            );
        }
    }
    (
        None,
        Some(client_refusal(
            "the agent is not reachable: the server refused the call",
        )),
    )
}

pub fn client_deliver(
    client: &OpenCodeClient,
    session_id: &str,
    text: &str,
) -> (Option<JsonValue>, Option<JsonValue>) {
    let body = object(vec![("text", string(text))]);
    let reply = call(
        client,
        "POST",
        &session_path(session_id, "/prompt"),
        Some(&body),
    );
    if let Some(reply) = reply {
        if is_success(reply.status) {
            if let Some(parsed) = json_of(&reply.body) {
                if parsed.as_object().is_some() {
                    return (parsed.get("data").cloned(), None);
                }
            }
            return (
                None,
                Some(client_refusal(
                    "the server did not answer with a message",
                )),
            );
        }
    }
    (None, Some(client_refusal("the agent refused the bundle")))
}

pub fn client_open_feed(client: &OpenCodeClient) -> Option<HttpStream> {
    http_open_stream(
        client.base_url(),
        "GET",
        "/api/event",
        &client_headers(client),
    )
}

pub fn client_turn(
    stream: Option<&mut HttpStream>,
    session_id: &str,
) -> (Vec<JsonValue>, String, Option<JsonValue>) {
    let stream = match stream {
        Some(stream) => stream,
        None => {
            return (
                Vec::new(),
                String::new(),
                Some(client_refusal(
                    "the agent is not reachable: the event feed did not open",
                )),
            )
        }
    };

    let mut events = Vec::new();
    let mut text = String::new();

    loop {
        let line = match stream.read_line() {
            Some(line) => line,
            None => {
                stream.close();
                return (events, text, None);
            }
        };

        let event = match event_of_line(&line) {
            Some(event) => event,
            None => continue,
        };
        if !event_of_session(&event, session_id) {
            continue;
        }

        let event_type = event
            .get("type")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .to_string();

        if event_type == "session.text.delta" {
            if let Some(delta) = event
                .get("data")
                .and_then(|data| data.get("delta"))
                .and_then(JsonValue::as_str)
            {
                text.push_str(delta);
            }
            events.push(event);
        } else if event_type == "permission.asked" {
            events.push(event);
            stream.close();
            return (events, text, None);
        } else if event_type == "session.execution.succeeded"
            || event_type == "session.execution.failed"
        {
            events.push(event);
            stream.close();
            return (events, text, None);
        } else {
            events.push(event);
        }
    }
}

pub fn event_of_line(line: &str) -> Option<JsonValue> {
    if line.trim().starts_with("data:") {
        let text = line.get(5..).unwrap_or("").trim();
        json_of(text)
    } else {
        None
    }
}

pub fn event_of_session(event: &JsonValue, session_id: &str) -> bool {
    let in_data = event
        .get("data")
        .and_then(|data| data.get("sessionID"));
    if session_value_matches(in_data, session_id) {
        return true;
    }
    session_value_matches(event.get("sessionID"), session_id)
}

fn session_value_matches(value: Option<&JsonValue>, session_id: &str) -> bool {
    matches!(value, Some(JsonValue::String(value)) if value == session_id)
}

pub fn client_permissions(client: &OpenCodeClient, session_id: &str) -> Vec<JsonValue> {
    let reply = call(
        client,
        "GET",
        &session_path(session_id, "/permission"),
        None,
    );
    if let Some(reply) = reply {
        if is_success(reply.status) {
            if let Some(parsed) = json_of(&reply.body) {
                if parsed.as_object().is_some() {
                    return parsed
                        .get("data")
                        .and_then(JsonValue::as_array)
                        .cloned()
                        .unwrap_or_default();
                }
            }
        }
    }
    Vec::new()
}

pub fn ask_files(ask: &JsonValue) -> Vec<String> {
    let mut files = Vec::new();

    if let Some(resources) = ask.get("resources").and_then(JsonValue::as_array) {
        for resource in resources {
            if let Some(resource) = resource.as_str() {
                files.push(resource.to_string());
            }
        }
    }

    if let Some(metadata_files) = ask
        .get("metadata")
        .and_then(|metadata| metadata.get("files"))
        .and_then(JsonValue::as_array)
    {
        for file in metadata_files {
            files.push(
                file.get("file")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("")
                    .to_string(),
            );
        }
    }

    files
}

pub fn client_reply(
    client: &OpenCodeClient,
    session_id: &str,
    request_id: &str,
    decision: &str,
) -> (bool, Option<JsonValue>) {
    let body = object(vec![("decision", string(decision))]);
    let path = session_path(
        session_id,
        &format!("/permission/{}/reply", request_id),
    );
    let reply = call(client, "POST", &path, Some(&body));
    if let Some(reply) = reply {
        if is_success(reply.status) {
            return (true, None);
        }
    }
    (
        false,
        Some(client_refusal(
            "the agent refused the answer to the permission ask",
        )),
    )
}

pub fn client_cancel(
    client: &OpenCodeClient,
    session_id: &str,
) -> (bool, Option<JsonValue>) {
    let reply = call(
        client,
        "POST",
        &session_path(session_id, "/interrupt"),
        None,
    );
    if let Some(reply) = reply {
        if is_success(reply.status) {
            return (true, None);
        }
    }
    (false, Some(client_refusal("the agent could not be cancelled")))
}

pub fn client_end(
    client: &OpenCodeClient,
    session_id: &str,
) -> (bool, Option<JsonValue>) {
    let reply = call(client, "DELETE", &session_path(session_id, ""), None);
    if let Some(reply) = reply {
        if is_success(reply.status) {
            return (true, None);
        }
    }
    (false, Some(client_refusal("the session could not be ended")))
}

pub fn session_path(session_id: &str, suffix: &str) -> String {
    format!("/api/session/{}{}", session_id, suffix)
}

pub fn client_refusal(what: &str) -> JsonValue {
    object(vec![
        ("kind", string("err-no-agent")),
        ("who", string("opencode")),
        ("what", string(what)),
        (
            "what_to_do",
            string(
                "start the agent's server on the loopback, or set CONSOLE_AGENT_URL and CONSOLE_AGENT_PASSWORD",
            ),
        ),
    ])
}

fn is_success(status: u16) -> bool {
    (200..=299).contains(&status)
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

fn object(entries: Vec<(&str, JsonValue)>) -> JsonValue {
    let mut map = BTreeMap::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    JsonValue::Object(map)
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
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(map) => map.get(key),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&Vec<JsonValue>> {
        match self {
            JsonValue::Array(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            JsonValue::Object(value) => Some(value),
            _ => None,
        }
    }
}

fn write_json(value: &JsonValue, out: &mut String) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        JsonValue::Number(value) => {
            if value.is_finite() {
                out.push_str(&value.to_string());
            } else {
                out.push_str("null");
            }
        }
        JsonValue::String(value) => write_json_string(value, out),
        JsonValue::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(value, out);
            }
            out.push(']');
        }
        JsonValue::Object(values) => {
            out.push('{');
            for (index, (key, value)) in values.iter().enumerate() {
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

fn write_json_string(value: &str, out: &mut String) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if (character as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => out.push(character),
        }
    }
    out.push('"');
}

struct JsonParser<'a> {
    input: &'a [u8],
    position: usize,
}

impl<'a> JsonParser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            input: text.as_bytes(),
            position: 0,
        }
    }

    fn parse(mut self) -> Result<JsonValue, String> {
        self.skip_whitespace();
        let value = self.value()?;
        self.skip_whitespace();
        if self.position != self.input.len() {
            return Err("trailing characters after JSON value".to_string());
        }
        Ok(value)
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.position).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.position += 1;
        Some(byte)
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.position += 1;
        }
    }

    fn value(&mut self) -> Result<JsonValue, String> {
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => self.string().map(JsonValue::String),
            Some(b't') => {
                self.literal("true")?;
                Ok(JsonValue::Bool(true))
            }
            Some(b'f') => {
                self.literal("false")?;
                Ok(JsonValue::Bool(false))
            }
            Some(b'n') => {
                self.literal("null")?;
                Ok(JsonValue::Null)
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(other) => Err(format!("unexpected byte '{}'", other as char)),
            None => Err("unexpected end of JSON".to_string()),
        }
    }

    fn literal(&mut self, literal: &str) -> Result<(), String> {
        if self.input[self.position..].starts_with(literal.as_bytes()) {
            self.position += literal.len();
            Ok(())
        } else {
            Err(format!("expected {}", literal))
        }
    }

    fn string(&mut self) -> Result<String, String> {
        if self.bump() != Some(b'"') {
            return Err("expected a string".to_string());
        }

        let mut out = String::new();
        loop {
            let start = self.position;
            while let Some(byte) = self.peek() {
                if byte == b'"' || byte == b'\\' || byte < 0x20 {
                    break;
                }
                self.position += 1;
            }
            if start < self.position {
                let text = std::str::from_utf8(&self.input[start..self.position])
                    .map_err(|_| "invalid UTF-8 in JSON string".to_string())?;
                out.push_str(text);
            }

            match self.bump() {
                Some(b'"') => return Ok(out),
                Some(b'\\') => {
                    let escape = self
                        .bump()
                        .ok_or_else(|| "unterminated escape in JSON string".to_string())?;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let high = self.hex4()?;
                            if (0xD800..=0xDBFF).contains(&high) {
                                if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
                                    return Err(
                                        "high surrogate without a low surrogate".to_string()
                                    );
                                }
                                let low = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err("invalid low surrogate".to_string());
                                }
                                let scalar = 0x10000
                                    + (((high - 0xD800) as u32) << 10)
                                    + ((low - 0xDC00) as u32);
                                let character = char::from_u32(scalar)
                                    .ok_or_else(|| "invalid Unicode scalar".to_string())?;
                                out.push(character);
                            } else {
                                let character = char::from_u32(high as u32)
                                    .ok_or_else(|| "invalid Unicode escape".to_string())?;
                                out.push(character);
                            }
                        }
                        other => {
                            return Err(format!("invalid escape '\\{}'", other as char));
                        }
                    }
                }
                Some(_) => return Err("control character in JSON string".to_string()),
                None => return Err("unterminated JSON string".to_string()),
            }
        }
    }

    fn hex4(&mut self) -> Result<u16, String> {
        let mut value = 0u16;
        for _ in 0..4 {
            let byte = self
                .bump()
                .ok_or_else(|| "short Unicode escape".to_string())?;
            let digit = (byte as char)
                .to_digit(16)
                .ok_or_else(|| "invalid Unicode escape".to_string())?;
            value = value * 16 + digit as u16;
        }
        Ok(value)
    }

    fn number(&mut self) -> Result<JsonValue, String> {
        let start = self.position;
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.position += 1;
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }

        let text = std::str::from_utf8(&self.input[start..self.position])
            .map_err(|_| "invalid number".to_string())?;
        text.parse::<f64>()
            .map(JsonValue::Number)
            .map_err(|_| "invalid number".to_string())
    }

    fn array(&mut self) -> Result<JsonValue, String> {
        self.position += 1;
        let mut values = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.position += 1;
            return Ok(JsonValue::Array(values));
        }
        loop {
            self.skip_whitespace();
            values.push(self.value()?);
            self.skip_whitespace();
            match self.bump() {
                Some(b',') => continue,
                Some(b']') => break,
                _ => return Err("expected ',' or ']' in JSON array".to_string()),
            }
        }
        Ok(JsonValue::Array(values))
    }

    fn object(&mut self) -> Result<JsonValue, String> {
        self.position += 1;
        let mut values = BTreeMap::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.position += 1;
            return Ok(JsonValue::Object(values));
        }
        loop {
            self.skip_whitespace();
            let key = self.string()?;
            self.skip_whitespace();
            if self.bump() != Some(b':') {
                return Err("expected ':' in JSON object".to_string());
            }
            self.skip_whitespace();
            let value = self.value()?;
            values.insert(key, value);
            self.skip_whitespace();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => break,
                _ => return Err("expected ',' or '}' in JSON object".to_string()),
            }
        }
        Ok(JsonValue::Object(values))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BodyMode {
    Chunked,
    Length,
    UntilEof,
}

pub struct HttpStream {
    reader: Option<BufReader<TcpStream>>,
    mode: BodyMode,
    remaining: u64,
    chunk_remaining: usize,
    buffer: Vec<u8>,
    position: usize,
    done: bool,
}

impl HttpStream {
    pub fn read_line(&mut self) -> Option<String> {
        loop {
            if let Some(offset) = self.buffer[self.position..]
                .iter()
                .position(|byte| *byte == b'\n')
            {
                let end = self.position + offset;
                let mut line = self.buffer[self.position..=end].to_vec();
                self.position = end + 1;
                if line.last() == Some(&b'\n') {
                    line.pop();
                }
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                if self.position > 4096 {
                    self.buffer.drain(..self.position);
                    self.position = 0;
                }
                return Some(String::from_utf8_lossy(&line).into_owned());
            }

            if self.position > 0 {
                self.buffer.drain(..self.position);
                self.position = 0;
            }

            if !self.read_more() {
                if self.position < self.buffer.len() {
                    let line = self.buffer[self.position..].to_vec();
                    self.position = self.buffer.len();
                    return Some(String::from_utf8_lossy(&line).into_owned());
                }
                return None;
            }
        }
    }

    pub fn close(&mut self) {
        self.reader = None;
        self.buffer.clear();
        self.position = 0;
        self.done = true;
    }

    fn read_more(&mut self) -> bool {
        if self.done {
            return false;
        }

        match self.mode {
            BodyMode::Length => {
                if self.remaining == 0 {
                    self.done = true;
                    return false;
                }
                let want = self.remaining.min(8192) as usize;
                let mut temporary = vec![0u8; want];
                let read = match self.reader.as_mut() {
                    Some(reader) => reader.read(&mut temporary),
                    None => {
                        self.done = true;
                        return false;
                    }
                };
                match read {
                    Ok(0) => {
                        self.done = true;
                        false
                    }
                    Ok(count) => {
                        self.remaining -= count as u64;
                        self.buffer.extend_from_slice(&temporary[..count]);
                        true
                    }
                    Err(_) => {
                        self.done = true;
                        false
                    }
                }
            }
            BodyMode::UntilEof => {
                let mut temporary = vec![0u8; 8192];
                let read = match self.reader.as_mut() {
                    Some(reader) => reader.read(&mut temporary),
                    None => {
                        self.done = true;
                        return false;
                    }
                };
                match read {
                    Ok(0) => {
                        self.done = true;
                        false
                    }
                    Ok(count) => {
                        self.buffer.extend_from_slice(&temporary[..count]);
                        true
                    }
                    Err(_) => {
                        self.done = true;
                        false
                    }
                }
            }
            BodyMode::Chunked => {
                if self.chunk_remaining == 0 {
                    let mut line = String::new();
                    let read = match self.reader.as_mut() {
                        Some(reader) => reader.read_line(&mut line).unwrap_or(0),
                        None => {
                            self.done = true;
                            return false;
                        }
                    };
                    if read == 0 {
                        self.done = true;
                        return false;
                    }
                    let size_text = line.trim();
                    let size_text = size_text.split(';').next().unwrap_or("");
                    let size = usize::from_str_radix(size_text, 16).unwrap_or(0);
                    if size == 0 {
                        loop {
                            let mut trailer = String::new();
                            let read = match self.reader.as_mut() {
                                Some(reader) => reader.read_line(&mut trailer).unwrap_or(0),
                                None => 0,
                            };
                            if read == 0 || trailer.trim().is_empty() {
                                break;
                            }
                        }
                        self.done = true;
                        return false;
                    }
                    self.chunk_remaining = size;
                }

                let want = self.chunk_remaining.min(8192);
                let mut temporary = vec![0u8; want];
                let read = match self.reader.as_mut() {
                    Some(reader) => reader.read(&mut temporary),
                    None => {
                        self.done = true;
                        return false;
                    }
                };
                match read {
                    Ok(0) => {
                        self.done = true;
                        false
                    }
                    Ok(count) => {
                        self.chunk_remaining -= count;
                        self.buffer.extend_from_slice(&temporary[..count]);
                        if self.chunk_remaining == 0 {
                            let mut crlf = String::new();
                            if let Some(reader) = self.reader.as_mut() {
                                let _ = reader.read_line(&mut crlf);
                            }
                        }
                        true
                    }
                    Err(_) => {
                        self.done = true;
                        false
                    }
                }
            }
        }
    }
}

fn http_call(
    base_url: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &str,
) -> Option<HttpReply> {
    let (mut reader, status, response_headers) =
        send_request(base_url, method, path, headers, body)?;
    let body = read_body(&mut reader, &response_headers)?;
    Some(HttpReply {
        status,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn http_open_stream(
    base_url: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
) -> Option<HttpStream> {
    let (reader, _status, response_headers) =
        send_request(base_url, method, path, headers, "")?;

    let mode = if response_headers
        .get("transfer-encoding")
        .map(|value| value.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false)
    {
        BodyMode::Chunked
    } else if response_headers.contains_key("content-length") {
        BodyMode::Length
    } else {
        BodyMode::UntilEof
    };

    let remaining = response_headers
        .get("content-length")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(0);

    Some(HttpStream {
        reader: Some(reader),
        mode,
        remaining,
        chunk_remaining: 0,
        buffer: Vec::new(),
        position: 0,
        done: false,
    })
}

fn send_request(
    base_url: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &str,
) -> Option<(BufReader<TcpStream>, u16, BTreeMap<String, String>)> {
    let (host, port, base_path) = parse_base_url(base_url)?;
    let mut stream = TcpStream::connect((host.as_str(), port)).ok()?;
    let path = request_path(&base_path, path);

    let mut request = format!("{} {} HTTP/1.1\r\n", method, path);
    for (name, value) in headers {
        request.push_str(name);
        request.push_str(": ");
        request.push_str(value);
        request.push_str("\r\n");
    }
    request.push_str("Connection: close\r\n");
    if !body.is_empty() || !matches!(method, "GET" | "HEAD") {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    request.push_str(body);

    stream.write_all(request.as_bytes()).ok()?;
    stream.flush().ok()?;

    let mut reader = BufReader::new(stream);
    let (status, headers) = read_response_head(&mut reader)?;
    Some((reader, status, headers))
}

fn parse_base_url(base_url: &str) -> Option<(String, u16, String)> {
    let (scheme, rest) = match base_url.split_once("://") {
        Some((scheme, rest)) => (scheme, rest),
        None => ("http", base_url),
    };
    if !scheme.eq_ignore_ascii_case("http") {
        return None;
    }

    let (authority, base_path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        return None;
    }

    let (host, port) = if let Some(after_bracket) = authority.strip_prefix('[') {
        let (host, remainder) = after_bracket.split_once(']')?;
        let port = remainder
            .strip_prefix(':')
            .and_then(|port| port.parse::<u16>().ok())
            .unwrap_or(80);
        (host.to_string(), port)
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        if port.bytes().all(|byte| byte.is_ascii_digit()) && !port.is_empty() {
            (
                host.to_string(),
                port.parse::<u16>().unwrap_or(80),
            )
        } else {
            (authority.to_string(), 80)
        }
    } else {
        (authority.to_string(), 80)
    };

    Some((host, port, base_path.trim_end_matches('/').to_string()))
}

fn request_path(base_path: &str, path: &str) -> String {
    let path = if path.is_empty() { "/" } else { path };
    if base_path.is_empty() {
        if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{}", path)
        }
    } else if path.starts_with('/') {
        format!("{}{}", base_path, path)
    } else {
        format!("{}/{}", base_path, path)
    }
}

fn read_response_head(
    reader: &mut BufReader<TcpStream>,
) -> Option<(u16, BTreeMap<String, String>)> {
    let mut status_line = String::new();
    if reader.read_line(&mut status_line).ok()? == 0 {
        return None;
    }
    let mut parts = status_line.split_whitespace();
    let _version = parts.next()?;
    let status = parts.next()?.parse::<u16>().ok()?;

    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let line = line.trim_end_matches(|character| character == '\r' || character == '\n');
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(
                name.trim().to_ascii_lowercase(),
                value.trim().to_string(),
            );
        }
    }

    Some((status, headers))
}

fn read_body(
    reader: &mut BufReader<TcpStream>,
    headers: &BTreeMap<String, String>,
) -> Option<Vec<u8>> {
    let chunked = headers
        .get("transfer-encoding")
        .map(|value| value.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);
    if chunked {
        return read_chunked_body(reader);
    }

    if let Some(length) = headers
        .get("content-length")
        .and_then(|value| value.trim().parse::<usize>().ok())
    {
        let mut body = vec![0u8; length];
        reader.read_exact(&mut body).ok()?;
        return Some(body);
    }

    let mut body = Vec::new();
    reader.read_to_end(&mut body).ok()?;
    Some(body)
}

fn read_chunked_body(reader: &mut BufReader<TcpStream>) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let mut size_line = String::new();
        if reader.read_line(&mut size_line).ok()? == 0 {
            return Some(body);
        }
        let size_text = size_line.trim();
        let size_text = size_text.split(';').next().unwrap_or("");
        let size = usize::from_str_radix(size_text, 16).ok()?;
        if size == 0 {
            loop {
                let mut trailer = String::new();
                if reader.read_line(&mut trailer).ok()? == 0 || trailer.trim().is_empty() {
                    break;
                }
            }
            return Some(body);
        }

        let mut chunk = vec![0u8; size];
        reader.read_exact(&mut chunk).ok()?;
        body.extend_from_slice(&chunk);

        let mut crlf = String::new();
        reader.read_line(&mut crlf).ok()?;
    }
}
