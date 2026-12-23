// Rust port of join/hot-path-shared.rkt.
//
// std only, no crates. The hot-path process is a child process talked to over
// its stdin/stdout, so the whole wire is plain std::process and std::io.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Requests and the wire
// ---------------------------------------------------------------------------

/// A request, the Rust shape of `(hasheq 'op op 'args args)`.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Request {
    pub op: String,
    pub args: Vec<String>,
}

impl Request {
    pub fn new(op: &str, args: &[String]) -> Self {
        Self {
            op: op.to_string(),
            args: args.to_vec(),
        }
    }

    /// Write one length-prefixed request frame.
    fn write_to(&self, out: &mut impl Write) -> io::Result<()> {
        write_field(out, &self.op)?;
        writeln!(out, "{}", self.args.len())?;
        for arg in &self.args {
            write_field(out, arg)?;
        }
        Ok(())
    }
}

fn write_field(out: &mut impl Write, value: &str) -> io::Result<()> {
    writeln!(out, "{}", value.len())?;
    out.write_all(value.as_bytes())?;
    out.write_all(b"\n")
}

fn read_field(input: &mut impl BufRead) -> io::Result<String> {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "hot-path closed the wire",
        ));
    }
    let len: usize = line
        .trim()
        .parse()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad frame length"))?;
    let mut bytes = vec![0u8; len];
    input.read_exact(&mut bytes)?;
    let mut terminator = [0u8; 1];
    input.read_exact(&mut terminator)?;
    String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "frame is not utf-8"))
}

fn read_answer(input: &mut impl BufRead) -> io::Result<String> {
    read_field(input)
}

/// A live connection to the hot-path process.
#[derive(Clone)]
pub struct Wire {
    connection: Arc<Mutex<Connection>>,
}

struct Connection {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Wire {
    /// Start a hot-path process and wrap its stdin/stdout as a wire.
    pub fn spawn(program: &str, args: &[String]) -> io::Result<Self> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take().ok_or_else(|| {
            io::Error::new(io::ErrorKind::BrokenPipe, "hot-path stdin was not piped")
        })?;
        let output = child.stdout.take().ok_or_else(|| {
            io::Error::new(io::ErrorKind::BrokenPipe, "hot-path stdout was not piped")
        })?;
        Ok(Self {
            connection: Arc::new(Mutex::new(Connection {
                child,
                input,
                output: BufReader::new(output),
            })),
        })
    }

    /// Send a request and wait for its answer.
    pub fn ask(&self, request: &Request) -> String {
        let mut connection = self.connection.lock().unwrap();
        request
            .write_to(&mut connection.input)
            .unwrap_or_else(|err| panic!("hot-path write failed: {err}"));
        connection
            .input
            .flush()
            .unwrap_or_else(|err| panic!("hot-path flush failed: {err}"));
        read_answer(&mut connection.output)
            .unwrap_or_else(|err| panic!("hot-path read failed: {err}"))
    }
}

thread_local! {
    /// current-wire: a per-thread dynamic slot, the shape of a parameter.
    static CURRENT_WIRE: RefCell<Option<Wire>> = RefCell::new(None);
}

pub fn current_wire() -> Option<Wire> {
    CURRENT_WIRE.with(|wire| wire.borrow().clone())
}

pub fn set_current_wire(wire: Option<Wire>) {
    CURRENT_WIRE.with(|slot| *slot.borrow_mut() = wire);
}

/// wire-ask
fn wire_ask(live: &Wire, request: &Request) -> String {
    live.ask(request)
}

/// call-over-wire
fn call_over_wire(program: &str, args: &[String], request: &Request) -> String {
    let wire = Wire::spawn(program, args)
        .unwrap_or_else(|err| panic!("cannot start hot-path `{program}`: {err}"));
    wire.ask(request)
}

/// hot-path-bin
fn hot_path_bin() -> String {
    std::env::var("HOT_PATH_BIN").unwrap_or_else(|_| String::from("hot-path"))
}

// ---------------------------------------------------------------------------
// hot-path-shared
// ---------------------------------------------------------------------------

/// first-call-ms
static FIRST_CALL_MS: Mutex<Option<u64>> = Mutex::new(None);

/// ask-hot-raw
pub fn ask_hot_raw(op: &str, args: &[String]) -> String {
    let started = Instant::now();
    let request = Request::new(op, args);
    let live = current_wire();
    let answer = match live {
        Some(live) => wire_ask(&live, &request),
        None => call_over_wire(&hot_path_bin(), &[], &request),
    };
    {
        let mut first = FIRST_CALL_MS.lock().unwrap();
        if first.is_none() {
            *first = Some((started.elapsed().as_secs_f64() * 1000.0).round() as u64);
        }
    }
    answer
}

/// edit-ops
pub const EDIT_OPS: &[&str] = &["type", "delete", "delete-at", "insert-at"];

/// dirty-hook
pub static DIRTY_HOOK: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

/// edit-hook
pub static EDIT_HOOK: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None);

/// read-ops
pub const READ_OPS: &[&str] = &["runfile", "show", "runfile-render", "runfile-view"];

/// kept-answers
static KEPT_ANSWERS: LazyLock<Mutex<HashMap<Request, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// ask-hot
pub fn ask_hot(op: &str, args: &[String]) -> String {
    if READ_OPS.contains(&op) {
        let key = Request::new(op, args);
        {
            let kept = KEPT_ANSWERS.lock().unwrap();
            if let Some(hit) = kept.get(&key) {
                return hit.clone();
            }
        }
        let got = ask_hot_raw(op, args);
        KEPT_ANSWERS.lock().unwrap().insert(key, got.clone());
        got
    } else {
        KEPT_ANSWERS.lock().unwrap().clear();
        let got = ask_hot_raw(op, args);
        if EDIT_OPS.contains(&op) {
            let hook = DIRTY_HOOK.lock().unwrap().clone();
            if let Some(hook) = hook {
                hook();
            }
        }
        KEPT_ANSWERS.lock().unwrap().clear();
        got
    }
}

/// hot-path-start-ms
pub fn hot_path_start_ms() -> Option<u64> {
    *FIRST_CALL_MS.lock().unwrap()
}
