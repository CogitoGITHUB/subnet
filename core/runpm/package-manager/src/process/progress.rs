//! progress.rs -- how much of a child's output a run KEEPS: the
//! captured-line bound and the tail it leaves. It must not read a pipe,
//! spawn anything, or decide an outcome.

use std::sync::atomic::{AtomicUsize, Ordering};

/// Lines of tail output kept per stream; default 20.
static CURRENT_CAPTURED_LINES: AtomicUsize = AtomicUsize::new(20);

/// Lines of tail output kept per stream; default 20.
pub fn current_captured_lines() -> usize {
    CURRENT_CAPTURED_LINES.load(Ordering::Relaxed)
}

/// Set the number of tail lines kept per stream.
pub fn set_current_captured_lines(lines: usize) {
    CURRENT_CAPTURED_LINES.store(lines, Ordering::Relaxed);
}

/// NEWEST-FIRST list -> the newest LIMIT lines, still newest-first.
///
/// Both collectors grow the same way (push onto the front) and trim with
/// this one rule, so a long run keeps its END and drops its BEGIN. The
/// order is unchanged when the bound is not exceeded: the caller's own
/// reversal is the only place order is decided.
pub fn bounded_tail(newest_first: &[String], limit: usize) -> Vec<String> {
    if newest_first.len() > limit {
        newest_first[..limit].to_vec()
    } else {
        newest_first.to_vec()
    }
}
