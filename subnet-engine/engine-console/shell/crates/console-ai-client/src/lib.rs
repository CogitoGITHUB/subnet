//! An Agent Client Protocol (ACP) client over stdio, shared by every console UI.
//!
//! # What it is
//!
//! ACP is JSON-RPC 2.0 between two programs: the **agent** (the AI, such as
//! `opencode acp`) and the **client** (the program the user sees). This crate
//! is the client: it spawns the agent, speaks the protocol to it, and hands
//! every message to the caller as a typed [`client::Event`]. It draws nothing;
//! the shell, the editor, a zellij pane and the dashboard all link it instead
//! of writing their own protocol code.
//!
//! # The flow
//!
//! ```text
//! AcpClient::spawn(AgentCommand::opencode(), ClientOptions::new(cwd))
//!   handle.initialize()            -> Event::Initialized
//!   handle.new_session(cwd, [])    -> Event::SessionCreated
//!   handle.prompt(session, text)   -> Event::Update { .. } (streamed)
//!                                    Event::PermissionRequest { .. } (answer it)
//!                                    Event::PromptFinished
//! ```
//!
//! A [`transcript::Transcript`] folds the same events into turns and writes
//! them as runfile `prompt`, `answer`, `thought`, `tool` and `permission`
//! blocks, so every UI renders the same document.
//!
//! # Threads
//!
//! The client is blocking and uses the standard library only: two reader
//! threads (stdout and stderr), a channel of events, and cheap handles that
//! write requests. See [`client`] for the details. A UI runs it on its own
//! thread and polls [`client::AcpClient::try_next_event`], or blocks on
//! [`client::AcpClient::next_event`].
//!
//! # Modules
//!
//! - [`rpc`]: the JSON-RPC envelopes.
//! - [`acp`]: the ACP payloads, typed.
//! - [`client`]: the process, the event stream, the permission responder.
//! - [`transcript`]: turns and their runfile rendering.

pub mod acp;
pub mod client;
pub mod ollama;
pub mod rpc;
pub mod server;
pub mod transcript;

// The names a UI reaches for most, at the crate root.
pub use acp::{
    ConfigOption, InitializeResult, PermissionOption, PermissionRequest, PromptResult,
    SessionNewResult, SessionUpdate,
};
pub use client::{
    AcpClient, AcpHandle, AgentCommand, ClientOptions, Event, FsPolicy, FsRequestEvent,
    FsRequestKind, PermissionResponder,
};
pub use ollama::{Daemon, OllamaDaemon, OLLAMA_ADDR};
pub use rpc::{RequestId, RpcError};
pub use server::{
    ConsoleServer, HttpUrl, OpencodeServer, OpencodeStatus, ServerError, ServerSession, Startup,
};
pub use transcript::{Piece, ToolRecord, Transcript, Turn};
