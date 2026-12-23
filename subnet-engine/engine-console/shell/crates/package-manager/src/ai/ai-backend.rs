//! ai-backend.rs -- the AI seam.
//!
//! One trait, [`AiBackend`], answers a prompt with text. The default
//! implementation shells out to `opencode run "<prompt>"`: one message in,
//! the answer out, no HTTP client and no AI SDK in this crate. A different
//! agent plugs in by implementing the trait, which is what the user's
//! orchestrator will do later.
//!
//! `RUNPM_AI_MODEL` overrides the model handed to `opencode run --model`.

use std::fmt;
use std::process::Command;

// ---------------------------------------------------------------------------
// Errors

/// What went wrong asking the backend: a one-line message with context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiError {
    pub message: String,
}

impl AiError {
    pub fn new(message: impl Into<String>) -> Self {
        AiError {
            message: message.into(),
        }
    }
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AiError {}

pub type AiResult<T> = Result<T, AiError>;

// ---------------------------------------------------------------------------
// The seam

/// Anything that can answer a prompt. Implementations must not draw:
/// they return the answer as text and the caller decides what to show.
pub trait AiBackend {
    fn ask(&self, prompt: &str) -> AiResult<String>;
}

// ---------------------------------------------------------------------------
// The default backend

/// The default backend: a non-interactive `opencode run` per question.
pub struct OpenCodeBackend {
    /// The model passed as `--model`, when the environment names one.
    pub model: Option<String>,
    /// The OpenCode session to continue, when one is configured.
    pub session: Option<String>,
}

impl OpenCodeBackend {
    /// The backend configured by the environment (`RUNPM_AI_MODEL`,
    /// `RUNPM_AI_SESSION` or the saved session).
    pub fn from_env() -> Self {
        let model = std::env::var("RUNPM_AI_MODEL")
            .ok()
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty());
        let session = super::ai_command::configured_session();
        OpenCodeBackend { model, session }
    }
}

impl AiBackend for OpenCodeBackend {
    fn ask(&self, prompt: &str) -> AiResult<String> {
        let mut command = Command::new("opencode");
        command.arg("run");
        if let Some(session) = &self.session {
            command.arg("--session").arg(session.as_str());
        }
        command.arg(prompt);
        if let Some(model) = &self.model {
            command.arg("--model").arg(model.as_str());
        }
        // A non-interactive question must never block on a prompt: with
        // stdin closed, a permission question fails instead of waiting.
        command.stdin(std::process::Stdio::null());
        let output = command
            .output()
            .map_err(|error| AiError::new(format!("cannot run `opencode run`: {error}")))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let detail = if stderr.trim().is_empty() {
                stdout.trim()
            } else {
                stderr.trim()
            };
            return Err(AiError::new(format!(
                "`opencode run` exited with {}: {}",
                output.status.code().unwrap_or(-1),
                detail
            )));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
}

/// The backend a command uses unless a caller supplies another.
pub fn default_backend() -> OpenCodeBackend {
    OpenCodeBackend::from_env()
}
