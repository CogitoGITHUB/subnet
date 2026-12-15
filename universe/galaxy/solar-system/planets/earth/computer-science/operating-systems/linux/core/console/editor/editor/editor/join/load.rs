//! Rust translation of `join/load.rkt`.
//!
//! The `join` helper runs `racket-entry.rkt` from this directory and talks to
//! it over the wire protocol defined in `protocol-shared.rkt` and
//! `transport-shared.rkt`.

use std::path::{Path, PathBuf};

/// `entry-name`: the Racket entry point started from `join-dir`.
pub const ENTRY_NAME: &str = "racket-entry.rkt";

/// `join-dir`: the directory holding `racket-entry.rkt`.
///
/// `(define-runtime-path join-dir ".")` resolves `"."` relative to the source
/// file; a Rust binary has no runtime-path equivalent, so the relative
/// directory is kept as-is.
pub fn join_dir() -> &'static Path {
    Path::new(".")
}

/// The request sent over the wire: `(hasheq 'op op 'args args)`.
///
/// `A` is the argument value; the wire protocol defines what may travel.
#[allow(dead_code)] // the fields are only read by the transport, which stays in Racket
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

/// `ask`: sends one `op`/`args` request to the Racket entry point.
///
/// `R` is the reply decoded from the wire protocol.
pub fn ask<A, R>(op: &str, args: A) -> R {
    call_over_wire(&racket_bin(), &[ENTRY_NAME], &Request::new(op, args), join_dir())
}

/// `racket-bin` from `../machine/directories-shared.rkt`.
///
/// Nearest Rust type: `PathBuf`.
fn racket_bin() -> PathBuf {
    // From directories-shared.rkt; it stays in Racket because it asks the
    // installed Racket for its executable path.
    unimplemented!()
}

/// `call-over-wire` from `transport-shared.rkt`.
///
/// Nearest Rust type: `std::process::Command` driving a child process's
/// piped stdin and stdout.
fn call_over_wire<A, R>(_bin: &Path, _entry: &[&str], _request: &Request<A>, _dir: &Path) -> R {
    // stays in Racket: it starts a Racket subprocess and exchanges values over its ports using the wire protocol.
    unimplemented!()
}
