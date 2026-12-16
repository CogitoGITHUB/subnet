//! Tables as data: their columns, header, rows, and whether cells fit the
//! columns they sit under.

/// A declaration is a keyword and its value, in the order they were written.
pub type Declaration = (String, String);

/// The types a column may declare.
pub const COLUMN_TYPES: &[&str] = &["text", "number", "integer", "bool", "date", "json"];

/// The keyword that says a row is this row, so a reader can point at it.
pub const ROW_ID_KEYWORD: &str = "row-id";

/// The keyword that holds one cell's value.
pub const CELL_KEYWORD: &str = "cell";

/// The keyword that declares one column.
pub const COLUMN_KEYWORD: &str = "column";

/// The keyword that holds the table's caption.
pub const CAPTION_KEYWORD: &str = "caption";

/// A column says what a cell under it may hold: a name, a type, and whether
/// the column may be left empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub column_type: String,
    pub optional: bool,
}

/// A cell holds a value and says whether it is there. A cell that is not there
/// is a missing value, which is not the same as a cell holding `""`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableCell {
    pub value: String,
    pub present: bool,
}

/// A row holds an optional identifier and its cells, in the order the columns
/// were declared.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableRow {
    pub id: Option<String>,
    pub cells: Vec<TableCell>,
}

/// A table holds everything a table is: a caption, its columns, its header row
/// and its rows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataTable {
    pub caption: Option<String>,
    pub columns: Vec<Column>,
    pub header: Option<Vec<TableCell>>,
    pub rows: Vec<TableRow>,
}

/// One problem with a table: what kind it is, what is wrong, and what to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableProblem {
    pub kind: &'static str,
    pub description: String,
    pub remedy: String,
}

impl TableProblem {
    fn new(kind: &'static str, description: impl Into<String>, remedy: impl Into<String>) -> Self {
        Self {
            kind,
            description: description.into(),
            remedy: remedy.into(),
        }
    }
}

/// A node that is known to be a block node.
pub trait BlockNode {
    fn block_node_name(&self) -> &str;
    fn block_node_declarations(&self) -> &[Declaration];
    fn block_node_children(&self) -> &[Self]
    where
        Self: Sized;
}

/// A node that carries named properties.
pub trait Properties {
    fn property_of(&self, keyword: &str) -> Option<String>;
}

pub fn column(name: impl Into<String>, column_type: impl Into<String>, optional: bool) -> Column {
    Column {
        name: name.into(),
        column_type: column_type.into(),
        optional,
    }
}

pub fn column_name(column: &Column) -> &str {
    &column.name
}

pub fn column_type(column: &Column) -> &str {
    &column.column_type
}

pub fn column_optional(column: &Column) -> bool {
    column.optional
}

pub fn table_cell(value: impl Into<String>, present: bool) -> TableCell {
    TableCell {
        value: value.into(),
        present,
    }
}

pub fn table_cell_value(cell: &TableCell) -> &str {
    &cell.value
}

pub fn table_cell_present(cell: &TableCell) -> bool {
    cell.present
}

pub fn table_row(id: Option<String>, cells: Vec<TableCell>) -> TableRow {
    TableRow { id, cells }
}

pub fn table_row_id(row: &TableRow) -> Option<&str> {
    row.id.as_deref()
}

pub fn table_row_cells(row: &TableRow) -> &[TableCell] {
    &row.cells
}

pub fn data_table(
    caption: Option<String>,
    columns: Vec<Column>,
    header: Option<Vec<TableCell>>,
    rows: Vec<TableRow>,
) -> DataTable {
    DataTable {
        caption,
        columns,
        header,
        rows,
    }
}

pub fn data_table_caption(table: &DataTable) -> Option<&str> {
    table.caption.as_deref()
}

pub fn data_table_columns(table: &DataTable) -> &[Column] {
    &table.columns
}

pub fn data_table_header(table: &DataTable) -> Option<&[TableCell]> {
    table.header.as_deref()
}

pub fn data_table_rows(table: &DataTable) -> &[TableRow] {
    &table.rows
}

/// Pick the declarations of a node that carry one keyword, in the order they
/// were written.
pub fn declaration_values<N: BlockNode>(node: &N, keyword: &str) -> Vec<String> {
    node.block_node_declarations()
        .iter()
        .filter(|(declaration_keyword, _)| declaration_keyword.as_str() == keyword)
        .map(|(_, value)| value.clone())
        .collect()
}

/// Read a table block and answer the table it holds, or `None` when the block
/// is not a table.
pub fn read_table<N>(node: &N) -> Option<DataTable>
where
    N: BlockNode + Properties,
{
    if node.block_node_name() != "table" {
        return None;
    }

    Some(data_table(
        read_caption(node),
        read_columns(node),
        read_header(node),
        read_rows(node),
    ))
}

fn read_caption<N: BlockNode>(node: &N) -> Option<String> {
    declaration_values(node, CAPTION_KEYWORD)
        .into_iter()
        .next()
}

fn read_columns<N: BlockNode>(node: &N) -> Vec<Column> {
    declaration_values(node, COLUMN_KEYWORD)
        .iter()
        .map(|text| read_column(text))
        .collect()
}

fn read_column(text: &str) -> Column {
    let parts: Vec<&str> = text
        .trim()
        .split(' ')
        .filter(|part| !part.is_empty())
        .collect();

    if parts.is_empty() {
        column("", "text", false)
    } else if parts.len() == 1 {
        column(parts[0], "text", false)
    } else {
        let optional = parts.len() >= 3 && parts[2] == "optional";
        column(parts[0], parts[1], optional)
    }
}

fn read_header<N: BlockNode>(node: &N) -> Option<Vec<TableCell>> {
    node.block_node_children()
        .iter()
        .find(|child| child.block_node_name() == "header")
        .map(|header| read_cells(header))
}

fn read_rows<N>(node: &N) -> Vec<TableRow>
where
    N: BlockNode + Properties,
{
    node.block_node_children()
        .iter()
        .filter(|child| child.block_node_name() == "row")
        .map(|child| table_row(child.property_of(ROW_ID_KEYWORD), read_cells(child)))
        .collect()
}

fn read_cells<N: BlockNode>(node: &N) -> Vec<TableCell> {
    declaration_values(node, CELL_KEYWORD)
        .into_iter()
        .map(|text| {
            if text.trim().is_empty() {
                table_cell("", false)
            } else {
                table_cell(text, true)
            }
        })
        .collect()
}

/// Read a table and say what does not fit, in the order the problems appear.
pub fn validate_table(table: &DataTable) -> Vec<TableProblem> {
    let mut problems = Vec::new();
    problems.extend(check_columns(table));
    problems.extend(check_header(table));
    problems.extend(check_rows(table));
    problems
}

fn check_columns(table: &DataTable) -> Vec<TableProblem> {
    let columns = &table.columns;
    let mut problems = Vec::new();

    if columns.is_empty() {
        problems.push(TableProblem::new(
            "table-has-no-columns",
            "the table declares no column",
            "add a `column:` line under the table's start line, one for each column",
        ));
    }

    for column in columns {
        if !COLUMN_TYPES.contains(&column.column_type.as_str()) {
            problems.push(TableProblem::new(
                "unknown-column-type",
                format!(
                    "the column {} has the type {}, which is not a type a column may have",
                    column.name, column.column_type
                ),
                format!("use one of ({})", COLUMN_TYPES.join(" ")),
            ));
        }
    }

    problems
}

fn check_header(table: &DataTable) -> Vec<TableProblem> {
    if let Some(header) = &table.header {
        if header.len() != table.columns.len() {
            return vec![TableProblem::new(
                "header-does-not-match-the-columns",
                format!(
                    "the header holds {} cell(s) and the table declares {} column(s)",
                    header.len(),
                    table.columns.len()
                ),
                "give the header one cell for each column, or leave the header out",
            )];
        }
    }

    Vec::new()
}

fn check_rows(table: &DataTable) -> Vec<TableProblem> {
    let mut problems = Vec::new();

    for (index, row) in table.rows.iter().enumerate() {
        problems.extend(row_problems(row, &table.columns, index));
    }

    problems
}

fn row_problems(row: &TableRow, columns: &[Column], index: usize) -> Vec<TableProblem> {
    let cells = &row.cells;
    let where_ = row_where(row, index);
    let mut problems = Vec::new();

    if cells.len() > columns.len() {
        problems.push(TableProblem::new(
            "row-has-too-many-cells",
            format!(
                "the row {} holds {} cell(s) and the table declares {} column(s)",
                where_,
                cells.len(),
                columns.len()
            ),
            "give the row one cell for each column, or remove a cell",
        ));
    } else if cells.len() < columns.len() {
        problems.push(TableProblem::new(
            "row-has-too-few-cells",
            format!(
                "the row {} holds {} cell(s) and the table declares {} column(s)",
                where_,
                cells.len(),
                columns.len()
            ),
            "give the row one cell for each column, or remove a column",
        ));
    }

    for (cell, column) in cells.iter().zip(columns) {
        if cell.present && !value_fits_type(&cell.value, &column.column_type) {
            problems.push(TableProblem::new(
                "value-does-not-fit-the-column",
                format!(
                    "the cell {} of the row {} holds {}, which is not a {}",
                    column.name, where_, cell.value, column.column_type
                ),
                format!(
                    "write a value of the type {}, or change the type of the column",
                    column.column_type
                ),
            ));
        }
    }

    for (cell, column) in cells.iter().zip(columns) {
        if !cell.present && !column.optional {
            problems.push(TableProblem::new(
                "missing-value-in-a-column-that-may-not-be-empty",
                format!(
                    "the cell {} of the row {} is missing, and that column may not be empty",
                    column.name, where_
                ),
                "give the cell a value, or mark the column optional",
            ));
        }
    }

    problems
}

fn row_where(row: &TableRow, index: usize) -> String {
    match &row.id {
        Some(id) if !id.trim().is_empty() => format!("with the id {}", id),
        _ => format!("at the place {}", index + 1),
    }
}

/// Say whether a value may sit under a column of that type.
pub fn value_fits_type(value: &str, column_type: &str) -> bool {
    let trimmed = value.trim();

    match column_type {
        "text" => true,
        "number" => is_number(trimmed),
        "integer" => is_integer(trimmed),
        "bool" => matches!(trimmed, "true" | "false" | "yes" | "no"),
        "date" => date_shaped(trimmed),
        "json" => json_shaped(trimmed),
        _ => false,
    }
}

fn date_shaped(value: &str) -> bool {
    if !value.is_ascii() || value.len() != 10 {
        return false;
    }

    let bytes = value.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }

    is_number(&value[0..4]) && is_number(&value[5..7]) && is_number(&value[8..10])
}

fn json_shaped(value: &str) -> bool {
    let trimmed = value.trim();

    match trimmed.chars().next() {
        None => false,
        Some(c) => {
            matches!(c, '{' | '[' | '"' | 't' | 'f' | 'n' | '-') || c.is_numeric()
        }
    }
}

/// Say what is wrong with a table, one plain sentence per problem.
pub fn table_errors(table: &DataTable) -> Vec<String> {
    validate_table(table)
        .into_iter()
        .map(|problem| {
            format!(
                "{}: {}; what to do: {}",
                problem.kind, problem.description, problem.remedy
            )
        })
        .collect()
}

fn strip_sign(value: &str) -> &str {
    value
        .strip_prefix('+')
        .or_else(|| value.strip_prefix('-'))
        .unwrap_or(value)
}

fn strip_number_prefixes(mut value: &str) -> (u32, Option<bool>, &str) {
    let mut radix = 10;
    let mut exactness = None;

    while value.len() >= 2 && value.as_bytes()[0] == b'#' {
        match value.as_bytes()[1].to_ascii_lowercase() {
            b'b' => radix = 2,
            b'o' => radix = 8,
            b'd' => radix = 10,
            b'x' => radix = 16,
            b'e' => exactness = Some(true),
            b'i' => exactness = Some(false),
            _ => break,
        }
        value = &value[2..];
    }

    (radix, exactness, value)
}

fn is_number(value: &str) -> bool {
    let (radix, _, body) = strip_number_prefixes(value);

    if body.is_empty() {
        return false;
    }

    if is_special_real(body) {
        return true;
    }

    if body.ends_with('i') || body.ends_with('I') {
        let body = &body[..body.len() - 1];
        if body.is_empty() {
            return false;
        }

        let (real, imaginary) = split_complex(body).unwrap_or(("", body));
        let real_ok = real.is_empty() || is_real(real, radix);
        let imaginary_ok = matches!(imaginary, "+" | "-") || is_real(imaginary, radix);

        return real_ok && imaginary_ok;
    }

    is_real(body, radix)
}

fn split_complex(body: &str) -> Option<(&str, &str)> {
    let bytes = body.as_bytes();

    for index in (1..bytes.len()).rev() {
        if (bytes[index] == b'+' || bytes[index] == b'-')
            && !matches!(bytes[index - 1], b'e' | b'E')
        {
            return Some((&body[..index], &body[index..]));
        }
    }

    None
}

fn is_special_real(value: &str) -> bool {
    matches!(value, "+inf.0" | "-inf.0" | "+nan.0" | "-nan.0")
}

fn is_real(value: &str, radix: u32) -> bool {
    if is_special_real(value) {
        return true;
    }

    if value.is_empty() {
        return false;
    }

    if let Some((numerator, denominator)) = value.split_once('/') {
        if numerator.contains('/') || denominator.contains('/') {
            return false;
        }

        return is_radix_integer(numerator, radix)
            && is_radix_integer(denominator, radix)
            && !is_zero_digits(denominator, radix);
    }

    if radix == 10 {
        is_decimal_real(value)
    } else {
        is_radix_integer(value, radix)
    }
}

fn is_decimal_real(value: &str) -> bool {
    let value = strip_sign(value);
    if value.is_empty() {
        return false;
    }

    let mut exponent_split = None;
    for (index, c) in value.char_indices() {
        if c == 'e' || c == 'E' {
            exponent_split = Some((&value[..index], &value[index + 1..]));
            break;
        }
    }

    if let Some((mantissa, exponent)) = exponent_split {
        if exponent.contains('e') || exponent.contains('E') {
            return false;
        }
        if !is_signed_digits(exponent, 10) {
            return false;
        }
        return is_decimal_mantissa(mantissa);
    }

    is_decimal_mantissa(value)
}

fn is_decimal_mantissa(value: &str) -> bool {
    if value.is_empty() {
        return false;
    }

    let mut saw_dot = false;
    let mut digits = 0;

    for c in value.chars() {
        match c {
            '.' => {
                if saw_dot {
                    return false;
                }
                saw_dot = true;
            }
            '0'..='9' => digits += 1,
            _ => return false,
        }
    }

    digits > 0
}

fn is_signed_digits(value: &str, radix: u32) -> bool {
    let value = strip_sign(value);
    !value.is_empty() && value.chars().all(|c| c.to_digit(radix).is_some())
}

fn is_radix_integer(value: &str, radix: u32) -> bool {
    is_signed_digits(value, radix)
}

fn is_zero_digits(value: &str, radix: u32) -> bool {
    let digits = strip_sign(value);

    !digits.is_empty()
        && digits
            .chars()
            .all(|c| c.to_digit(radix) == Some(0))
}

fn parse_i128_radix(value: &str, radix: u32) -> Option<i128> {
    let (negative, digits) = if let Some(digits) = value.strip_prefix('+') {
        (false, digits)
    } else if let Some(digits) = value.strip_prefix('-') {
        (true, digits)
    } else {
        (false, value)
    };

    if digits.is_empty() {
        return None;
    }

    let magnitude = i128::from_str_radix(digits, radix).ok()?;
    Some(if negative { -magnitude } else { magnitude })
}

fn is_integer(value: &str) -> bool {
    let (radix, exactness, body) = strip_number_prefixes(value);

    if body.is_empty() || body.contains('i') || body.contains('I') {
        return false;
    }

    if let Some((numerator, denominator)) = body.split_once('/') {
        if numerator.contains('/') || denominator.contains('/') || exactness == Some(false) {
            return false;
        }

        let numerator = match parse_i128_radix(numerator, radix) {
            Some(number) => number,
            None => return false,
        };
        let denominator = match parse_i128_radix(denominator, radix) {
            Some(number) => number,
            None => return false,
        };

        return denominator != 0 && numerator % denominator == 0;
    }

    if exactness == Some(false) {
        return false;
    }

    if radix != 10 {
        return is_radix_integer(body, radix);
    }

    if is_radix_integer(body, 10) {
        return true;
    }

    if exactness == Some(true) && is_decimal_real(body) {
        if let Ok(number) = body.parse::<f64>() {
            return number.is_finite() && number.fract() == 0.0;
        }
    }

    false
}
