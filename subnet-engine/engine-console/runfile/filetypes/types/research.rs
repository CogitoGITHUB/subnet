//! research.rs -- the file type "research": a paper in the usual order.
//! Why: a reader knows where to find the method and the results before opening the file.
//! Called by: filetypes.rs (found by scanning filetypes/types/).

/// A file type: what it is called, what it is for, and the kinds of block it may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    pub name: &'static str,
    pub description: &'static str,
    pub block_types: &'static [&'static str],
}

impl FileType {
    /// Makes a file type.
    pub const fn new(
        name: &'static str,
        description: &'static str,
        block_types: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            description,
            block_types,
        }
    }
}

/// Makes a file type.
pub const fn file_type(
    name: &'static str,
    description: &'static str,
    block_types: &'static [&'static str],
) -> FileType {
    FileType::new(name, description, block_types)
}

/// The sections a research page must hold, in this order.
#[allow(non_upper_case_globals)]
pub const the_sections: &[&str] = &[
    "Abstract",
    "Introduction",
    "Methods",
    "Results",
    "Discussion",
    "References",
];

/// The research type.
#[allow(non_upper_case_globals)]
pub const the_type: FileType = file_type(
    "research",
    "abstract, introduction, methods, results, discussion, references",
    &["title", "chapter", "paragraph", "code", "comment", "answer"],
);
