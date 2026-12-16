//! package.rs -- one software package for the package manager.

/// A kind of file the runfile console knows about.
///
/// It has a machine name, a one-line description and the fields a file of
/// that type may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    /// Short machine-readable name, e.g. `"package"`.
    pub name: &'static str,
    /// One-line human description.
    pub description: &'static str,
    /// The fields a file of this type may carry, in display order.
    pub fields: &'static [&'static str],
}

impl FileType {
    /// The field names of this type.
    pub fn fields(&self) -> &'static [&'static str] {
        self.fields
    }

    /// Whether this type declares a field called `field`.
    pub fn has_field(&self, field: &str) -> bool {
        self.fields.iter().any(|f| *f == field)
    }
}

/// One software package for the package manager.
pub static THE_TYPE: FileType = FileType {
    name: "package",
    description: "one software package",
    fields: &[
        "title",
        "summary",
        "description",
        "identity",
        "origin",
        "forge",
        "stage",
        "deliver",
        "proof",
        "needs",
        "notes",
        "comment",
        "answer",
    ],
};

/// The type as a value, mirroring Racket's `the-type`.
pub fn the_type() -> &'static FileType {
    &THE_TYPE
}
