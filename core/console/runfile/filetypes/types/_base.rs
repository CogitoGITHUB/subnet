//! _base.rs -- the one door every file type uses to reach the file-type record.
//! The engine's file type lives one folder up, so the path is written once, here.
//! Used by: every module in filetypes/types/ (the underscore keeps the loader from
//! reading it as a type).

// Re-export everything the engine's file-type module makes public, exactly like
// Racket's `(provide (all-from-out "../type.rkt"))`.
pub use super::super::r#type::*;
