//! profiles — one laptop, many profiles.
//!
//! A single binary for per-shell client profiles: identity, cloud, kube and tool
//! isolation, switched per terminal.
//!
//! The design rests on four rules, taken from the upstream project's docs:
//!
//! 1. Per-context state lives in environment variables, never in shared files.
//! 2. For a tool that insists on a file, give each context its own copy and
//!    point an environment variable at it.
//! 3. Unset before you set, or the last context leaks into the next.
//! 4. Put the active context in the prompt, and colour production red.
//!
//! Rule 3 used to be a hand-maintained list that drifted. Here the unset list is
//! derived from the union of every profile's keys, so it cannot.

pub mod app;
pub mod cli;
pub mod commands;
pub mod config;
pub mod error;
pub mod paths;
pub mod picker;
pub mod platform;
pub mod profile;
pub mod secrets;
pub mod style;
pub mod ui;
