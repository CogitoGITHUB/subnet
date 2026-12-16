//! journal.rs -- the file type "journal": dated entries, prose only.
//! Called by: filetypes.rs (found by scanning filetypes/types/).

/// A file type: its name, a short description, and the sections it contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    pub name: &'static str,
    pub description: &'static str,
    pub sections: &'static [&'static str],
}

/// The journal type.
pub const THE_TYPE: FileType = FileType {
    name: "journal",
    description: "dated entries of prose",
    sections: &["title", "chapter", "paragraph", "answer"],
};
