// type.rs -- the shape of one file type.
// Why: every file type hands the engine the same record, so the engine never needs to
// know which types exist.
// Called by: filetypes.rs and every module in filetypes/types/.

use std::any::Any;

/// A file type: its name, a one-line description, and the block names a page of this
/// type may use (`Some(names)`), or `None` for any block.
///
/// The struct is transparent: its fields are what define equality, and `Debug`
/// prints them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileType {
    name: String,
    description: String,
    allowed_blocks: Option<Vec<String>>,
}

impl FileType {
    /// Make a file type from its name, its one-line description and the block names
    /// a page of it may use (`None` for any block).
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        allowed_blocks: Option<Vec<String>>,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            allowed_blocks,
        }
    }

    /// The type's name.
    pub fn file_type_name(&self) -> &str {
        &self.name
    }

    /// The type's one-line description.
    pub fn file_type_description(&self) -> &str {
        &self.description
    }

    /// The block names a page of this type may use, or `None` for any block.
    pub fn file_type_allowed_blocks(&self) -> Option<&[String]> {
        self.allowed_blocks.as_deref()
    }
}

/// The constructor for a [`FileType`].
pub fn file_type(
    name: impl Into<String>,
    description: impl Into<String>,
    allowed_blocks: Option<Vec<String>>,
) -> FileType {
    FileType::new(name, description, allowed_blocks)
}

/// The predicate for [`FileType`]: true when the value is a file type.
///
/// Rust values are statically typed, so the dynamic test takes `&dyn Any`, the
/// equivalent of a Racket value of unknown type.
pub fn file_type_p(value: &dyn Any) -> bool {
    value.is::<FileType>()
}
