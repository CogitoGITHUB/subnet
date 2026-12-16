//! One job: a table drawn as HTML.
//!
//! The table itself is decided by the table model; this module only draws it.
//! Keeping the structure apart from its rendering lets a table be drawn in
//! more than one way without the structure changing. This is the first of
//! those drawings.
//!
//! A missing cell is drawn as an empty cell, never as the word null, because
//! a missing value is not a value and saying null would claim it was one.
//!
//! Who calls it: the to-html command, and anyone who wants a table on a page.

/// One cell of a table: either it is there and holds a value, or it is
/// missing and holds nothing at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cell {
    /// The cell is not there. An empty string is not the same thing.
    Missing,
    /// The cell is there and holds this text.
    Present(String),
}

impl Cell {
    /// A cell that is missing.
    pub fn missing() -> Self {
        Cell::Missing
    }

    /// A cell that is there and holds `value`.
    pub fn value(value: impl Into<String>) -> Self {
        Cell::Present(value.into())
    }
}

/// One column of a table, named by its heading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
}

impl Column {
    pub fn new(name: impl Into<String>) -> Self {
        Column { name: name.into() }
    }
}

/// One row of a table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableRow {
    pub cells: Vec<Cell>,
}

impl TableRow {
    pub fn new(cells: Vec<Cell>) -> Self {
        TableRow { cells }
    }
}

/// A table: its columns, an optional header row, its rows and an optional
/// caption.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DataTable {
    pub columns: Vec<Column>,
    pub header: Option<Vec<Cell>>,
    pub rows: Vec<TableRow>,
    pub caption: Option<String>,
}

impl DataTable {
    pub fn new(
        columns: Vec<Column>,
        header: Option<Vec<Cell>>,
        rows: Vec<TableRow>,
        caption: Option<String>,
    ) -> Self {
        DataTable {
            columns,
            header,
            rows,
            caption,
        }
    }
}

/// The columns of a table.
pub fn data_table_columns(table: &DataTable) -> &[Column] {
    &table.columns
}

/// The header of a table, if it has one.
pub fn data_table_header(table: &DataTable) -> Option<&[Cell]> {
    table.header.as_deref()
}

/// The rows of a table.
pub fn data_table_rows(table: &DataTable) -> &[TableRow] {
    &table.rows
}

/// The caption of a table, if it has one.
pub fn data_table_caption(table: &DataTable) -> Option<&str> {
    table.caption.as_deref()
}

/// The cells of a row.
pub fn table_row_cells(row: &TableRow) -> &[Cell] {
    &row.cells
}

/// Whether a cell is there.
pub fn table_cell_present(cell: &Cell) -> bool {
    matches!(cell, Cell::Present(_))
}

/// The value of a cell; a missing cell holds the empty text.
pub fn table_cell_value(cell: &Cell) -> &str {
    match cell {
        Cell::Present(value) => value,
        Cell::Missing => "",
    }
}

/// The name of a column.
pub fn column_name(column: &Column) -> &str {
    &column.name
}

/// Draws a table as an HTML table element: a caption, a head with one cell
/// for each column, and a body with one row for each row of the table. The
/// drawing is one string, with the newlines a reader needs to see the
/// structure.
pub fn table_to_html(table: &DataTable) -> String {
    let columns = data_table_columns(table);
    let header = data_table_header(table);
    let rows = data_table_rows(table);
    let caption = data_table_caption(table);

    let mut out = String::new();
    out.push_str("<table>\n");
    if let Some(caption) = caption {
        out.push_str("  <caption>");
        out.push_str(&escape_html(caption));
        out.push_str("</caption>\n");
    }
    out.push_str("  <thead>\n    <tr>\n");
    match header {
        Some(header) => {
            for cell in header {
                out.push_str("      <th>");
                out.push_str(&escape_html(cell_text(cell)));
                out.push_str("</th>\n");
            }
        }
        None => {
            for column in columns {
                out.push_str("      <th>");
                out.push_str(&escape_html(column_name(column)));
                out.push_str("</th>\n");
            }
        }
    }
    out.push_str("    </tr>\n  </thead>\n");
    out.push_str("  <tbody>\n");
    for row in rows {
        out.push_str("    <tr>\n");
        for cell in table_row_cells(row) {
            out.push_str("      ");
            out.push_str(&cell_to_html(cell));
            out.push('\n');
        }
        out.push_str("    </tr>\n");
    }
    out.push_str("  </tbody>\n</table>\n");
    out
}

/// Draws one cell. A cell that is there holds its value; a cell that is
/// missing holds nothing at all.
pub fn cell_to_html(cell: &Cell) -> String {
    if table_cell_present(cell) {
        format!("<td>{}</td>", escape_html(table_cell_value(cell)))
    } else {
        "<td></td>".to_string()
    }
}

/// Gives back the text of a cell, so a header cell and a data cell are read
/// the same way.
pub fn cell_text(cell: &Cell) -> &str {
    if table_cell_present(cell) {
        table_cell_value(cell)
    } else {
        ""
    }
}

/// Writes the characters that HTML reads as markup as the entities that
/// stand for them.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}
