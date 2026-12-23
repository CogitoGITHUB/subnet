// decision.rs -- the file type "decision": one decision, written the same way every time.
// Why: a decision that always names its context, options, choice and consequences can be
// read years later without asking anyone.
// Called by: filetypes.rs (found by scanning filetypes/types/).

/// A file type: its name, what it holds, and the kinds of blocks a page of it may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileType {
    pub name: &'static str,
    pub description: &'static str,
    pub blocks: &'static [&'static str],
}

/// Builds a [`FileType`]; usable in constant context.
pub const fn file_type(
    name: &'static str,
    description: &'static str,
    blocks: &'static [&'static str],
) -> FileType {
    FileType {
        name,
        description,
        blocks,
    }
}

/// The sections a decision page must hold, in this order.
pub const THE_SECTIONS: [&str; 4] = ["Context", "Options", "Decision", "Consequences"];

/// The decision type.
pub const THE_TYPE: FileType = file_type(
    "decision",
    "one decision: context, options, decision, consequences",
    &[
        "title",
        "chapter",
        "paragraph",
        "code",
        "comment",
        "answer",
    ],
);
