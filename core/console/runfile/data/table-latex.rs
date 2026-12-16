//! One job: a table drawn as LaTeX.
//!
//! The table itself is decided by the table model; this module only draws it.
//! The owner asked for the table structure to be kept apart from its
//! rendering, so that a table can be drawn in more than one way without the
//! structure changing. This is the second of those drawings.
//!
//! A missing cell is drawn as an empty cell, never as the word null, because a
//! missing value is not a value.
//!
//! Who calls it: the `to-latex` command, and anyone who wants a table in a
//! paper.

/// One cell of a table. A cell either holds a value or is missing; a missing
/// cell holds nothing at all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableCell {
    value: Option<String>,
}

impl TableCell {
    /// A cell that holds `value`.
    pub fn text(value: impl Into<String>) -> Self {
        TableCell {
            value: Some(value.into()),
        }
    }

    /// A cell that is missing: it holds nothing.
    pub fn missing() -> Self {
        TableCell { value: None }
    }
}

/// One row of a table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableRow {
    cells: Vec<TableCell>,
}

impl TableRow {
    /// A row made of `cells`.
    pub fn new(cells: Vec<TableCell>) -> Self {
        TableRow { cells }
    }
}

/// A table: its columns, an optional header row, its rows and an optional
/// caption.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataTable {
    columns: Vec<String>,
    header: Option<TableRow>,
    rows: Vec<TableRow>,
    caption: Option<String>,
}

impl DataTable {
    /// A table with `columns` and nothing else yet.
    pub fn new(columns: Vec<String>) -> Self {
        DataTable {
            columns,
            header: None,
            rows: Vec::new(),
            caption: None,
        }
    }

    /// The same table, with a header row.
    pub fn with_header(mut self, header: TableRow) -> Self {
        self.header = Some(header);
        self
    }

    /// The same table, with rows.
    pub fn with_rows(mut self, rows: Vec<TableRow>) -> Self {
        self.rows = rows;
        self
    }

    /// The same table, with a caption.
    pub fn with_caption(mut self, caption: impl Into<String>) -> Self {
        self.caption = Some(caption.into());
        self
    }
}

/// The columns of `table`.
pub fn data_table_columns(table: &DataTable) -> &[String] {
    &table.columns
}

/// The header row of `table`, if it has one.
pub fn data_table_header(table: &DataTable) -> Option<&TableRow> {
    table.header.as_ref()
}

/// The rows of `table`.
pub fn data_table_rows(table: &DataTable) -> &[TableRow] {
    &table.rows
}

/// The caption of `table`, if it has one.
pub fn data_table_caption(table: &DataTable) -> Option<&str> {
    table.caption.as_deref()
}

/// The cells of `row`.
pub fn table_row_cells(row: &TableRow) -> &[TableCell] {
    &row.cells
}

/// Whether `cell` holds a value.
pub fn table_cell_present(cell: &TableCell) -> bool {
    cell.value.is_some()
}

/// The value of `cell`, if it holds one.
pub fn table_cell_value(cell: &TableCell) -> Option<&str> {
    cell.value.as_deref()
}

/// Draws a table as a LaTeX tabular: a caption, a rule under the header, one
/// column of left-aligned text, and the rows.
pub fn table_to_latex(table: &DataTable) -> String {
    let columns = data_table_columns(table);
    let header = data_table_header(table);
    let rows = data_table_rows(table);
    let caption = data_table_caption(table);
    let mut out = String::new();
    out.push_str("\\begin{tabular}{|");
    for _column in columns {
        out.push_str("l|");
    }
    out.push_str("}\n");
    if let Some(caption) = caption {
        out.push_str(&format!("\\caption{{{}}}\n", escape_latex(caption)));
    }
    out.push_str("\\hline\n");
    if let Some(header) = header {
        out.push_str(&row_line(table_row_cells(header)));
        out.push_str(" \\\\\n");
        out.push_str("\\hline\n");
    }
    for row in rows {
        out.push_str(&row_line(table_row_cells(row)));
        out.push_str(" \\\\\n");
    }
    out.push_str("\\hline\n");
    out.push_str("\\end{tabular}\n");
    out
}

/// Draws the cells of one row, with the LaTeX column mark between them and not
/// after the last one, because a mark after the last cell is a column that does
/// not exist.
pub fn row_line(cells: &[TableCell]) -> String {
    let mut out = String::new();
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.push_str(" & ");
        }
        out.push_str(&cell_to_latex(cell));
    }
    out
}

/// Draws one cell. A cell that is missing holds nothing.
pub fn cell_to_latex(cell: &TableCell) -> String {
    match table_cell_value(cell) {
        Some(value) => escape_latex(value),
        None => String::new(),
    }
}

/// Writes the characters LaTeX reads as markup as the commands that stand for
/// them.
pub fn escape_latex(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("\\&"),
            '%' => out.push_str("\\%"),
            '$' => out.push_str("\\$"),
            '#' => out.push_str("\\#"),
            '_' => out.push_str("\\_"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '~' => out.push_str("\\textasciitilde{}"),
            '^' => out.push_str("\\textasciicircum{}"),
            '\\' => out.push_str("\\textbackslash{}"),
            other => out.push(other),
        }
    }
    out
}
