//! Rust translation of `join/load.rkt`.
//!
//! `join` runs `racket-entry.rkt` from this directory and exchanges one
//! request/reply with it over the child's standard input and output, using the
//! wire protocol that `protocol-shared.rkt` and `transport-shared.rkt` define.

use std::env;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// `entry-name`: the entry point started from `join-dir`.
pub const ENTRY_NAME: &str = "racket-entry.rkt";

/// `join-dir`: the directory holding `racket-entry.rkt`.
///
/// `(define-runtime-path join-dir ".")` is the directory of the source file.
/// `load.rs` lives in that directory, so the relative path is kept: the process
/// is started with it as its working directory.
pub fn join_dir() -> &'static Path {
    Path::new(".")
}

/// The request sent over the wire: `(hasheq 'op op 'args args)`.
///
/// `A` is the argument value; the wire protocol defines what may travel.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Request<A> {
    op: String,
    args: A,
}

impl<A> Request<A> {
    fn new(op: &str, args: A) -> Self {
        Self {
            op: op.to_string(),
            args,
        }
    }
}

impl<A: Wire> Request<A> {
    /// Writes the request as the two-element frame `op`, `args`.
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        write_tag(out, TAG_SEQ)?;
        write_len(out, 2)?;
        self.op.write_to(out)?;
        self.args.write_to(out)
    }
}

/// `ask`: sends one `op`/`args` request to the entry point.
///
/// `R` is the reply decoded from the wire protocol.
pub fn ask<A: Wire, R: Wire>(op: &str, args: A) -> R {
    call_over_wire(&racket_bin(), &[ENTRY_NAME], &Request::new(op, args), join_dir())
}

/// `racket-bin` from `../machine/directories-shared.rkt`: the Racket
/// executable's path.
///
/// The Racket version asks the installed Racket for its own executable path.
/// The Rust version does the same once through `std::process` and caches the
/// answer. `RACKET` overrides it, and a plain `racket` from `PATH` is the
/// fallback.
fn racket_bin() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(resolve_racket_bin).clone()
}

fn resolve_racket_bin() -> PathBuf {
    if let Some(path) = env::var_os("RACKET") {
        if !path.is_empty() {
            return PathBuf::from(path);
        }
    }

    if let Ok(output) = Command::new("racket")
        .args(["-e", "(display (find-system-path 'exec-file))"])
        .output()
    {
        if output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout);
            let path = path.trim();
            if !path.is_empty() {
                return PathBuf::from(path);
            }
        }
    }

    PathBuf::from("racket")
}

/// `call-over-wire` from `transport-shared.rkt`.
///
/// Starts `bin` with `entry` as its arguments in `dir`, writes one request to
/// its stdin port, and decodes the reply from its stdout port.
fn call_over_wire<A: Wire, R: Wire>(
    bin: &Path,
    entry: &[&str],
    request: &Request<A>,
    dir: &Path,
) -> R {
    let mut child = Command::new(bin)
        .args(entry)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap_or_else(|error| panic!("could not start {}: {error}", bin.display()));

    {
        let stdin = child.stdin.take().expect("stdin is piped");
        let mut port = BufWriter::new(stdin);
        request.write_to(&mut port).unwrap_or_else(|error| {
            panic!("could not write request to {}: {error}", bin.display())
        });
        port.flush().unwrap_or_else(|error| {
            panic!("could not flush request to {}: {error}", bin.display())
        });
    } // dropping the port gives the child its end-of-file

    let mut port = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let reply = R::read_from(&mut port);

    let status = child
        .wait()
        .unwrap_or_else(|error| panic!("could not wait for {}: {error}", bin.display()));

    let reply = reply
        .unwrap_or_else(|error| panic!("could not read reply from {}: {error}", bin.display()));

    if !status.success() {
        panic!("{} exited with {status}", bin.display());
    }

    reply
}

/// A value that can travel over the wire.
///
/// Racket values are dynamically typed; the Rust side names the shapes the
/// protocol carries, and each one writes itself as a tag followed by its
/// payload.
pub trait Wire: Sized {
    /// Writes this value to the outgoing port.
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()>;

    /// Reads one value from the incoming port.
    fn read_from(input: &mut dyn Read) -> io::Result<Self>;
}

const TAG_UNIT: u8 = 0;
const TAG_FALSE: u8 = 1;
const TAG_TRUE: u8 = 2;
const TAG_I64: u8 = 3;
const TAG_U64: u8 = 4;
const TAG_STRING: u8 = 5;
const TAG_SEQ: u8 = 6;
const TAG_NONE: u8 = 7;
const TAG_SOME: u8 = 8;

fn write_tag(out: &mut dyn Write, tag: u8) -> io::Result<()> {
    out.write_all(&[tag])
}

fn read_tag(input: &mut dyn Read) -> io::Result<u8> {
    let mut tag = [0u8; 1];
    input.read_exact(&mut tag)?;
    Ok(tag[0])
}

fn expect_tag(input: &mut dyn Read, expected: u8) -> io::Result<()> {
    match read_tag(input)? {
        tag if tag == expected => Ok(()),
        tag => Err(unexpected_tag(tag)),
    }
}

fn write_len(out: &mut dyn Write, len: usize) -> io::Result<()> {
    out.write_all(&(len as u64).to_be_bytes())
}

fn read_len(input: &mut dyn Read) -> io::Result<usize> {
    let mut bytes = [0u8; 8];
    input.read_exact(&mut bytes)?;
    let len = u64::from_be_bytes(bytes);
    if len > usize::MAX as u64 {
        return Err(invalid_data("wire length does not fit in usize"));
    }
    Ok(len as usize)
}

fn invalid_data(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn unexpected_tag(tag: u8) -> io::Error {
    invalid_data(&format!("unexpected wire tag {tag}"))
}

impl Wire for () {
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        write_tag(out, TAG_UNIT)
    }

    fn read_from(input: &mut dyn Read) -> io::Result<Self> {
        expect_tag(input, TAG_UNIT)
    }
}

impl Wire for bool {
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        write_tag(out, if *self { TAG_TRUE } else { TAG_FALSE })
    }

    fn read_from(input: &mut dyn Read) -> io::Result<Self> {
        match read_tag(input)? {
            TAG_FALSE => Ok(false),
            TAG_TRUE => Ok(true),
            tag => Err(unexpected_tag(tag)),
        }
    }
}

impl Wire for i64 {
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        write_tag(out, TAG_I64)?;
        out.write_all(&self.to_be_bytes())
    }

    fn read_from(input: &mut dyn Read) -> io::Result<Self> {
        expect_tag(input, TAG_I64)?;
        let mut bytes = [0u8; 8];
        input.read_exact(&mut bytes)?;
        Ok(i64::from_be_bytes(bytes))
    }
}

impl Wire for u64 {
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        write_tag(out, TAG_U64)?;
        out.write_all(&self.to_be_bytes())
    }

    fn read_from(input: &mut dyn Read) -> io::Result<Self> {
        expect_tag(input, TAG_U64)?;
        let mut bytes = [0u8; 8];
        input.read_exact(&mut bytes)?;
        Ok(u64::from_be_bytes(bytes))
    }
}

impl Wire for String {
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        write_tag(out, TAG_STRING)?;
        write_len(out, self.len())?;
        out.write_all(self.as_bytes())
    }

    fn read_from(input: &mut dyn Read) -> io::Result<Self> {
        expect_tag(input, TAG_STRING)?;
        let len = read_len(input)?;
        let mut bytes = vec![0u8; len];
        input.read_exact(&mut bytes)?;
        String::from_utf8(bytes)
            .map_err(|error| invalid_data(&format!("invalid UTF-8 on the wire: {error}")))
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        write_tag(out, TAG_SEQ)?;
        write_len(out, self.len())?;
        for item in self {
            item.write_to(out)?;
        }
        Ok(())
    }

    fn read_from(input: &mut dyn Read) -> io::Result<Self> {
        expect_tag(input, TAG_SEQ)?;
        let len = read_len(input)?;
        let mut items = Vec::new();
        for _ in 0..len {
            items.push(T::read_from(input)?);
        }
        Ok(items)
    }
}

impl<T: Wire> Wire for Option<T> {
    fn write_to(&self, out: &mut dyn Write) -> io::Result<()> {
        match self {
            None => write_tag(out, TAG_NONE),
            Some(value) => {
                write_tag(out, TAG_SOME)?;
                value.write_to(out)
            }
        }
    }

    fn read_from(input: &mut dyn Read) -> io::Result<Self> {
        match read_tag(input)? {
            TAG_NONE => Ok(None),
            TAG_SOME => Ok(Some(T::read_from(input)?)),
            tag => Err(unexpected_tag(tag)),
        }
    }
}
