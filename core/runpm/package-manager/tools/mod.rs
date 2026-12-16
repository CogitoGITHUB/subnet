//! Hand-run drivers and probes kept beside the crate: they are modules so
//! they can use the package manager's own code, and each keeps its own
//! `main`.

#[path = "build-lua.rs"]
pub mod build_lua;
#[path = "hello-fetch.rs"]
pub mod hello_fetch;
#[path = "probe-blob.rs"]
pub mod probe_blob;
#[path = "repl.rs"]
pub mod repl;
