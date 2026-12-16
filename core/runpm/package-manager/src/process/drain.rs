//! drain.rs -- read a child's stdout/stderr line by line: redact it,
//! forward it to the log port and to on-progress, keep a bounded tail.
//! It must not spawn a process, wait for one, or judge the outcome.

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

/// A shared output port for a run's log.
pub type LogPort = Arc<Mutex<Box<dyn Write + Send>>>;

static CURRENT_RUN_LOG_PORT: OnceLock<Mutex<Option<LogPort>>> = OnceLock::new();

fn current_run_log_port_cell() -> &'static Mutex<Option<LogPort>> {
    CURRENT_RUN_LOG_PORT.get_or_init(|| Mutex::new(None))
}

/// When set, full output streams here line by line (bounded memory).
///
/// Returns a clone of the current port handle; use
/// [`set_current_run_log_port`] to replace it.
pub fn current_run_log_port() -> Option<LogPort> {
    current_run_log_port_cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Replaces the current run log port. `None` keeps output in the bounded
/// tail only.
pub fn set_current_run_log_port(port: Option<LogPort>) {
    *current_run_log_port_cell()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = port;
}

// ---------------------------------------------------------------------------
// Redaction (S-8): URL passwords and secret assignments never reach logs.

/// Removes URL passwords and secret assignments from `s`.
pub fn redact_credentials(s: &str) -> String {
    let no_url_pass = redact_url_passwords(s);
    redact_secret_assignments(&no_url_pass)
}

fn redact_url_passwords(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut i = 0;

    while i + 3 <= bytes.len() {
        if &bytes[i..i + 3] == b"://" {
            let segment_start = i + 3;
            let mut end = segment_start;
            while end < bytes.len() && bytes[end] != b'/' && bytes[end] != b'@' {
                end += 1;
            }

            let has_user_and_password = end < bytes.len()
                && bytes[end] == b'@'
                && bytes
                    .get(segment_start + 1..end)
                    .map_or(false, |segment| segment.contains(&b':'));

            if has_user_and_password {
                out.push_str(&s[copied..i]);
                out.push_str("://<redacted>@");
                i = end + 1;
                copied = i;
                continue;
            }
        }
        i += 1;
    }

    out.push_str(&s[copied..]);
    out
}

fn redact_secret_assignments(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut copied = 0;
    let mut i = 0;

    while i < bytes.len() {
        if let Some((group1_end, secret_end)) = secret_assignment_at(bytes, i) {
            out.push_str(&s[copied..i]);
            out.push_str(&s[i..group1_end]);
            out.push_str("<redacted>");
            i = secret_end;
            copied = i;
        } else {
            i += 1;
        }
    }

    out.push_str(&s[copied..]);
    out
}

fn secret_assignment_at(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    const KEYWORDS: [&[u8]; 4] = [b"token", b"passwd", b"password", b"secret"];

    let keyword_len = KEYWORDS.iter().find_map(|&keyword| {
        let end = start + keyword.len();
        if end <= bytes.len() && bytes[start..end].eq_ignore_ascii_case(keyword) {
            Some(keyword.len())
        } else {
            None
        }
    })?;

    let mut i = start + keyword_len;
    if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
        i += 1;
    }
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i >= bytes.len() || (bytes[i] != b':' && bytes[i] != b'=') {
        return None;
    }
    i += 1;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }

    let group1_end = i;
    if i >= bytes.len() || matches!(bytes[i], b' ' | b'\t' | b'\n') {
        return None;
    }
    while i < bytes.len() && !matches!(bytes[i], b' ' | b'\t' | b'\n') {
        i += 1;
    }

    Some((group1_end, i))
}

// ---------------------------------------------------------------------------
// Output collection: bounded tail buffer, full text to the log port, one
// on-progress call per line when given. Drain threads end on EOF, which is
// an event, never a clock.

/// Starts a thread that reads `input` until EOF, redacts each line, forwards
/// it to `log_port` and `on_progress`, and keeps a bounded tail in
/// `lines_box` (newest first).
pub fn drain_thread<R, F>(
    mut input: R,
    log_port: Option<LogPort>,
    lines_box: Arc<Mutex<Vec<String>>>,
    limit: usize,
    mut on_progress: Option<F>,
) -> JoinHandle<io::Result<()>>
where
    R: BufRead + Send + 'static,
    F: FnMut(&str) + Send + 'static,
{
    std::thread::spawn(move || -> io::Result<()> {
        while let Some(line) = read_line_any(&mut input)? {
            let clean = redact_credentials(&line);

            if std::env::var_os("RUNPM_LIVE").is_some() {
                eprintln!("{}", clean);
            }
            if let Some(port) = log_port.as_ref() {
                let mut writer = port
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                writeln!(writer, "{}", clean)?;
            }
            if let Some(callback) = on_progress.as_mut() {
                callback(&clean);
            }

            let mut tail = lines_box
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            tail.insert(0, clean);
            tail.truncate(limit);
        }
        Ok(())
    })
}

/// Reads `input` until EOF, forwarding each redacted line to `log_port` and
/// `on_progress`, and returns the oldest-first bounded tail.
pub fn collect_lines<R, F>(
    mut input: R,
    log_port: Option<LogPort>,
    limit: usize,
    mut on_progress: Option<F>,
) -> io::Result<Vec<String>>
where
    R: BufRead,
    F: FnMut(&str),
{
    let mut grown = Vec::new();

    while let Some(line) = read_line_any(&mut input)? {
        let clean = redact_credentials(&line);

        if let Some(port) = log_port.as_ref() {
            let mut writer = port
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            writeln!(writer, "{}", clean)?;
        }
        if let Some(callback) = on_progress.as_mut() {
            callback(&clean);
        }

        grown.insert(0, clean);
        grown.truncate(limit);
    }

    grown.reverse();
    Ok(grown)
}

/// Reads one line in Racket's `'any` mode: LF, CR, or CRLF ends it.
fn read_line_any<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let mut line = Vec::new();

    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return if line.is_empty() {
                Ok(None)
            } else {
                Ok(Some(String::from_utf8_lossy(&line).into_owned()))
            };
        }

        if let Some(pos) = available
            .iter()
            .position(|&byte| byte == b'\n' || byte == b'\r')
        {
            line.extend_from_slice(&available[..pos]);
            let terminator = available[pos];
            reader.consume(pos + 1);

            if terminator == b'\r' {
                let next = reader.fill_buf()?;
                if next.first() == Some(&b'\n') {
                    reader.consume(1);
                }
            }

            return Ok(Some(String::from_utf8_lossy(&line).into_owned()));
        }

        let len = available.len();
        line.extend_from_slice(available);
        reader.consume(len);
    }
}
