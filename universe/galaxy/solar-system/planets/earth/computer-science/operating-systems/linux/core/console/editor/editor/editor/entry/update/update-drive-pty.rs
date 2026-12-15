// Translation of entry/update/update-drive-pty.rkt (std only).

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

const FRAME_MARKER: &[u8] = b"\x1b[?2026l";
const ALT_SCREEN_ENTER: &[u8] = b"\x1b[?1049h";
const ALT_SCREEN_LEAVE: &[u8] = b"\x1b[?1049l";
const TRACE_FILE_ENV: &str = "CONSOLE_TRACE_FILE";
const TRACE_FILE_NAME: &str = "console-trace.log";

// trace-file is a parameter in the original: an environment override with a
// fixed default under the temporary directory is the nearest std equivalent.
fn trace_file() -> PathBuf {
    match std::env::var_os(TRACE_FILE_ENV) {
        Some(path) if !path.is_empty() => PathBuf::from(path),
        _ => std::env::temp_dir().join(TRACE_FILE_NAME),
    }
}

// Reduces terminal output to its visible text: escape sequences and other
// control characters are dropped, printable text and line breaks are kept.
fn plain_screen(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: parameters and intermediates, then a final byte.
                Some('[') => {
                    for n in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&n) {
                            break;
                        }
                    }
                }
                // OSC: terminated by BEL or ST.
                Some(']') => {
                    while let Some(n) = chars.next() {
                        if n == '\u{7}' {
                            break;
                        }
                        if n == '\u{1b}' {
                            if chars.peek() == Some(&'\\') {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                // DCS, SOS, PM and APC: terminated by ST.
                Some('P' | 'X' | '^' | '_') => {
                    while let Some(n) = chars.next() {
                        if n == '\u{1b}' {
                            if chars.peek() == Some(&'\\') {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
                // Character-set designations carry one more byte.
                Some('(' | ')' | '*' | '+' | '-' | '.' | '/') => {
                    chars.next();
                }
                _ => {}
            },
            '\n' | '\r' | '\t' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

// Progress messages go to stderr, keeping stdout for the editor's own stream.
fn live(message: &str) {
    let mut err = io::stderr().lock();
    let _ = writeln!(err, "{message}");
    let _ = err.flush();
}

fn match_positions(haystack: &[u8], needle: &[u8]) -> Vec<(usize, usize)> {
    let mut positions = Vec::new();
    if needle.is_empty() {
        return positions;
    }
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            positions.push((i, i + needle.len()));
            i += needle.len();
        } else {
            i += 1;
        }
    }
    positions
}

fn count_needle(haystack: &[u8], needle: &[u8]) -> usize {
    match_positions(haystack, needle).len()
}

fn matches_go_on_false(line: &str) -> bool {
    const NEEDLE: &str = "go-on #f";
    line.match_indices(NEEDLE).any(|(i, _)| {
        let rest = &line[i + NEEDLE.len()..];
        rest.is_empty() || rest.starts_with(' ')
    })
}

// sync/timeout over a pipe: std cannot poll a pipe, so a reader thread forwards
// chunks to a channel and recv_timeout provides the timeout.
struct Port {
    rx: Receiver<Vec<u8>>,
    pending: Vec<u8>,
}

impl Port {
    fn new(mut so: ChildStdout) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match so.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if tx.send(buf[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        Self {
            rx,
            pending: Vec::new(),
        }
    }

    // Waits until the port has data or is closed, at most `timeout`.
    fn sync_timeout(&mut self, timeout: Duration) -> bool {
        if !self.pending.is_empty() {
            return true;
        }
        match self.rx.recv_timeout(timeout) {
            Ok(chunk) => {
                self.pending = chunk;
                true
            }
            Err(RecvTimeoutError::Timeout) => false,
            // A closed port is ready: the following read reports eof.
            Err(RecvTimeoutError::Disconnected) => true,
        }
    }

    // read-bytes-avail!: None is the eof object.
    fn read_bytes_avail(&mut self, buf: &mut [u8]) -> Option<usize> {
        if self.pending.is_empty() {
            self.pending = self.rx.recv().ok()?;
        }
        let n = self.pending.len().min(buf.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Some(n)
    }
}

struct DrivePty {
    dir: PathBuf,
    // Accumulated editor output; a byte buffer stands in for an output port.
    acc: Vec<u8>,
    buf: [u8; 4096],
    si: ChildStdin,
    port: Port,
    child: Child,
}

impl DrivePty {
    fn spawn(dir: &Path, copy: &str) -> io::Result<Self> {
        let script = format!(
            "CONSOLE_TRACE_FILE=\"{}\" CONSOLE_TRACE=1 exec script -qec \"runtd {}\" /dev/null 2>&1",
            trace_file().display(),
            copy
        );
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // The shell's 2>&1 merges stderr into stdout, so one pipe carries both.
            .stderr(Stdio::null())
            .spawn()?;
        let si = child.stdin.take().expect("stdin pipe");
        let so = child.stdout.take().expect("stdout pipe");
        Ok(Self {
            dir: dir.to_path_buf(),
            acc: Vec::new(),
            buf: [0u8; 4096],
            si,
            port: Port::new(so),
            child,
        })
    }

    fn trace_lines(&self) -> usize {
        // An unreadable trace file counts as zero lines.
        fs::read(trace_file())
            .map(|bytes| bytes.iter().filter(|&&b| b == b'\n').count())
            .unwrap_or(0)
    }

    fn frames(&self) -> usize {
        count_needle(&self.acc, FRAME_MARKER)
    }

    fn popup_last(&self) -> bool {
        let positions = match_positions(&self.acc, FRAME_MARKER);
        let Some(&(last_start, _)) = positions.last() else {
            return false;
        };
        let start = if positions.len() < 2 {
            0
        } else {
            positions[positions.len() - 2].1
        };
        let text = String::from_utf8_lossy(&self.acc[start..last_start]);
        plain_screen(&text).contains("waiting after")
    }

    fn wait_frame(&mut self, n: usize, tl: Option<usize>, settle: bool) -> bool {
        let mut base: Option<usize> = None;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(tl) = tl {
                if base.is_none() && self.trace_lines() > tl {
                    base = Some(self.frames());
                    continue;
                }
            }
            let after_base = match (tl, base) {
                (None, _) => true,
                (Some(_), Some(base)) => self.frames() > base,
                (Some(_), None) => false,
            };
            if self.frames() > n && after_base && (!settle || !self.popup_last()) {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            if !self.port.sync_timeout(left) {
                return false;
            }
            match self.port.read_bytes_avail(&mut self.buf) {
                None => return false,
                Some(k) => {
                    if let Some(tl) = tl {
                        if base.is_none() && self.trace_lines() > tl {
                            base = Some(self.frames());
                        }
                    }
                    self.acc.extend_from_slice(&self.buf[..k]);
                }
            }
        }
    }

    fn starts_now(&self) -> usize {
        count_needle(&self.acc, ALT_SCREEN_ENTER)
    }

    fn ends_now(&self) -> usize {
        count_needle(&self.acc, ALT_SCREEN_LEAVE)
    }

    fn key_line(&self, tl: usize) -> Option<String> {
        // An unreadable trace file is simply no line.
        let text = fs::read_to_string(trace_file()).ok()?;
        text.split('\n').nth(tl).map(str::to_owned)
    }

    fn frames_after_start(&self) -> usize {
        match match_positions(&self.acc, ALT_SCREEN_ENTER).last() {
            None => 0,
            Some(&(_, end)) => count_needle(&self.acc[end..], FRAME_MARKER),
        }
    }

    fn wait_session(&mut self, s0: usize, e0: usize, tl: usize) -> bool {
        let line = self.key_line(tl);
        let go_on = line.as_deref().map(matches_go_on_false).unwrap_or(false);
        if !go_on {
            return true;
        }

        let t_key = Instant::now();
        let deadline = t_key + Duration::from_secs(20);
        let mut left_at: Option<Instant> = None;
        let mut last_data = t_key;
        loop {
            let now = Instant::now();
            if left_at.is_none() && self.ends_now() > e0 {
                left_at = Some(now);
            }
            if self.starts_now() > s0 && self.frames_after_start() > 0 {
                return true;
            }
            if let Some(left_at) = left_at {
                if self.starts_now() == s0
                    && now.duration_since(left_at) > Duration::from_millis(2000)
                {
                    return true;
                }
            }
            if left_at.is_none()
                && self.starts_now() == s0
                && now.duration_since(t_key) > Duration::from_millis(1200)
                && now.duration_since(last_data) > Duration::from_millis(400)
            {
                return true;
            }
            if now > deadline {
                return false;
            }
            if self.port.sync_timeout(Duration::from_millis(200)) {
                match self.port.read_bytes_avail(&mut self.buf) {
                    None => return true,
                    Some(k) => {
                        self.acc.extend_from_slice(&self.buf[..k]);
                        last_data = now;
                    }
                }
            }
        }
    }

    fn save_to(&self, path: &Path) {
        fs::write(path, &self.acc).expect("write output file");
    }

    fn run(&mut self, chunks: &[String], out: &Path, out1: &Path, code_file: &Path) {
        let note = if !self.wait_frame(0, None, false) {
            Some("none: no first frame in 20 s".to_string())
        } else {
            let mut note = None;
            for (i, chunk) in chunks.iter().enumerate() {
                let n = self.frames();
                let tl = self.trace_lines();
                let s0 = self.starts_now();
                let e0 = self.ends_now();

                live(&format!("send key {i}"));
                self.si.write_all(chunk.as_bytes()).expect("write key");
                self.si.flush().expect("flush key");

                if self.wait_frame(n, Some(tl), false) && self.wait_session(s0, e0, tl) {
                    live(&format!("frame after key {i}"));
                    self.save_to(&self.dir.join(format!("s{i}.bin")));
                } else {
                    live(&format!("NO FRAME after key {i} in 20 s"));
                    note = Some(format!("none: no frame after key {i}"));
                    break;
                }
            }
            note
        };

        self.save_to(out1);
        live("send q");
        self.si.write_all(b"q").expect("write q");
        self.si.flush().expect("flush q");

        live("wait for exit, 15 s at most");
        let status =
            wait_child_timeout(&mut self.child, Duration::from_secs(15)).unwrap_or(None);
        let done = status.is_some();
        live(if done {
            "editor exited, draining output"
        } else {
            "editor did not exit, killing it, draining output"
        });
        if !done {
            let _ = self.child.kill();
        }

        loop {
            if !self.port.sync_timeout(Duration::from_secs(1)) {
                break;
            }
            match self.port.read_bytes_avail(&mut self.buf) {
                None => break,
                Some(k) => self.acc.extend_from_slice(&self.buf[..k]),
            }
        }
        if !done {
            let _ = self.child.wait();
        }

        live("output drained, saving");
        self.save_to(out);

        let code = note.unwrap_or_else(|| {
            if done {
                // ExitStatus reports a code; a signal-terminated process has
                // none, so fall back to 124.
                status
                    .and_then(|s| s.code())
                    .map_or_else(|| "124".to_string(), |c| c.to_string())
            } else {
                "124".to_string()
            }
        });
        fs::write(code_file, code).expect("write code file");

        // The stdin and stdout handles close when this value is dropped.
    }
}

// std has no timeout on process handles, so poll try_wait with a short sleep.
fn wait_child_timeout(child: &mut Child, timeout: Duration) -> io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

pub fn drive_editor(
    dir: &Path,
    copy: &str,
    chunks: &[String],
    out: &Path,
    out1: &Path,
    code_file: &Path,
) {
    let mut drive = DrivePty::spawn(dir, copy).expect("spawn editor");
    drive.run(chunks, out, out1, code_file);
}
