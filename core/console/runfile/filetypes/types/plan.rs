// plan.rs -- the file type "plan": a goal, the steps, and when it is done.
// Why: a plan that states its goal and its done-when cannot be silently finished or dropped.
// Called by: filetypes.rs (found by scanning filetypes/types/).

/// A file type: its name, a short description, and the block kinds a page of it may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    pub name: &'static str,
    pub description: &'static str,
    pub elements: &'static [&'static str],
}

impl FileType {
    /// Build a file type from its name, description and allowed block kinds.
    pub const fn new(
        name: &'static str,
        description: &'static str,
        elements: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            description,
            elements,
        }
    }
}

/// The sections a plan page must hold, in this order.
pub const THE_SECTIONS: &[&str] = &["Goal", "Steps", "Done when", "Open questions"];

/// The plan type.
pub const THE_TYPE: FileType = FileType::new(
    "plan",
    "a goal, its steps, when it is done, what is open",
    &["title", "chapter", "paragraph", "comment", "answer"],
);
