//! console-orchestrator: one package that runs and coordinates the console's
//! agents.
//!
//! Why: twelve upstream systems each solved a piece of this, with their own
//! config language, state folder and daemon. One package keeps one JSON shape,
//! one state root, one policy and one CLI. plan.run at the package root says
//! which features come from where.
//!
//! Called by: main.rs (the binary) and the console's MCP surface later.

pub mod approval;
pub mod audit;
pub mod backend;
pub mod bus;
pub mod cli;
pub mod contract;
pub mod discover;
pub mod error;
pub mod harness;
pub mod kill;
pub mod ledger;
pub mod r#loop;
pub mod run;
pub mod spend;
pub mod mcp;
pub mod policy;
pub mod session;
pub mod state_root;
pub mod store;
pub mod supervisor;
