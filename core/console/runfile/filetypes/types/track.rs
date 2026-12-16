//! track.rs -- the file type "track": a file of ordered references.
//! Why: a track walks marked blocks in order, so it holds a title, a
//! goal and references, grouped in phases when needed.
//! Called by: filetypes.rs (found by scanning filetypes/types/).

/// A file type: its name, what it is, and the kinds of block it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    /// The type's name, as written in a file's header.
    pub name: &'static str,
    /// A one-line description of the type.
    pub description: &'static str,
    /// The block types a file of this type may contain.
    pub types: &'static [&'static str],
}

/// Builds a file type from its name, description and the types it holds.
pub const fn file_type(
    name: &'static str,
    description: &'static str,
    types: &'static [&'static str],
) -> FileType {
    FileType {
        name,
        description,
        types,
    }
}

/// The track type.
pub const THE_TYPE: FileType = file_type(
    "track",
    "a track: a title, a goal and ordered references",
    &[
        "title",
        "paragraph",
        "reference",
        "group",
        "comment",
        "answer",
        "code",
        "repeat",
        "timer",
    ],
);

/// The track type, by its original name.
pub fn the_type() -> FileType {
    THE_TYPE
}
