//! default.rs -- the file type "default": any block is allowed.
//! Called by: filetypes (found by scanning filetypes/types/).

/// A file type understood by the runfile parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    /// The type's name, as written on a block's `type` line.
    pub name: &'static str,
    /// A short description, shown in docs and error messages.
    pub description: &'static str,
    /// When `true`, only a fixed set of block kinds is accepted;
    /// `false` lets any block through.
    pub restricted: bool,
}

/// Builds a [`FileType`].
pub const fn file_type(
    name: &'static str,
    description: &'static str,
    restricted: bool,
) -> FileType {
    FileType {
        name,
        description,
        restricted,
    }
}

/// The default type.
pub const THE_TYPE: FileType = file_type("default", "any block is allowed", false);
