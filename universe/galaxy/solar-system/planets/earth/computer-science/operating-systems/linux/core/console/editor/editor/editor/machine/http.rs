//! A minimal HTTP/1.1 client over TCP: buffered reading, header parsing and
//! chunked transfer decoding.

use std::io::{self, Read, Write};
use std::net::TcpStream;

/// A complete HTTP reply: status code, headers and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// A buffered byte reader over a stream.
#[derive(Debug)]
pub struct ByteReader<R: Read> {
    port: R,
    buffer: Vec<u8>,
}

impl<R: Read> ByteReader<R> {
    /// A reader with an empty buffer over `port`.
    pub fn new(port: R) -> Self {
        Self {
            port,
            buffer: Vec::new(),
        }
    }

    /// The underlying stream.
    pub fn port(&self) -> &R {
        &self.port
    }

    /// Pull more bytes into the buffer; false at end of input.
    fn refill(&mut self) -> bool {
        let mut chunk = [0u8; 4096];
        loop {
            match self.port.read(&mut chunk) {
                Ok(0) => return false,
                Ok(n) => {
                    self.buffer.extend_from_slice(&chunk[..n]);
                    return true;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return false,
            }
        }
    }

    /// The next line, without its newline and trailing carriage return;
    /// `None` once the stream is exhausted.
    pub fn line(&mut self) -> Option<String> {
        loop {
            if let Some(index) = index_of_byte(&self.buffer, b'\n') {
                let line = String::from_utf8_lossy(&self.buffer[..index]).into_owned();
                self.buffer.drain(..=index);
                return Some(drop_carriage_return(line));
            }
            if !self.refill() {
                let rest = std::mem::take(&mut self.buffer);
                if rest.is_empty() {
                    return None;
                }
                return Some(String::from_utf8_lossy(&rest).into_owned());
            }
        }
    }

    /// Up to `size` bytes from the stream, decoded as UTF-8.
    pub fn bytes(&mut self, size: usize) -> String {
        let mut out: Vec<u8> = Vec::new();
        loop {
            if out.len() >= size {
                return String::from_utf8_lossy(&out).into_owned();
            }
            let take = (size - out.len()).min(self.buffer.len());
            out.extend(self.buffer.drain(..take));
            if take == 0 && !self.refill() {
                return String::from_utf8_lossy(&out).into_owned();
            }
        }
    }

    /// The rest of the stream after the buffered bytes.
    pub fn rest(&mut self) -> String {
        let mut out = std::mem::take(&mut self.buffer);
        let _ = self.port.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
    }
}

/// An open HTTP response stream.
#[derive(Debug)]
pub struct HttpStream<R: Read> {
    chunked: bool,
    reader: ByteReader<R>,
    buffer: String,
}

impl<R: Read> HttpStream<R> {
    /// The underlying stream.
    pub fn port(&self) -> &R {
        self.reader.port()
    }

    /// Whether the body uses chunked transfer encoding.
    pub fn is_chunked(&self) -> bool {
        self.chunked
    }

    /// The next line of the body, decoded if it is chunked.
    pub fn line(&mut self) -> Option<String> {
        if self.chunked {
            chunked_line(&mut self.reader, &mut self.buffer)
        } else {
            self.reader.line()
        }
    }
}

/// Perform a request and read the whole reply; `None` on any failure.
pub fn http_call(
    base_url: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &str,
) -> Option<HttpReply> {
    let (host, port) = parse_url(base_url)?;
    let mut stream = TcpStream::connect((host.as_str(), port)).ok()?;
    write_request(&mut stream, method, path, headers, body, false).ok()?;
    let mut reader = ByteReader::new(stream);
    let status = read_status(&mut reader);
    let headers = read_headers(&mut reader);
    let body = read_body(&mut reader, &headers);
    Some(HttpReply {
        status,
        headers,
        body,
    })
}

/// Perform a request and leave a successful (2xx) reply open for reading;
/// `None` on any failure or non-2xx status.
pub fn http_open_stream(
    base_url: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
) -> Option<HttpStream<TcpStream>> {
    let (host, port) = parse_url(base_url)?;
    let mut stream = TcpStream::connect((host.as_str(), port)).ok()?;
    write_request(&mut stream, method, path, headers, "", true).ok()?;
    let mut reader = ByteReader::new(stream);
    let status = read_status(&mut reader);
    let reply_headers = read_headers(&mut reader);
    if (200..300).contains(&status) {
        Some(HttpStream {
            chunked: chunked_body(&reply_headers),
            reader,
            buffer: String::new(),
        })
    } else {
        None
    }
}

/// Write the request line, headers and body to `out`.
fn write_request<W: Write>(
    out: &mut W,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &str,
    keep_alive: bool,
) -> io::Result<()> {
    write!(out, "{} {} HTTP/1.1\r\n", method, path)?;
    for (name, value) in headers {
        write!(out, "{}: {}\r\n", name, value)?;
    }
    if !body.is_empty() {
        write!(out, "Content-Length: {}\r\n", body.len())?;
    }
    write!(
        out,
        "Connection: {}\r\n\r\n",
        if keep_alive { "keep-alive" } else { "close" }
    )?;
    if !body.is_empty() {
        out.write_all(body.as_bytes())?;
    }
    out.flush()
}

/// Parse `scheme://host[:port][/path]` (or a bare `host[:port]`) into a host
/// and port; the default port is 80, or 443 for https.
fn parse_url(url: &str) -> Option<(String, u16)> {
    let (scheme, rest) = match url.find("://") {
        Some(index) => (&url[..index], &url[index + 3..]),
        None => ("http", url),
    };
    let end = rest
        .find(|c: char| c == '/' || c == '?' || c == '#')
        .unwrap_or(rest.len());
    let authority = &rest[..end];
    let authority = match authority.rfind('@') {
        Some(index) => &authority[index + 1..],
        None => authority,
    };
    if authority.is_empty() {
        return None;
    }
    let default_port = if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        80
    };
    if let Some(after_bracket) = authority.strip_prefix('[') {
        let close = after_bracket.find(']')?;
        let host = &after_bracket[..close];
        if host.is_empty() {
            return None;
        }
        let port = match after_bracket[close + 1..].strip_prefix(':') {
            Some(port) => port.parse().ok()?,
            None => default_port,
        };
        return Some((host.to_string(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, port))
            if !host.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            let port = if port.is_empty() {
                default_port
            } else {
                port.parse().ok()?
            };
            Some((host.to_string(), port))
        }
        _ => Some((authority.to_string(), default_port)),
    }
}

fn index_of_byte(buffer: &[u8], byte: u8) -> Option<usize> {
    buffer.iter().position(|&candidate| candidate == byte)
}

fn drop_carriage_return(mut line: String) -> String {
    if line.ends_with('\r') {
        line.pop();
    }
    line
}

fn read_status<R: Read>(reader: &mut ByteReader<R>) -> u16 {
    match reader.line() {
        None => 0,
        Some(line) => status_of_line(&line),
    }
}

fn status_of_line(line: &str) -> u16 {
    let mut parts = line.split_whitespace();
    parts.next();
    parts.next().and_then(|code| code.parse().ok()).unwrap_or(0)
}

fn read_headers<R: Read>(reader: &mut ByteReader<R>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    while let Some(line) = reader.line() {
        if line.trim().is_empty() {
            break;
        }
        out.push(header_pair(&line));
    }
    out
}

fn header_pair(line: &str) -> (String, String) {
    match line.split_once(':') {
        Some((name, value)) => (name.trim().to_string(), value.trim().to_string()),
        None => (String::new(), String::new()),
    }
}

/// The value of the first header named `name`, case-insensitively.
pub fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn chunked_body(headers: &[(String, String)]) -> bool {
    header_value(headers, "transfer-encoding")
        .map(|encoding| encoding.to_lowercase().contains("chunked"))
        .unwrap_or(false)
}

/// The next line of an open stream.
pub fn http_stream_line<R: Read>(stream: &mut HttpStream<R>) -> Option<String> {
    stream.line()
}

fn chunked_line<R: Read>(reader: &mut ByteReader<R>, buffer: &mut String) -> Option<String> {
    loop {
        if let Some((line, rest)) = first_line(buffer) {
            *buffer = rest;
            return Some(line);
        }
        if !fill_chunk(reader, buffer) {
            return None;
        }
    }
}

fn first_line(text: &str) -> Option<(String, String)> {
    text.find('\n')
        .map(|index| (text[..index].to_string(), text[index + 1..].to_string()))
}

fn fill_chunk<R: Read>(reader: &mut ByteReader<R>, buffer: &mut String) -> bool {
    loop {
        let size_line = match reader.line() {
            Some(line) => line,
            None => {
                buffer.clear();
                return false;
            }
        };
        if size_line.trim().is_empty() {
            continue;
        }
        match chunk_size(&size_line) {
            Some(size) if size > 0 => {
                let chunk = reader.bytes(size);
                reader.line();
                buffer.push_str(&chunk);
                return true;
            }
            _ => {
                buffer.clear();
                return false;
            }
        }
    }
}

fn read_body<R: Read>(reader: &mut ByteReader<R>, headers: &[(String, String)]) -> String {
    if chunked_body(headers) {
        read_chunks(reader)
    } else {
        let length = header_value(headers, "content-length")
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(0);
        if length > 0 {
            reader.bytes(length)
        } else {
            reader.rest()
        }
    }
}

fn read_chunks<R: Read>(reader: &mut ByteReader<R>) -> String {
    let mut out = String::new();
    loop {
        let line = match reader.line() {
            Some(line) if !line.trim().is_empty() => line,
            _ => return out,
        };
        let chunk = match chunk_size(&line) {
            Some(size) if size > 0 => reader.bytes(size),
            _ => String::new(),
        };
        reader.line();
        out.push_str(&chunk);
    }
}

fn chunk_size(line: &str) -> Option<usize> {
    let size = line.split(';').next().unwrap_or("").trim();
    usize::from_str_radix(size, 16).ok()
}
