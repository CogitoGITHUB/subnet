//! The file type "todo": a list of tasks, grouped in sections.

/// A registered file type: its name, a short description, and the kinds of
/// things its documents are made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    pub name: &'static str,
    pub description: &'static str,
    pub things: &'static [&'static str],
}

/// Builds a [`FileType`].
#[must_use]
pub const fn file_type(
    name: &'static str,
    description: &'static str,
    things: &'static [&'static str],
) -> FileType {
    FileType {
        name,
        description,
        things,
    }
}

/// The todo type.
pub const THE_TYPE: FileType = file_type(
    "todo",
    "tasks grouped in sections",
    &["title", "chapter", "paragraph", "comment", "answer"],
);
