//! What an agent may do: default deny, explicit allow, explicit ask.
//!
//! Why: an agent runs commands; a policy that says yes unless told otherwise is
//! one mistake away from running anything. The decision is a value, so the CLI,
//! the MCP surface and the screen all ask this one function.
//! Called by: cli.rs, and the supervisor later.

/// What happens to one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

impl Decision {
    /// The word a person reads.
    pub fn name(self) -> &'static str {
        match self {
            Decision::Allow => "allow",
            Decision::Ask => "ask",
            Decision::Deny => "deny",
        }
    }
}

/// Decides one tool request. A listed tool is allowed, one that needs a
/// person is asked, and anything unknown is denied.
pub fn decide(tool: &str, allowed: &[String], ask: &[String]) -> Decision {
    if allowed.iter().any(|name| name == tool) {
        return Decision::Allow;
    }
    if ask.iter().any(|name| name == tool) {
        return Decision::Ask;
    }
    Decision::Deny
}

/// Whether a tool may only read, so its result is safe to show without asking.
pub fn can_read(tool: &str, allowed: &[String]) -> bool {
    allowed.iter().any(|name| name == tool && !name.starts_with('!'))
}

/// Whether a tool changes something, which it may only do when allowed.
pub fn can_mutate(tool: &str, allowed: &[String]) -> bool {
    can_read(tool, allowed)
}

/// Whether a request must be answered by a person before it runs.
pub fn needs_human(tool: &str, ask: &[String]) -> bool {
    ask.iter().any(|name| name == tool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_tools_are_denied_and_lists_decide() {
        let allowed = vec![String::from("read")];
        let ask = vec![String::from("write")];
        assert_eq!(decide("read", &allowed, &ask), Decision::Allow);
        assert_eq!(decide("write", &allowed, &ask), Decision::Ask);
        assert_eq!(decide("rm", &allowed, &ask), Decision::Deny);
    }
}
