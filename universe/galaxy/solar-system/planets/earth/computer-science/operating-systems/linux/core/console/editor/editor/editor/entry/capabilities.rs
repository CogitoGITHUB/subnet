//! The capabilities of the editor's agent entry.
//!
//! A capability names something the agent may do, says whether doing it
//! changes state, and describes it for the user. What the table declares has
//! to agree with what the security module says about each name.

/// One capability: what it is called, whether it changes state, and how to
/// describe it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capability {
    pub name: &'static str,
    pub mutating: bool,
    pub description: &'static str,
}

/// Every capability the agent entry knows.
pub const THE_CAPABILITIES: &[Capability] = &[
    Capability {
        name: "routes",
        mutating: false,
        description: "walk the routing: every key, every layer",
    },
    Capability {
        name: "keys",
        mutating: false,
        description: "list the keys and what each one means",
    },
    Capability {
        name: "tasks",
        mutating: false,
        description: "list the task table",
    },
    Capability {
        name: "agent",
        mutating: false,
        description: "show the agent's state and its pins",
    },
    Capability {
        name: "audit",
        mutating: false,
        description: "show the audit: what changed, and who changed it",
    },
    Capability {
        name: "task",
        mutating: true,
        description: "run one task of the task table",
    },
    Capability {
        name: "bake",
        mutating: true,
        description: "bake the meaning side into the hot path",
    },
    Capability {
        name: "send",
        mutating: true,
        description: "send the bundle to the agent",
    },
    Capability {
        name: "checkpoint",
        mutating: true,
        description: "make a checkpoint of the tree",
    },
    Capability {
        name: "rollback",
        mutating: true,
        description: "put the tree back at a checkpoint",
    },
    Capability {
        name: "stop",
        mutating: true,
        description: "throw or clear the stop switch",
    },
    Capability {
        name: "permit",
        mutating: true,
        description: "answer a permission ask",
    },
    Capability {
        name: "agent-end",
        mutating: true,
        description: "end the agent's session",
    },
    Capability {
        name: "audit-accept",
        mutating: true,
        description: "accept a change of the audit",
    },
    Capability {
        name: "audit-undo",
        mutating: true,
        description: "undo a change of the audit",
    },
    Capability {
        name: "plugin",
        mutating: false,
        description: "show the plugins the editor knows, and what state says",
    },
    Capability {
        name: "plugin-register",
        mutating: true,
        description: "register a plugin from its manifest",
    },
    Capability {
        name: "plugin-install",
        mutating: true,
        description: "ask state to install a plugin",
    },
    Capability {
        name: "plugin-call",
        mutating: true,
        description: "call one seam call on one plugin",
    },
];

/// The capability names, sorted.
pub fn capability_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = THE_CAPABILITIES.iter().map(|cap| cap.name).collect();
    names.sort_unstable();
    names
}

/// The capability called `name`, if there is one.
pub fn capability_of(name: &str) -> Option<&'static Capability> {
    THE_CAPABILITIES.iter().find(|cap| cap.name == name)
}

/// Whether the table's declaration for `name` matches what security says
/// about it: known, and mutating exactly when it changes state.
pub fn declaration_agrees(name: &str) -> bool {
    match capability_of(name) {
        Some(cap) => crate::security::state_changing(name) == cap.mutating,
        None => false,
    }
}

/// The first capability whose declaration does not match what security says,
/// if any.
pub fn declaration_honest() -> Option<&'static str> {
    THE_CAPABILITIES
        .iter()
        .find(|cap| crate::security::state_changing(cap.name) != cap.mutating)
        .map(|cap| cap.name)
}
