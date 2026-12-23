//! One job: how an error prints -- one shape, never a dump.
//!
//! This module is the only way an error becomes text: the two functions are
//! public so `diagnostics/report.rs` renders a finding through them instead of
//! printing a second shape of its own.

use std::fmt::Write;

/// Anything an error can be rendered from: its origin, its location and what
/// went wrong. This is the nearest Rust equivalent of the `err-who`,
/// `err-where` and `err-what` accessors of the error structure.
pub trait ErrLike {
    fn err_who(&self) -> &str;
    fn err_where(&self) -> &str;
    fn err_what(&self) -> &str;
}

/// `render_err` returns the one line an error is allowed to become:
///
/// ```text
/// ERR <who> at <where>: <what>
/// ```
pub fn render_err<E: ErrLike + ?Sized>(e: &E) -> String {
    format!(
        "ERR {} at {}: {}",
        e.err_who(),
        e.err_where(),
        e.err_what()
    )
}

/// `render_err_list` renders many errors, one per line, in the order given, so
/// a stage that collects problems prints them the same way every time.
pub fn render_err_list<E: ErrLike>(es: &[E]) -> String {
    let mut out = String::new();
    for (i, e) in es.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let _ = write!(out, "{}", render_err(e));
    }
    out
}
