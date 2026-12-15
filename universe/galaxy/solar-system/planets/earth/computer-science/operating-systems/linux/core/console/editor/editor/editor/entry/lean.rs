//! Rust translation of `entry/lean.rkt`.
//!
//! The Racket module is an entry point: it installs a fallback `send`
//! command and turns the first CLI argument into a live editor session.

use std::any::Any;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Opaque editor session handed to commands.
// stays in Racket: the session is a Racket struct passed dynamically to commands.
pub type Session = dyn Any;

/// Result of a send command: Racket's `(cons ok message)`.
pub type SendResult = (bool, String);

/// A command callable as `(session words)`.
pub type SendCommand = fn(&mut Session, &[String]) -> SendResult;

/// Nearest Rust stand-in for Racket's shared `commands` hash.
// stays in Racket: the real table is shared with dynamically loaded modules.
fn commands() -> &'static Mutex<HashMap<String, SendCommand>> {
    static COMMANDS: OnceLock<Mutex<HashMap<String, SendCommand>>> = OnceLock::new();
    COMMANDS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Nearest Rust shape of Racket's `here` module-directory value.
// stays in Racket: Rust has no `variable-reference->module-source`.
pub fn here() -> Option<PathBuf> {
    None
}

/// Racket's `stub-send`: dispatch through the command table, or report that
/// the real send could not be loaded.
// stays in Racket: `dynamic-require` loads ../send/send.rkt on demand.
pub fn stub_send(session: &mut Session, words: &[String]) -> SendResult {
    let real = {
        let table = commands().lock().expect("commands mutex poisoned");
        table.get("send").copied()
    };

    match real {
        Some(real) if !std::ptr::fn_addr_eq(real, stub_send as SendCommand) => {
            real(session, words)
        }
        _ => (true, "the send could not be loaded".to_string()),
    }
}

/// Installs the fallback send command, like Racket's module-level
/// `(hash-set! commands "send" stub-send)`.
// stays in Racket: this is a module-load side effect; Rust has no module initializer.
pub fn register_stub_send() {
    commands()
        .lock()
        .expect("commands mutex poisoned")
        .insert("send".to_string(), stub_send);
}

/// Opaque live editor session.
// stays in Racket: `live-session` is a Racket struct owning ports, threads and the event loop.
pub type LiveSession = Box<dyn Any>;

/// Host services that `file-session` obtains from other modules in Racket.
pub trait FileSessionServices {
    fn journal_path_for(&self, file: &Path) -> PathBuf;
    fn state_dir(&self) -> PathBuf;
    fn ensure_dir(&self, dir: &Path);
    fn live_session(&mut self, file: &Path, journal: &Path) -> LiveSession;
}

/// Racket's `file-session`.
pub fn file_session<H: FileSessionServices>(host: &mut H, path: &Path) -> LiveSession {
    let file = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let journal = host.journal_path_for(&file);
    let journal_dir = host.state_dir().join("journal");
    host.ensure_dir(&journal_dir);
    host.live_session(&file, &journal)
}

/// Racket's `lean-edit`.
pub fn lean_edit<H: FileSessionServices, W: Write>(
    host: &mut H,
    args: &[String],
    out: &mut W,
) -> std::io::Result<Option<LiveSession>> {
    match args.first() {
        None => {
            writeln!(out, "runtd needs a file: runtd FILE")?;
            Ok(None)
        }
        Some(path) => Ok(Some(file_session(host, Path::new(path)))),
    }
}
