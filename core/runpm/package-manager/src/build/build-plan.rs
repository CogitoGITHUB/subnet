//! build-plan.rs -- the public promise for build execution: the
//! environment a step runs in, one step, the plural recipe runner, and
//! the host-tool preflight. It must not add logic of its own; the jobs
//! live in build_env.rs, build_executor.rs and build_systems/*.rs.
//! The contracts stay HERE, on the entry point, so blame lands on the
//! caller of execute_build_step and not on the module that happens to
//! hold the definition. dev_link.rs is the one caller.

/// Environment extras layered over the inherited environment for
/// spawn-and-wait: `(name, value)` pairs (D-025, SPEC-NEUTRAL 5).
pub type EnvExtras = Vec<(String, String)>;

// The contracts below are the public promise. They are re-exported from the
// modules that implement them, so every caller enters through this one
// entry point (dev_link.rs) and a contract change is blamed here.

/// Keyword dirs (`prefix`, `source`, `work`) -> env extras for
/// spawn-and-wait (D-025, SPEC-NEUTRAL 5).
pub use super::build_env::build_env;

/// build-step plus dirs -> `()`, running one vocabulary word, or an error
/// of kind `Config`.
pub use super::build_executor::execute_build_step;

/// `[build_step]` plus dirs -> `()`, in order, stopping at the first
/// failure.
///
/// `tools` is the ecosystem host-tool list (E-25): it is checked BEFORE the
/// first step, so a missing compiler fails before anything is built.
pub use super::build_executor::execute_build_steps;

/// `[String]` -> `()`, or an error of kind `Config` naming the missing
/// tool.
pub use super::build_executor::require_host_tools;
