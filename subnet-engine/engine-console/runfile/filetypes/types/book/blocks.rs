// blocks.rs -- the block names a book page may use (a module of the book type).
// Called by: type.rs in this folder.

/// The block names a book may use.
pub const BOOK_BLOCKS: &[&str] = &[
    "title",
    "chapter",
    "paragraph",
    "code",
    "comment",
    "answer",
    "cover",
    "title-page",
    "copyright",
    "preface",
    "contents",
    "figures",
    "tables",
    "figure",
    "footnote",
    "reference",
    "bibliography",
    "index",
    "volume",
    "list",
    "steps",
    "definition",
    "example",
    "exercise",
    "space",
    "formula",
    "callout",
    "pin",
    "part",
    "appendix",
    "glossary",
    "abstract",
    "dedication",
    "epigraph",
    "acknowledgments",
    "claim",
    "evidence",
    "hypothesis",
    "remark",
    "quote",
    "aside",
    "link",
];

/// The block names a book may use, as a slice.
pub fn book_blocks() -> &'static [&'static str] {
    BOOK_BLOCKS
}
