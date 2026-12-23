//! The opencode server's HTTP side: the conversations it already holds.
//!
//! The ACP agent in [`crate::client`] runs a live turn, but the session list
//! and the history belong to the opencode server. This module finds that
//! server the same way the shell does -- through the console server's
//! `/api/opencode` and `/api/opencode/pair` doors -- and reads its JSON API
//! with a small blocking HTTP client built on the standard library.
//!
//! # The flow
//!
//! ```text
//! ConsoleServer::from_env()          // CONSOLE_SERVER_ADDR, 127.0.0.1:8080
//!   .status()                        -> { port, up }
//!   .pair_url()                      -> http://127.0.0.1:<port>/auth/connect/<code>
//! OpencodeServer::at(port)
//!   .sessions()                      -> the list the picker shows
//!   (on 401) redeem the pairing link -> token -> basic auth
//! ```
//!
//! [`startup`] is the decision the shell makes: sessions when the server
//! answers, the plain ACP fallback when it does not.

use serde_json::Value;
use std::fmt;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

/// How long to wait for a local server to accept and answer.
const CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
const READ_TIMEOUT: Duration = Duration::from_millis(1500);

/// The address of the console server that knows where opencode listens.
pub const DEFAULT_CONSOLE_ADDR: &str = "127.0.0.1:8080";

/// What went wrong talking to a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerError {
    /// Nothing answered at the address.
    Unreachable(String),
    /// The opencode server wants a password the client does not have.
    Unauthorized,
    /// The server answered with an error status.
    Http { status: u16, body: String },
    /// The answer was not the JSON this module expected.
    BadAnswer(String),
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(why) => write!(f, "cannot reach {why}"),
            Self::Unauthorized => write!(f, "the opencode server wants a password (pairing needed)"),
            Self::Http { status, body } if body.is_empty() => {
                write!(f, "the server answered HTTP {status}")
            }
            Self::Http { status, body } => write!(f, "the server answered HTTP {status}: {body}"),
            Self::BadAnswer(why) => write!(f, "unexpected answer: {why}"),
        }
    }
}

impl std::error::Error for ServerError {}

/// A plain `http://host:port/path` URL, split for the socket client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpUrl {
    /// The host, `[::1]` kept bracketed.
    pub host: String,
    /// The port.
    pub port: u16,
    /// The path and query, starting with `/`.
    pub path: String,
}

impl HttpUrl {
    /// The loopback URL of a local server.
    pub fn local(port: u16, path: impl Into<String>) -> Self {
        Self {
            host: String::from("127.0.0.1"),
            port,
            path: path.into(),
        }
    }

    /// Split `http://host:port/path`. Only plain http is read.
    pub fn parse(url: &str) -> Option<Self> {
        let rest = url.strip_prefix("http://")?;
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, "/"),
        };
        let (host, port) = split_host_port(authority)?;
        Some(Self {
            host,
            port,
            path: String::from(path),
        })
    }
}

/// Split `host:port`, keeping an IPv6 host in brackets.
fn split_host_port(authority: &str) -> Option<(String, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = after.strip_prefix(':')?.parse().ok()?;
        return Some((format!("[{host}]"), port));
    }
    let (host, port) = authority.rsplit_once(':')?;
    if host.is_empty() {
        return None;
    }
    Some((host.to_string(), port.parse().ok()?))
}

/// Percent-encode a query value: everything but unreserved characters.
fn encode_query(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// One HTTP answer, headers dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    /// The status code.
    pub status: u16,
    /// The body as text.
    pub body: String,
}

fn request(
    url: &HttpUrl,
    method: &str,
    headers: &[(&str, String)],
    body: Option<&str>,
) -> Result<HttpResponse, ServerError> {
    let authority = format!("{}:{}", url.host, url.port);
    let addrs: Vec<SocketAddr> = authority
        .to_socket_addrs()
        .map_err(|error| ServerError::Unreachable(format!("{authority}: {error}")))?
        .collect();
    let socket = addrs
        .first()
        .copied()
        .ok_or_else(|| ServerError::Unreachable(authority.clone()))?;
    let mut stream = TcpStream::connect_timeout(&socket, CONNECT_TIMEOUT)
        .map_err(|error| ServerError::Unreachable(format!("{authority}: {error}")))?;
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));

    let mut head = format!(
        "{method} {} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n",
        url.path
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = body {
        head.push_str("Content-Type: application/json\r\n");
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .map_err(|error| ServerError::Unreachable(format!("{authority}: {error}")))?;
    if let Some(body) = body {
        stream
            .write_all(body.as_bytes())
            .map_err(|error| ServerError::Unreachable(format!("{authority}: {error}")))?;
    }

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|error| ServerError::Unreachable(format!("{authority}: {error}")))?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| ServerError::BadAnswer(String::from("no end of headers")))?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| ServerError::BadAnswer(String::from("no status line")))?;
    Ok(HttpResponse {
        status,
        body: body.to_string(),
    })
}

/// Turn an error status into an error, and 2xx into success.
fn expect_ok(answer: &HttpResponse) -> Result<(), ServerError> {
    match answer.status {
        200..=299 => Ok(()),
        401 => Err(ServerError::Unauthorized),
        status => Err(ServerError::Http {
            status,
            body: answer.body.trim().to_string(),
        }),
    }
}

/// Where the shell finds opencode: the console server's address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleServer {
    /// `host:port`, from `CONSOLE_SERVER_ADDR` or 127.0.0.1:8080.
    pub addr: String,
}

impl ConsoleServer {
    /// Read the address from the environment, as the shell does.
    pub fn from_env() -> Self {
        Self {
            addr: std::env::var("CONSOLE_SERVER_ADDR")
                .unwrap_or_else(|_| String::from(DEFAULT_CONSOLE_ADDR)),
        }
    }

    /// Use a known address.
    pub fn new(addr: impl Into<String>) -> Self {
        Self { addr: addr.into() }
    }

    fn url(&self, path: &str) -> Result<HttpUrl, ServerError> {
        HttpUrl::parse(&format!("http://{}{}", self.addr, path))
            .ok_or_else(|| ServerError::BadAnswer(format!("bad console address: {}", self.addr)))
    }

    /// Ask which port opencode listens on, and whether it is up.
    pub fn status(&self) -> Result<OpencodeStatus, ServerError> {
        let answer = request(&self.url("/api/opencode")?, "GET", &[], None)?;
        expect_ok(&answer)?;
        OpencodeStatus::from_json(&answer.body)
    }

    /// One fresh pairing link, when opencode needs a password.
    pub fn pair_url(&self) -> Result<Option<String>, ServerError> {
        let answer = request(&self.url("/api/opencode/pair")?, "GET", &[], None)?;
        expect_ok(&answer)?;
        let value: Value = serde_json::from_str(&answer.body)
            .map_err(|error| ServerError::BadAnswer(error.to_string()))?;
        Ok(value
            .get("url")
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
            .map(str::to_string))
    }
}

/// The console server's report of the opencode service.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OpencodeStatus {
    /// The port it listens on.
    pub port: u16,
    /// Whether something accepts connections there.
    pub up: bool,
}

impl OpencodeStatus {
    /// Read `{"port":4096,"up":true}`.
    pub fn from_json(text: &str) -> Result<Self, ServerError> {
        let value: Value = serde_json::from_str(text)
            .map_err(|error| ServerError::BadAnswer(error.to_string()))?;
        Ok(Self {
            port: value.get("port").and_then(Value::as_u64).unwrap_or(0) as u16,
            up: value.get("up").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// One conversation the opencode server holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerSession {
    /// The id, such as `ses_...`, that ACP `session/load` also takes.
    pub id: String,
    /// The title the user sees.
    pub title: String,
    /// When it last changed, Unix milliseconds.
    pub updated: u64,
    /// Whether its agent is running right now.
    pub running: bool,
    /// The session it was forked or spawned from.
    pub parent: Option<String>,
}

/// The opencode HTTP API, at one port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpencodeServer {
    port: u16,
    token: Option<String>,
    /// The folder whose sessions are listed; ACP can only attach to those.
    directory: Option<String>,
}

impl OpencodeServer {
    /// The server on a port, unauthenticated.
    pub fn at(port: u16) -> Self {
        Self {
            port,
            token: None,
            directory: None,
        }
    }

    /// Sign requests with a session token from a pairing link.
    pub fn with_token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    /// Only list sessions of this folder.
    pub fn in_directory(mut self, directory: impl Into<String>) -> Self {
        self.directory = Some(directory.into());
        self
    }

    /// The port it speaks to.
    pub fn port(&self) -> u16 {
        self.port
    }

    fn sessions_path(&self) -> String {
        let mut path = String::from("/api/session?order=desc&limit=50&parentID=null");
        if let Some(directory) = &self.directory {
            path.push_str("&directory=");
            path.push_str(&encode_query(directory));
        }
        path
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        match &self.token {
            Some(token) => vec![("Authorization", basic_auth("opencode", token))],
            None => Vec::new(),
        }
    }

    fn get(&self, path: &str) -> Result<HttpResponse, ServerError> {
        request(&HttpUrl::local(self.port, path), "GET", &self.headers(), None)
    }

    /// Every root session, newest first, as one page.
    pub fn list_sessions(&self) -> Result<Vec<ServerSession>, ServerError> {
        let answer = self.get(&self.sessions_path())?;
        expect_ok(&answer)?;
        parse_sessions(&answer.body)
    }

    /// The sessions whose agent is running right now.
    pub fn active_sessions(&self) -> Result<Vec<String>, ServerError> {
        let answer = self.get("/api/session/active")?;
        expect_ok(&answer)?;
        parse_active(&answer.body)
    }

    /// The list with the running ones marked. An active check that fails is
    /// not fatal: the list is still worth showing.
    pub fn sessions(&self) -> Result<Vec<ServerSession>, ServerError> {
        let mut sessions = self.list_sessions()?;
        if let Ok(active) = self.active_sessions() {
            for session in &mut sessions {
                session.running = active.iter().any(|id| id == &session.id);
            }
        }
        Ok(sessions)
    }
}

/// What AI mode starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Startup {
    /// The server answered: pick one of its sessions, or start a new one.
    Sessions {
        /// The server to refresh the list from.
        server: OpencodeServer,
        /// The conversations it holds.
        sessions: Vec<ServerSession>,
    },
    /// The server did not answer: use ACP alone, and say why.
    Acp(String),
}

/// Probe the opencode server and decide what AI mode starts with.
pub fn startup(console: &ConsoleServer, directory: &str) -> Startup {
    startup_from(connect(console, directory))
}

/// The decision itself, so it can be tested without a server.
pub fn startup_from(probe: Result<(OpencodeServer, Vec<ServerSession>), ServerError>) -> Startup {
    match probe {
        Ok((server, sessions)) => Startup::Sessions { server, sessions },
        Err(error) => Startup::Acp(error.to_string()),
    }
}

/// Find the server, pair when it asks for a password, and read its sessions.
pub fn connect(
    console: &ConsoleServer,
    directory: &str,
) -> Result<(OpencodeServer, Vec<ServerSession>), ServerError> {
    let status = console.status()?;
    if !status.up {
        return Err(ServerError::Unreachable(format!(
            "opencode on port {}",
            status.port
        )));
    }
    let server = OpencodeServer::at(status.port).in_directory(directory);
    match server.sessions() {
        Ok(sessions) => Ok((server, sessions)),
        Err(ServerError::Unauthorized) => {
            let url = console.pair_url()?.ok_or(ServerError::Unauthorized)?;
            let token = redeem(&url)?;
            let paired = server.with_token(token);
            let sessions = paired.sessions()?;
            Ok((paired, sessions))
        }
        Err(error) => Err(error),
    }
}

/// Redeem a pairing link for a session token.
fn redeem(url: &str) -> Result<String, ServerError> {
    let parsed = HttpUrl::parse(url)
        .ok_or_else(|| ServerError::BadAnswer(format!("bad pairing link: {url}")))?;
    let answer = request(
        &parsed,
        "GET",
        &[("Accept", String::from("application/json"))],
        None,
    )?;
    expect_ok(&answer)?;
    let value: Value = serde_json::from_str(&answer.body)
        .map_err(|error| ServerError::BadAnswer(error.to_string()))?;
    value
        .get("token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| ServerError::BadAnswer(String::from("the pairing link gave no token")))
}

/// Read the `data` array of a session list.
pub fn parse_sessions(text: &str) -> Result<Vec<ServerSession>, ServerError> {
    let value: Value = serde_json::from_str(text)
        .map_err(|error| ServerError::BadAnswer(error.to_string()))?;
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| ServerError::BadAnswer(String::from("no data list")))?;
    Ok(data.iter().filter_map(parse_session).collect())
}

fn parse_session(value: &Value) -> Option<ServerSession> {
    let id = value.get("id")?.as_str()?.to_string();
    let title = value
        .get("title")
        .and_then(Value::as_str)
        .filter(|title| !title.trim().is_empty())
        .unwrap_or("(untitled)")
        .to_string();
    let updated = value
        .get("time")
        .and_then(|time| time.get("updated"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let parent = value
        .get("parentID")
        .and_then(Value::as_str)
        .map(str::to_string);
    Some(ServerSession {
        id,
        title,
        updated,
        running: false,
        parent,
    })
}

/// Read the ids of `{"data":{"ses_...":{"type":"running"}}}`.
pub fn parse_active(text: &str) -> Result<Vec<String>, ServerError> {
    let value: Value = serde_json::from_str(text)
        .map_err(|error| ServerError::BadAnswer(error.to_string()))?;
    let data = value
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| ServerError::BadAnswer(String::from("no data object")))?;
    Ok(data
        .iter()
        .filter(|(_, state)| state.get("type").and_then(Value::as_str) == Some("running"))
        .map(|(id, _)| id.clone())
        .collect())
}

/// The `Authorization` value for the opencode server: basic auth as
/// `opencode:<password or session token>`.
pub fn basic_auth(user: &str, password: &str) -> String {
    format!("Basic {}", base64(format!("{user}:{password}").as_bytes()))
}

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let first = chunk[0] as u32;
        let second = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let third = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let joined = (first << 16) | (second << 8) | third;
        out.push(ALPHABET[((joined >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((joined >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((joined >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(joined & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// The pairing code at the end of `/auth/connect/<code>`.
pub fn pair_code(url: &str) -> Option<String> {
    let parsed = HttpUrl::parse(url)?;
    let code = parsed.path.strip_prefix("/auth/connect/")?;
    let code = code.split('?').next().unwrap_or(code).trim_end_matches('/');
    (!code.is_empty()).then(|| code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_split_into_host_and_port() {
        assert_eq!(
            split_host_port("127.0.0.1:8080"),
            Some((String::from("127.0.0.1"), 8080))
        );
        assert_eq!(
            split_host_port("[::1]:9000"),
            Some((String::from("[::1]"), 9000))
        );
        assert_eq!(split_host_port("nohost"), None);
    }

    #[test]
    fn a_local_url_keeps_its_path_and_query() {
        let url = HttpUrl::local(4096, "/api/session?order=desc&limit=50&parentID=null");
        assert_eq!(url.host, "127.0.0.1");
        assert_eq!(url.port, 4096);
        assert!(url.path.starts_with("/api/session?"));
        assert!(url.path.contains("order=desc"));
    }

    #[test]
    fn a_directory_is_encoded_into_the_session_url() {
        let server = OpencodeServer::at(4096).in_directory("/root/my dir");
        let path = server.sessions_path();
        assert!(path.starts_with("/api/session?"));
        assert!(path.contains("parentID=null"));
        assert!(path.contains("directory=%2Froot%2Fmy%20dir"));
    }

    #[test]
    fn a_pairing_link_splits_for_the_socket_client() {
        let url = HttpUrl::parse("http://127.0.0.1:4096/auth/connect/abc123").expect("url");
        assert_eq!(url.host, "127.0.0.1");
        assert_eq!(url.port, 4096);
        assert_eq!(url.path, "/auth/connect/abc123");
        assert_eq!(pair_code("http://127.0.0.1:4096/auth/connect/abc123"), Some(String::from("abc123")));
        assert_eq!(pair_code("http://127.0.0.1:4096/api/session"), None);
    }

    #[test]
    fn sessions_parse_title_time_and_parent() {
        let text = r#"{"data":[
            {"id":"ses_1","title":"fix the box","time":{"created":1,"updated":1700000000000}},
            {"id":"ses_2","time":{"updated":1699999999000},"parentID":"ses_1"}
        ],"cursor":{}}"#;
        let sessions = parse_sessions(text).expect("sessions");
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].id, "ses_1");
        assert_eq!(sessions[0].title, "fix the box");
        assert_eq!(sessions[0].updated, 1_700_000_000_000);
        assert_eq!(sessions[1].title, "(untitled)");
        assert_eq!(sessions[1].parent.as_deref(), Some("ses_1"));
    }

    #[test]
    fn a_bad_session_answer_is_reported() {
        assert!(matches!(
            parse_sessions("not json"),
            Err(ServerError::BadAnswer(_))
        ));
        assert!(matches!(
            parse_sessions("{\"other\":[]}"),
            Err(ServerError::BadAnswer(_))
        ));
    }

    #[test]
    fn active_sessions_keep_only_running_ones() {
        let text = r#"{"data":{"ses_1":{"type":"running"},"ses_2":{"type":"idle"}}}"#;
        assert_eq!(parse_active(text).expect("active"), vec![String::from("ses_1")]);
    }

    #[test]
    fn the_console_status_parses() {
        let status = OpencodeStatus::from_json("{\"port\":4096,\"up\":true}").expect("status");
        assert_eq!(status, OpencodeStatus { port: 4096, up: true });
    }

    #[test]
    fn the_startup_decision_falls_back_to_acp() {
        let down = startup_from(Err(ServerError::Unreachable(String::from("opencode"))));
        assert_eq!(down, Startup::Acp(String::from("cannot reach opencode")));
        let up = startup_from(Ok((OpencodeServer::at(1), Vec::new())));
        assert!(matches!(up, Startup::Sessions { .. }));
    }

    #[test]
    fn basic_auth_is_base64_of_user_and_password() {
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(b"opencode:token"), "b3BlbmNvZGU6dG9rZW4=");
        assert_eq!(basic_auth("opencode", "token"), "Basic b3BlbmNvZGU6dG9rZW4=");
    }

}
