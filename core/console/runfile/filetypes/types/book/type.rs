// type.rs -- the file type "book", in its own folder so it can grow modules.
// Called by: filetypes.rs (found by scanning filetypes/types/).

use super::super::_base::{file_type, FileType};
use super::blocks::book_blocks;

/// The book type.
pub fn the_type() -> FileType {
    file_type(
        "book",
        "chapters of sections and prose",
        Some(book_blocks().iter().map(|name| name.to_string()).collect()),
    )
}
