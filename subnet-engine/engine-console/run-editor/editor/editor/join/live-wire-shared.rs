//! The live wire between the editor and the hot-path child process.
//!
//! A wire is a pair of FIFOs in a temporary directory. The child is started
//! once with `serve <in> <out>`; requests are written to the `in` FIFO and the
//! answers are read back from the `out` FIFO.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, MutexGuard};

/// A message is a map from field names to values.
pub type Message = HashMap<String, String>;

/// The answer the hot path sends back over the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub ok: bool,
    pub content: Message,
}

/// Build a response from a success flag and its fields.
pub fn response(ok: bool, content: Message) -> Response {
    Response { ok, content }
}

/// A running wire: the two FIFO ends, the working directory holding them and
/// the child process on the other side.
///
/// The handles are shared so the wire can be kept in the global slot and used
/// from the function that holds it at the same time.
#[derive(Debug, Clone)]
pub struct Wire {
    pub to_child: Arc<Mutex<Option<File>>>,
    pub from_child: Arc<Mutex<Option<BufReader<File>>>>,
    pub dir: PathBuf,
    pub child: Arc<Mutex<Child>>,
}

/// The wire currently in use, the equivalent of Racket's `current-wire`
/// parameter.
static CURRENT_WIRE: Mutex<Option<Wire>> = Mutex::new(None);

/// The wire currently in use, if any.
pub fn current_wire() -> Option<Wire> {
    CURRENT_WIRE.lock().ok().and_then(|slot| slot.clone())
}

/// Replace the wire currently in use.
pub fn set_current_wire(wire: Option<Wire>) {
    if let Ok(mut slot) = CURRENT_WIRE.lock() {
        *slot = wire;
    }
}

/// Create a fresh temporary directory whose name starts with `prefix`.
fn make_temporary_directory(prefix: &str) -> io::Result<PathBuf> {
    let base = std::env::temp_dir();
    let mut attempt: u32 = 0;
    loop {
        let candidate = base.join(format!("{}{}-{}", prefix, std::process::id(), attempt));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                attempt = match attempt.checked_add(1) {
                    Some(next) => next,
                    None => return Err(error),
                };
            }
            Err(error) => return Err(error),
        }
    }
}

/// Remove a directory together with everything inside it.
fn delete_directory_files(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
}

/// Create the two FIFOs, when `mkfifo` is available.
pub fn make_fifos(in_path: &Path, out_path: &Path) -> bool {
    let mkfifo = Path::new("/usr/bin/mkfifo");
    if !mkfifo.exists() {
        return false;
    }
    match Command::new(mkfifo).arg(in_path).arg(out_path).status() {
        Ok(status) => status.success(),
        Err(_) => false,
    }
}

/// The `hot-path` executable that serves the wire.
pub fn hot_path_bin() -> PathBuf {
    if let Some(path) = std::env::var_os("HOT_PATH_BIN") {
        return PathBuf::from(path);
    }
    if let Ok(executable) = std::env::current_exe() {
        if let Some(dir) = executable.parent() {
            let candidate = dir.join("hot-path");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from("hot-path")
}

/// Start the child and the wire, and make it the current one.
///
/// Returns `None` when the FIFOs or the child could not be created.
pub fn wire_start() -> Option<Wire> {
    let dir = match make_temporary_directory("run-wire-live-") {
        Ok(dir) => dir,
        Err(_) => return None,
    };
    let in_path = dir.join("in.fifo");
    let out_path = dir.join("out.fifo");
    if !make_fifos(&in_path, &out_path) {
        delete_directory_files(&dir);
        return None;
    }

    let child = match Command::new(hot_path_bin())
        .arg("serve")
        .arg(&in_path)
        .arg(&out_path)
        .spawn()
    {
        Ok(child) => child,
        Err(_) => {
            delete_directory_files(&dir);
            return None;
        }
    };

    let to_child = OpenOptions::new().read(true).write(true).open(&in_path);
    let from_child = OpenOptions::new().read(true).write(true).open(&out_path);
    let (to_child, from_child) = match (to_child, from_child) {
        (Ok(to_child), Ok(from_child)) => (to_child, from_child),
        _ => {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            delete_directory_files(&dir);
            return None;
        }
    };

    let live = Wire {
        to_child: Arc::new(Mutex::new(Some(to_child))),
        from_child: Arc::new(Mutex::new(Some(BufReader::new(from_child)))),
        dir,
        child: Arc::new(Mutex::new(child)),
    };
    set_current_wire(Some(live.clone()));
    Some(live)
}

/// Send one request and read its answer.
///
/// When the child stops answering the wire is torn down and an error response
/// describing the loss is returned instead.
pub fn wire_ask(live: &Wire, request: &Message) -> Response {
    let answer = (|| -> io::Result<Option<Response>> {
        write_message(live, request)?;
        read_response(live)
    })();

    match answer {
        Ok(Some(answer)) => answer,
        _ => {
            wire_stop();
            response(
                false,
                message(&[
                    ("kind", "err-wire-lost"),
                    (
                        "what",
                        "the hot path stopped answering on the live wire",
                    ),
                    (
                        "what_to_do",
                        "start the editor again; the file and the journal are untouched",
                    ),
                ]),
            )
        }
    }
}

/// Close the wire, kill the child and remove the FIFO directory.
pub fn wire_stop() {
    let live = CURRENT_WIRE.lock().ok().and_then(|mut slot| slot.take());
    if let Some(live) = live {
        if let Ok(mut slot) = live.to_child.lock() {
            if let Some(mut port) = slot.take() {
                let _ = port.flush();
            }
        }
        if let Ok(mut slot) = live.from_child.lock() {
            let _ = slot.take();
        }
        if let Ok(mut child) = live.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
        delete_directory_files(&live.dir);
    }
}

/// A field map built from string pairs.
fn message(fields: &[(&str, &str)]) -> Message {
    fields
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

fn lock_option<T>(mutex: &Mutex<T>) -> io::Result<MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|_| io::Error::new(io::ErrorKind::Other, "a wire lock was poisoned"))
}

/// The line that ends a message.
const END_OF_MESSAGE: &str = ".";

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '=' => escaped.push_str("\\="),
            other => escaped.push(other),
        }
    }
    escaped
}

fn unescape(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            result.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => result.push('\n'),
            Some('r') => result.push('\r'),
            Some('=') => result.push('='),
            Some('\\') => result.push('\\'),
            Some(other) => result.push(other),
            None => result.push('\\'),
        }
    }
    result
}

fn write_fields<W: Write>(writer: &mut W, fields: &Message) -> io::Result<()> {
    for (key, value) in fields {
        writeln!(writer, "{}={}", escape(key), escape(value))?;
    }
    writeln!(writer, "{}", END_OF_MESSAGE)
}

/// Write one request to the child side of the wire.
pub fn write_message(live: &Wire, request: &Message) -> io::Result<()> {
    let mut guard = lock_option(&live.to_child)?;
    let port = guard.as_mut().ok_or_else(|| {
        io::Error::new(io::ErrorKind::BrokenPipe, "the wire to the hot path is closed")
    })?;
    write_fields(port, request)?;
    port.flush()
}

/// Read one answer from the child side of the wire.
///
/// Returns `None` when the child has closed the wire.
pub fn read_response(live: &Wire) -> io::Result<Option<Response>> {
    let mut guard = lock_option(&live.from_child)?;
    let reader = match guard.as_mut() {
        Some(reader) => reader,
        None => return Ok(None),
    };

    let mut first = String::new();
    if reader.read_line(&mut first)? == 0 {
        return Ok(None);
    }
    let ok = match first.trim_end_matches(|ch: char| ch == '\r' || ch == '\n') {
        "OK" => true,
        "ERR" => false,
        other => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unexpected answer from the hot path: {}", other),
            ))
        }
    };

    let mut content = Message::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end_matches(|ch: char| ch == '\r' || ch == '\n');
        if line == END_OF_MESSAGE {
            break;
        }
        if let Some((key, value)) = line.split_once('=') {
            content.insert(unescape(key), unescape(value));
        }
    }

    Ok(Some(Response { ok, content }))
}
