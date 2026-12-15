// Rust translation of join/hot-path-shared.rkt.
//
// std only. The Racket file requires three sibling modules
// (transport-shared.rkt, live-wire-shared.rkt and ../machine/directories-shared.rkt);
// the items it uses from them are declared below so this file stands on its own.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Items from the sibling modules required by hot-path-shared.rkt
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
}

/// The live wire handle (a Racket struct in live-wire-shared.rkt).
#[derive(Clone)]
pub struct Wire; // stays in Racket: a Racket struct wrapping the live connection

/// current-wire
static CURRENT_WIRE: RwLock<Option<Wire>> = RwLock::new(None); // stays in Racket: a parameter is dynamically scoped state; the nearest std type is a lock-guarded global

fn current_wire() -> Option<Wire> {
    CURRENT_WIRE.read().unwrap().clone()
}

/// wire-ask from transport-shared.rkt.
fn wire_ask(_live: &Wire, _request: &Request) -> String {
    unimplemented!("wire-ask lives in transport-shared.rkt")
}

/// call-over-wire from transport-shared.rkt.
fn call_over_wire(_program: &str, _args: &[String], _request: &Request) -> String {
    unimplemented!("call-over-wire lives in transport-shared.rkt")
}

/// hot-path-bin from ../machine/directories-shared.rkt.
fn hot_path_bin() -> String {
    unimplemented!("hot-path-bin lives in ../machine/directories-shared.rkt")
}

// ---------------------------------------------------------------------------
// hot-path-shared.rkt
// ---------------------------------------------------------------------------

/// first-call-ms
static FIRST_CALL_MS: Mutex<Option<u64>> = Mutex::new(None); // stays in Racket: a box is shared mutable state; Mutex<Option<u64>> is the nearest std type

/// ask-hot-raw
pub fn ask_hot_raw(op: &str, args: &[String]) -> String {
    let started = Instant::now(); // current-inexact-milliseconds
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
pub static DIRTY_HOOK: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None); // stays in Racket: a box holding a mutable procedure other modules set and call

/// edit-hook
pub static EDIT_HOOK: Mutex<Option<Arc<dyn Fn() + Send + Sync>>> = Mutex::new(None); // stays in Racket: a box holding a mutable procedure other modules set and call

/// read-ops
pub const READ_OPS: &[&str] = &["runfile", "show", "runfile-render", "runfile-view"];

/// kept-answers
static KEPT_ANSWERS: LazyLock<Mutex<HashMap<Request, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// ask-hot
pub fn ask_hot(op: &str, args: &[String]) -> String {
    if READ_OPS.contains(&op) {
        let key = Request::new(op, args);
        let hit = KEPT_ANSWERS.lock().unwrap().get(&key).cloned();
        if let Some(hit) = hit {
            return hit;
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
