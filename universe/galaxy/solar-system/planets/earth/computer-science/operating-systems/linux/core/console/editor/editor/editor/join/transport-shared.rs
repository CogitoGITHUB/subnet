//! Rust translation of transport-shared.rkt (std only).
//!
//! protocol-shared.rkt is not translated here, so the wire types and their JSONL
//! encoding/decoding are left as marked stubs.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// stays in Racket: `message` is a struct from protocol-shared.rkt, encoded by `write-message`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message(pub String);

// stays in Racket: `response` is a struct from protocol-shared.rkt, decoded by `read-response`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response(pub String);

pub fn call_over_wire(
    program: &OsStr,
    args: &[OsString],
    request: &Message,
    cwd: Option<&Path>,
) -> Response {
    // `current-directory` is a Racket parameter; here `None` leaves the child in the current directory.
    let work = make_temporary_directory("run-wire-");
    let answer = (|| -> Response {
        let request_path = work.join("request.jsonl");
        let answer_path = work.join("answer.jsonl");
        let voice_path = work.join("voice.log");

        let mut request_file = File::create(&request_path).expect("create request.jsonl");
        write_message(&mut request_file, request).expect("write the request");
        drop(request_file);

        // stays in Racket: `subprocess` runs the child with four ports (request in, answer out,
        // voice out) and `dynamic-wind` cleans up; std::process::Command with Stdio is the nearest Rust type.
        let mut command = Command::new(program);
        command
            .args(args)
            .arg(&request_path)
            .arg(&answer_path)
            .stdin(Stdio::from(File::open(&request_path).expect("open request.jsonl")))
            .stdout(Stdio::from(File::create(&answer_path).expect("create answer.jsonl")))
            .stderr(Stdio::from(File::create(&voice_path).expect("create voice.log")));
        if let Some(cwd) = cwd {
            command.current_dir(cwd);
        }
        let exit_code = command.status().expect("run the child").code();

        read_response_file(&answer_path).unwrap_or_else(|| {
            // stays in Racket: `response` is a struct constructor from protocol-shared.rkt, called as
            // (response #f (hasheq 'kind "err-no-response" 'what ... 'what_to_do ...)).
            let _ = (exit_code, voice_text(&voice_path));
            todo!("response: the response struct is defined in protocol-shared.rkt")
        })
    })();
    // the after thunk of `dynamic-wind`
    let _ = fs::remove_dir_all(&work);
    answer
}

pub fn read_response_file(path: &Path) -> Option<Response> {
    if path.is_file() {
        let mut file = BufReader::new(File::open(path).expect("open the answer"));
        Some(read_response(&mut file).expect("read the answer"))
    } else {
        None
    }
}

pub fn voice_text(path: &Path) -> String {
    if path.is_file() {
        fs::read_to_string(path).expect("read the voice log")
    } else {
        String::new()
    }
}

// stays in Racket: `write-message` is defined in protocol-shared.rkt and encodes onto a port.
fn write_message(port: &mut impl Write, message: &Message) -> io::Result<()> {
    let _ = (port, message);
    todo!("write_message: the wire format is defined in protocol-shared.rkt")
}

// stays in Racket: `read-response` is defined in protocol-shared.rkt and decodes from a port.
fn read_response(port: &mut impl BufRead) -> io::Result<Response> {
    let _ = port;
    todo!("read_response: the wire format is defined in protocol-shared.rkt")
}

/// A fresh temporary directory, like Racket's `make-temporary-directory`.
fn make_temporary_directory(prefix: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    let base = std::env::temp_dir();
    loop {
        let index = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = base.join(format!("{prefix}{}-{index}", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => return candidate,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create temporary directory: {error}"),
        }
    }
}
