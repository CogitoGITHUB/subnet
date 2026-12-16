//! note.rs -- the file type "note": one idea, a few paragraphs, no sections.
//! Why: a note that cannot grow sections stays one idea; a bigger one is another type.
//! Called by: filetypes.rs (found by scanning filetypes/types/).

/// A file type: its name, what it describes, and the kinds of sections it may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    pub name: &'static str,
    pub description: &'static str,
    pub sections: &'static [&'static str],
}

impl FileType {
    pub const fn new(
        name: &'static str,
        description: &'static str,
        sections: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            description,
            sections,
        }
    }
}

/// The note type.
pub const THE_TYPE: FileType = FileType::new(
    "note",
    "one idea in a few paragraphs, no sections",
    &["title", "paragraph", "code", "comment", "answer"],
);
