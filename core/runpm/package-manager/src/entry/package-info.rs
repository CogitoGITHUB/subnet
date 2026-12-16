//! Package metadata for the CyberDeck package manager.
//!
//! Rust counterpart of the Racket `info.rkt` metadata module: the same
//! constants, expressed as plain Rust items.

#![allow(non_upper_case_globals)]

/// Collection this package belongs to.
pub const collection: &str = "state";

/// Package version.
pub const version: &str = "0.1";

/// Runtime dependencies.
pub const deps: &[&str] = &["base"];

/// Build-time dependencies.
pub const build_deps: &[&str] = &["rackunit-lib"];
