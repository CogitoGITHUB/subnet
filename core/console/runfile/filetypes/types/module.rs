//! module.rs -- the file type "module": a piece of code explained before it is shown.
//! Why: a module page that states its purpose first can be read without running the code.
//! Called by: filetypes.rs (found by scanning filetypes/types/).

/// A file type: its name, a short description, and the kinds of blocks it may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    pub name: &'static str,
    pub description: &'static str,
    pub blocks: &'static [&'static str],
}

/// Builds a file type (the `file-type` constructor).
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

/// The sections a module page must hold, in this order.
pub const THE_SECTIONS: &[&str] = &["Purpose", "Code"];

/// The module type.
pub const THE_TYPE: FileType = file_type(
    "module",
    "a purpose, then the code",
    &[
        "title",
        "chapter",
        "paragraph",
        "code",
        "comment",
        "answer",
    ],
);

impl FileType {
    /// Whether this type accepts a block of the given kind.
    pub fn accepts(&self, block: &str) -> bool {
        self.blocks.contains(&block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_type_shape() {
        assert_eq!(THE_TYPE.name, "module");
        assert_eq!(THE_SECTIONS, ["Purpose", "Code"]);
        assert!(THE_TYPE.accepts("purpose") == false);
        assert!(THE_TYPE.accepts("code"));
    }
}
