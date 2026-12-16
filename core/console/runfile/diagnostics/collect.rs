//! One job: gather every finding a reader must be told, in tree order.
//!
//! A finding is data, never a printed line. It carries WHO (the file it is
//! about), WHERE (the 1-based line and the 1-based character column - the pair
//! the text area produces), WHAT (what is wrong, one sentence) and WHAT TO DO
//! (what the reader can do about it). What to do is never empty: an error that
//! cannot say what to do is not an error yet.
//!
//! This module prints nothing and never waits. Every finding is rendered by
//! the report layer; a collector that printed would be a second printer.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{OnceLock, RwLock};

// ---------------------------------------------------------------------------
// The document model
// ---------------------------------------------------------------------------

/// One declaration of a block: the keyword, its value, and where the
/// declaration sits (1-based line, 0-based byte offset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub keyword: String,
    pub value: String,
    pub line: usize,
    pub offset: usize,
}

/// One block: a named element with a place in the file, the declarations
/// written under its start line, and the nodes nested inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockNode {
    pub name: String,
    pub line: usize,
    pub start: usize,
    pub end_line: usize,
    pub declarations: Vec<Declaration>,
    pub children: Vec<Node>,
}

/// An error the parser recovered from, with the parser's own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorNode {
    pub kind: String,
    pub what: String,
    pub what_to_do: String,
    pub line: usize,
    pub offset: usize,
}

/// A node of a parsed document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Block(BlockNode),
    Error(ErrorNode),
}

/// A parsed document: the file it came from, when known, and its nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    pub file: Option<String>,
    pub nodes: Vec<Node>,
}

// ---------------------------------------------------------------------------
// Findings
// ---------------------------------------------------------------------------

/// One finding. `kind` says which check found it; `who`, `line` and `column`
/// say where in the file it is; `what` and `what_to_do` say what is wrong and
/// what the reader may do about it. A line of 0 or a column of 0 means the
/// position is not known - never that it is the first one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub kind: &'static str,
    pub who: String,
    pub line: usize,
    pub column: usize,
    pub what: String,
    pub what_to_do: String,
}

/// Builds one finding.
pub fn finding(
    kind: &'static str,
    who: &str,
    line: usize,
    column: usize,
    what: impl Into<String>,
    what_to_do: impl Into<String>,
) -> Finding {
    Finding {
        kind,
        who: who.to_string(),
        line,
        column,
        what: what.into(),
        what_to_do: what_to_do.into(),
    }
}

/// The kinds of finding, named so a caller may count or filter on them
/// without matching words inside a sentence.
pub const FINDING_KINDS: &[&str] = &[
    "unknown-element-name",
    "tag-names-nothing",
    "property-no-value",
    "link-no-target",
    "parser-recovery",
    "unknown-file-type",
    "block-not-in-type",
    "section-missing",
    "section-out-of-order",
    "rule-violated",
    "question-unverified",
    "duplicate-name",
    "contract-missing",
    "answer-orphan",
];

/// The keyword a link declaration carries. A link is not a property: a
/// property is a hint for a reader, and a link names a target.
const LINK_KEYWORD: &str = "link";

// ---------------------------------------------------------------------------
// Registered names, properties and literals
// ---------------------------------------------------------------------------

/// The declaration keywords the parser registers.
pub const PROPERTY_KEYWORDS: &[&str] = &[
    "name",
    "target",
    "kind",
    "tags",
    "for",
    "column",
    "row-id",
    "cell",
    "style",
    "language",
    "theme",
    "color",
    "format",
    "font",
];

/// The block names the table knows.
pub const ELEMENT_NAMES: &[&str] = &[
    "abstract",
    "chapter",
    "title",
    "claim",
    "evidence",
    "exercise",
    "space",
    "table",
    "row",
];

fn property_keyword(keyword: &str) -> bool {
    PROPERTY_KEYWORDS.contains(&keyword)
}

fn known_name(name: &str) -> bool {
    ELEMENT_NAMES.contains(&name)
}

fn element_names() -> &'static [&'static str] {
    ELEMENT_NAMES
}

/// Splits a tags declaration into its words.
fn parse_tags(value: &str) -> Vec<String> {
    value
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .collect()
}

/// A tag names the file it sits in, so it must be a plain name: letters and
/// dashes, nothing a phone keyboard cannot type or a search cannot match.
fn literal_name(word: &str) -> bool {
    !word.is_empty() && word.chars().all(|c| c.is_alphabetic() || c == '-')
}

/// Renders a list the way a reader expects it in a sentence: `(a b c)`.
fn list_text<T: std::fmt::Display>(items: &[T]) -> String {
    let mut out = String::from("(");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&item.to_string());
    }
    out.push(')');
    out
}

/// Removes repeated items, keeping the first occurrence of each.
fn remove_duplicates<T: PartialEq + Clone>(items: &[T]) -> Vec<T> {
    let mut out = Vec::new();
    for item in items {
        if !out.contains(item) {
            out.push(item.clone());
        }
    }
    out
}

/// Refuses input this file cannot read, rather than guessing.
fn raise_err(context: &str, file: &str, message: impl std::fmt::Display) -> ! {
    panic!("{}: {}: {}", context, file, message)
}

// ---------------------------------------------------------------------------
// File types and contracts
// ---------------------------------------------------------------------------

/// One contract: a deterministic rule, or a question only a person or an AI
/// can judge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contract {
    Rule {
        section: String,
        block: String,
        rule: String,
        argument: String,
    },
    Question {
        section: String,
        block: String,
        id: String,
        question: String,
    },
}

impl Contract {
    fn section(&self) -> &str {
        match self {
            Contract::Rule { section, .. } | Contract::Question { section, .. } => section,
        }
    }

    fn block(&self) -> &str {
        match self {
            Contract::Rule { block, .. } | Contract::Question { block, .. } => block,
        }
    }
}

/// One file type: the blocks it allows, the sections it requires, and the
/// contracts that hold for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileType {
    pub name: String,
    pub allowed_blocks: Vec<String>,
    pub required_sections: Vec<String>,
    pub contracts: Vec<Contract>,
}

static FILE_TYPES: OnceLock<RwLock<HashMap<String, FileType>>> = OnceLock::new();

fn file_type_registry() -> &'static RwLock<HashMap<String, FileType>> {
    FILE_TYPES.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Adds one file type to the process-wide table.
pub fn register_file_type(file_type: FileType) {
    file_type_registry()
        .write()
        .expect("file type table")
        .insert(file_type.name.clone(), file_type);
}

fn load_file_types() -> HashMap<String, FileType> {
    file_type_registry()
        .read()
        .expect("file type table")
        .clone()
}

fn file_type_named(name: &str) -> Option<FileType> {
    load_file_types().get(name).cloned()
}

fn required_sections_of(name: &str) -> Vec<String> {
    file_type_named(name)
        .map(|file_type| file_type.required_sections)
        .unwrap_or_default()
}

/// Makes the file types defined next to a page available: the first
/// `.runfile/types` directory found walking up from the page. Each `.type`
/// file is a few keyword lines (`name`, `block`, `section`, `contract`).
fn load_blocktypes_near(page: &str) {
    let Some(folder) = page_folder(page) else {
        return;
    };
    for at in folder.ancestors() {
        let dir = at.join(".runfile").join("types");
        if !dir.is_dir() {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .map(|extension| extension == "type")
                        .unwrap_or(false)
                })
                .collect();
            paths.sort();
            for path in paths {
                load_type_file(&path);
            }
        }
        return;
    }
}

fn load_type_file(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let mut file_type = FileType::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match key {
            "name" => file_type.name = rest.to_string(),
            "block" => file_type.allowed_blocks.push(rest.to_string()),
            "section" => file_type.required_sections.push(rest.to_string()),
            "contract" => {
                if let Some(contract) = parse_contract(rest) {
                    file_type.contracts.push(contract);
                }
            }
            _ => {}
        }
    }
    if !file_type.name.is_empty() {
        register_file_type(file_type);
    }
}

/// Reads one contract line: tab-separated fields, either
/// `rule <section> <block> <rule> <argument>` or
/// `question <section> <block> <id> <question>`.
fn parse_contract(text: &str) -> Option<Contract> {
    let parts: Vec<&str> = text.split('\t').collect();
    if parts.len() != 5 {
        return None;
    }
    let kind = parts[0];
    let section = parts[1];
    let block = parts[2];
    let field = parts[3];
    let detail = parts[4];
    match kind {
        "rule" => Some(Contract::Rule {
            section: section.to_string(),
            block: block.to_string(),
            rule: field.to_string(),
            argument: detail.to_string(),
        }),
        "question" => Some(Contract::Question {
            section: section.to_string(),
            block: block.to_string(),
            id: field.to_string(),
            question: detail.to_string(),
        }),
        _ => None,
    }
}

/// The contracts of one type: the contract files in `.runfile/<name>/` next
/// to the page, else the ones the registered type carries.
fn contracts_of(name: &str, folder: Option<&Path>) -> Vec<Contract> {
    if let Some(dir) = folder
        .map(|folder| folder.join(".runfile").join(name))
        .filter(|dir| dir.is_dir())
    {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .map(|extension| extension == "contract")
                        .unwrap_or(false)
                })
                .collect();
            paths.sort();
            let mut out = Vec::new();
            for path in paths {
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                for line in text.lines() {
                    let line = line.trim_end();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    if let Some(contract) = parse_contract(line) {
                        out.push(contract);
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }
    file_type_named(name)
        .map(|file_type| file_type.contracts)
        .unwrap_or_default()
}

fn type_names() -> Vec<String> {
    let mut names: Vec<String> = load_file_types().into_keys().collect();
    names.sort();
    names
}

// ---------------------------------------------------------------------------
// Collecting
// ---------------------------------------------------------------------------

/// Walks an outline and returns every finding in tree order: each recovered
/// parser error and each model problem where it sits. `page` is the source
/// text the document's offsets index into, or `None` when the caller holds
/// only the parse tree; without the page no column can be counted, and every
/// finding's column is 0, which the report prints as "unknown".
pub fn collect_findings(page: Option<&str>, o: &Outline) -> Vec<Finding> {
    if let Some(file) = &o.file {
        load_blocktypes_near(file);
    }
    let who = o
        .file
        .clone()
        .unwrap_or_else(|| "the document".to_string());
    let lines = page_lines(page);
    let lines = lines.as_deref();
    let targets = link_targets(&who, &o.nodes);
    let mut out = Vec::new();
    for n in &o.nodes {
        out.extend(walk_node(lines, &who, &targets, n));
    }
    out.extend(type_findings(lines, &who, &o.nodes));
    out.extend(duplicate_name_findings(&who, &o.nodes));
    out.extend(cross_file_duplicate_findings(&who));
    out.extend(structure_findings(&who, lines, &o.nodes));
    out.extend(table_findings(&who, &o.nodes));
    out
}

/// Checks the order and count rules that hold whatever the page type says.
fn structure_findings(who: &str, lines: Option<&[String]>, nodes: &[Node]) -> Vec<Finding> {
    let mut out = abstract_findings(who, nodes);
    out.extend(evidence_findings(who, nodes));
    out.extend(claim_findings(who, lines, nodes));
    out.extend(exercise_findings(who, nodes));
    out
}

fn block_named(n: &Node, name: &str) -> bool {
    matches!(n, Node::Block(block) if block.name == name)
}

/// Every block node under `n`, in tree order.
fn all_block_nodes(n: &Node) -> Vec<&BlockNode> {
    fn walk<'a>(n: &'a Node, out: &mut Vec<&'a BlockNode>) {
        if let Node::Block(block) = n {
            out.push(block);
            for child in &block.children {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(n, &mut out);
    out
}

fn all_block_nodes_in(nodes: &[Node]) -> Vec<&BlockNode> {
    let mut out = Vec::new();
    for n in nodes {
        out.extend(all_block_nodes(n));
    }
    out
}

/// One abstract, and it comes before the body.
fn abstract_findings(who: &str, nodes: &[Node]) -> Vec<Finding> {
    let every = all_block_nodes_in(nodes);
    let abstracts: Vec<&BlockNode> = every
        .iter()
        .copied()
        .filter(|n| n.name == "abstract")
        .collect();
    let first_chapter = every.iter().copied().find(|n| n.name == "chapter");
    let mut out = Vec::new();
    for a in abstracts.iter().skip(1) {
        out.push(finding(
            "rule-violated",
            who,
            a.line,
            0,
            "the page already has an abstract",
            "keep one abstract and remove this one",
        ));
    }
    if let Some(chapter) = first_chapter {
        for a in &abstracts {
            if a.line > chapter.line {
                out.push(finding(
                    "rule-violated",
                    who,
                    a.line,
                    0,
                    "the abstract comes after the body",
                    "move the abstract before the first chapter",
                ));
            }
        }
    }
    out
}

/// Evidence only inside a chapter that has a claim.
fn evidence_findings(who: &str, nodes: &[Node]) -> Vec<Finding> {
    let mut out = Vec::new();
    for node in nodes {
        let Node::Block(chapter) = node else {
            continue;
        };
        if chapter.name != "chapter" {
            continue;
        }
        let inside = all_block_nodes_in(&chapter.children);
        let has_claim = inside.iter().any(|n| n.name == "claim");
        if !has_claim {
            for n in inside.iter().filter(|n| n.name == "evidence") {
                out.push(finding(
                    "rule-violated",
                    who,
                    n.line,
                    0,
                    "the chapter has evidence but no claim",
                    "add the claim the evidence supports, or move the evidence",
                ));
            }
        }
    }
    for n in nodes {
        if let Node::Block(block) = n {
            out.extend(evidence_findings(who, &block.children));
        }
    }
    out
}

/// A claim needs support: an evidence block inside it, or an evidence sibling
/// that points at it with `for:` its name.
fn claim_findings(who: &str, lines: Option<&[String]>, nodes: &[Node]) -> Vec<Finding> {
    let mut out = Vec::new();
    for node in nodes {
        let Node::Block(claim) = node else {
            continue;
        };
        if claim.name != "claim" {
            continue;
        }
        let inside = all_block_nodes_in(&claim.children);
        let name = claim_name(lines, claim);
        let supported = inside.iter().any(|n| n.name == "evidence")
            || (!name.is_empty()
                && nodes.iter().any(|n| match n {
                    Node::Block(block) if block.name == "evidence" => {
                        pointed_name(block).as_deref() == Some(name.as_str())
                    }
                    _ => false,
                }));
        if !supported {
            out.push(finding(
                "rule-violated",
                who,
                claim.line,
                0,
                "the claim has no evidence",
                "add an evidence block inside it, or an evidence block with for: its name",
            ));
        }
    }
    for n in nodes {
        if let Node::Block(block) = n {
            out.extend(claim_findings(who, lines, &block.children));
        }
    }
    out
}

/// A claim's name is its name: declaration, else its first content line.
fn claim_name(lines: Option<&[String]>, n: &BlockNode) -> String {
    let declared = n
        .declarations
        .iter()
        .find(|declaration| declaration.keyword == "name")
        .map(|declaration| declaration.value.trim().to_string());
    if let Some(declared) = declared {
        return declared;
    }
    match lines {
        Some(lines) => block_content_lines(lines, n)
            .first()
            .map(|line| line.trim().to_string())
            .unwrap_or_default(),
        None => String::new(),
    }
}

/// The name an evidence block points at, through `for:` or `target:`.
fn pointed_name(n: &BlockNode) -> Option<String> {
    n.declarations
        .iter()
        .find(|declaration| declaration.keyword == "for" || declaration.keyword == "target")
        .map(|declaration| declaration.value.trim().to_string())
}

/// An exercise is followed by a space, room for hand work.
fn exercise_findings(who: &str, nodes: &[Node]) -> Vec<Finding> {
    let mut out = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        if !block_named(n, "exercise") {
            continue;
        }
        let followed_by_space = nodes
            .get(i + 1)
            .map(|next| block_named(next, "space"))
            .unwrap_or(false);
        if !followed_by_space {
            if let Node::Block(block) = n {
                out.push(finding(
                    "rule-violated",
                    who,
                    block.line,
                    0,
                    "the exercise is not followed by a space",
                    "add a space block after the exercise, for hand work",
                ));
            }
        }
    }
    for n in nodes {
        if let Node::Block(block) = n {
            out.extend(exercise_findings(who, &block.children));
        }
    }
    out
}

/// A table's rules: a row-id is unique in its table, and a cell of a required
/// column is there.
fn table_findings(who: &str, nodes: &[Node]) -> Vec<Finding> {
    let mut out = Vec::new();
    for n in nodes {
        match n {
            Node::Block(block) if block.name == "table" => {
                out.extend(one_table_findings(who, block));
            }
            Node::Block(block) => out.extend(table_findings(who, &block.children)),
            Node::Error(_) => {}
        }
    }
    out
}

fn decls_named(n: &BlockNode, key: &str) -> Vec<String> {
    n.declarations
        .iter()
        .filter(|declaration| declaration.keyword == key)
        .map(|declaration| declaration.value.clone())
        .collect()
}

/// One column of a table: its name, whether it is required, and its type.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Column {
    name: String,
    required: bool,
    kind: String,
}

fn table_columns(table: &BlockNode) -> Vec<Column> {
    decls_named(table, "column")
        .iter()
        .map(|column| {
            let parts: Vec<&str> = column.split_whitespace().collect();
            Column {
                name: parts.first().copied().unwrap_or("").to_string(),
                required: !parts.contains(&"optional"),
                kind: parts.get(1).copied().unwrap_or("text").to_string(),
            }
        })
        .collect()
}

/// A row whose row-id is `total` is computed: each number cell must be the
/// sum of that column in the other rows.
fn total_findings(who: &str, rows: &[&BlockNode], columns: &[Column]) -> Vec<Finding> {
    let total_rows: Vec<&BlockNode> = rows
        .iter()
        .copied()
        .filter(|row| decls_named(row, "row-id").iter().any(|id| id == "total"))
        .collect();
    let others: Vec<&BlockNode> = rows
        .iter()
        .copied()
        .filter(|row| !total_rows.iter().any(|total| std::ptr::eq(*total, *row)))
        .collect();

    fn cell_at(row: &BlockNode, i: usize) -> String {
        decls_named(row, "cell")
            .get(i)
            .cloned()
            .unwrap_or_default()
    }

    let column_sum = |i: usize| -> f64 {
        others.iter().fold(0.0, |sum, &row| {
            match cell_at(row, i).trim().parse::<f64>() {
                Ok(n) => sum + n,
                Err(_) => sum,
            }
        })
    };

    let mut out = Vec::new();
    for &tr in &total_rows {
        for (i, column) in columns.iter().enumerate() {
            if column.kind != "number" {
                continue;
            }
            let text = cell_at(tr, i).trim().to_string();
            let sum = column_sum(i);
            match text.parse::<f64>() {
                Err(_) => out.push(finding(
                    "rule-violated",
                    who,
                    tr.line,
                    0,
                    format!("the total cell of {} is not a number: {}", column.name, text),
                    "write the sum, or leave the cell away",
                )),
                Ok(n) => {
                    if (n - sum).abs() > 1e-6 {
                        out.push(finding(
                            "rule-violated",
                            who,
                            tr.line,
                            0,
                            format!("the total of {} is {} and the cell says {}", column.name, sum, n),
                            "make the total the sum of the column, or remove the row",
                        ));
                    }
                }
            }
        }
    }
    out
}

fn one_table_findings(who: &str, table: &BlockNode) -> Vec<Finding> {
    let columns = table_columns(table);
    let rows: Vec<&BlockNode> = table
        .children
        .iter()
        .filter_map(|n| match n {
            Node::Block(block) if block.name == "row" => Some(block),
            _ => None,
        })
        .collect();
    let ids: Vec<String> = rows
        .iter()
        .flat_map(|&row| decls_named(row, "row-id"))
        .collect();
    let dup_ids: Vec<String> = remove_duplicates(&ids)
        .into_iter()
        .filter(|id| ids.iter().filter(|x| *x == id).count() > 1)
        .collect();
    let mut out = Vec::new();
    for id in &dup_ids {
        let row = rows
            .iter()
            .copied()
            .find(|row| decls_named(*row, "row-id").iter().any(|x| x == id));
        if let Some(row) = row {
            out.push(finding(
                "rule-violated",
                who,
                row.line,
                0,
                format!("the row-id {} is used twice in one table", id),
                "give every row its own row-id",
            ));
        }
    }
    for &row in &rows {
        let cells = decls_named(row, "cell");
        for (i, column) in columns.iter().enumerate() {
            if !column.required {
                continue;
            }
            let value = cells.get(i).cloned().unwrap_or_default();
            if value.trim().is_empty() {
                out.push(finding(
                    "rule-violated",
                    who,
                    row.line,
                    0,
                    format!(
                        "the column {} is required and this row has no cell",
                        column.name
                    ),
                    "add the cell, or mark the column optional",
                ));
            }
        }
    }
    out.extend(total_findings(who, &rows, &columns));
    out
}

/// Reports a block whose `name:` is already used by an earlier block of the
/// same page. A block that carries a target is a link: the box it shows is a
/// copy, so its children are not counted.
fn duplicate_name_findings(who: &str, nodes: &[Node]) -> Vec<Finding> {
    fn visit(n: &Node, who: &str, seen: &mut HashMap<String, usize>, out: &mut Vec<Finding>) {
        let Node::Block(block) = n else {
            return;
        };
        let name = property_of(block, "name");
        let first_line = name.as_ref().and_then(|name| seen.get(name).copied());
        if let Some(name) = &name {
            if first_line.is_none() {
                seen.insert(name.clone(), block.line);
            }
        }
        if let Some(first_line) = first_line {
            out.push(finding(
                "duplicate-name",
                who,
                block.line,
                0,
                format!(
                    "the name {} is already used by the block at line {}",
                    name.as_deref().unwrap_or(""),
                    first_line
                ),
                "give this block its own name, a name is the link target and must be unique",
            ));
        }
        if property_of(block, "target").is_none() {
            for child in &block.children {
                visit(child, who, seen, out);
            }
        }
    }
    let mut seen = HashMap::new();
    let mut out = Vec::new();
    for n in nodes {
        visit(n, who, &mut seen, &mut out);
    }
    out
}

fn property_of(n: &BlockNode, key: &str) -> Option<String> {
    n.declarations
        .iter()
        .find(|declaration| declaration.keyword == key)
        .map(|declaration| declaration.value.clone())
}

/// Reports a name this page uses that another file of the same index uses
/// too. The index is `.runfile/index.db` above the page.
fn cross_file_duplicate_findings(who: &str) -> Vec<Finding> {
    if !Path::new(who).exists() {
        return Vec::new();
    }
    let path = complete_path(who);
    match nearest_index(&path) {
        Some(db) => index_duplicate_findings(&db, &path),
        None => Vec::new(),
    }
}

/// Makes a path absolute without resolving it.
fn complete_path(who: &str) -> PathBuf {
    let path = PathBuf::from(who);
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    }
}

/// Walks up from the page to the first `.runfile/index.db`.
fn nearest_index(path: &Path) -> Option<PathBuf> {
    let mut at = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/"));
    loop {
        let db = at.join(".runfile").join("index.db");
        if db.exists() {
            return Some(db);
        }
        let up = simplify_path(&at.join(".."));
        if up == at {
            return None;
        }
        at = up;
    }
}

/// Resolves `.` and `..` lexically.
fn simplify_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// One record of the index: a kind, a key, a source and its fields.
#[derive(Clone, Debug, PartialEq, Eq)]
struct IndexRecord {
    kind: String,
    key: String,
    #[allow(dead_code)]
    source: String,
    fields: Vec<(String, String)>,
}

/// Reads index.db: a line `R kind key source` opens a record and each
/// following `F field value` line adds a field to it.
fn index_records(db: &Path) -> Vec<IndexRecord> {
    let Ok(text) = std::fs::read_to_string(db) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut current: Option<IndexRecord> = None;
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() == 4 && parts[0] == "R" {
            if let Some(record) = current.take() {
                out.push(record);
            }
            current = Some(IndexRecord {
                kind: parts[1].to_string(),
                key: parts[2].to_string(),
                source: parts[3].to_string(),
                fields: Vec::new(),
            });
        } else if parts.len() == 3 && parts[0] == "F" {
            if let Some(record) = current.as_mut() {
                record
                    .fields
                    .push((parts[1].to_string(), parts[2].to_string()));
            }
        }
    }
    if let Some(record) = current {
        out.push(record);
    }
    out
}

/// Answers one field of a record, or `None`.
fn record_field<'a>(r: &'a IndexRecord, key: &str) -> Option<&'a str> {
    r.fields
        .iter()
        .find(|(field, _)| field == key)
        .map(|(_, value)| value.as_str())
}

/// The source part of an index place `source:line`.
fn place_source(place: &str) -> Option<&str> {
    let (source, line) = place.rsplit_once(':')?;
    if !line.is_empty() && line.bytes().all(|byte| byte.is_ascii_digit()) {
        Some(source)
    } else {
        None
    }
}

/// Says whether an index place `source:line` names this page.
fn place_is_page(place: &str, page: &str) -> bool {
    match place_source(place) {
        Some(source) => {
            let suffix = format!("/{}", source);
            source == page || page.ends_with(&suffix)
        }
        None => false,
    }
}

/// The line number at the end of a place, when there is one.
fn trailing_line_number(place: &str) -> Option<usize> {
    let (_, line) = place.rsplit_once(':')?;
    if !line.is_empty() && line.bytes().all(|byte| byte.is_ascii_digit()) {
        line.parse().ok()
    } else {
        None
    }
}

/// Turns every name-duplicate record that names this page into one finding,
/// at the line of this page's own use.
fn index_duplicate_findings(db: &Path, page: &Path) -> Vec<Finding> {
    let page_string = page.to_string_lossy().into_owned();
    let mut out = Vec::new();
    for record in index_records(db) {
        if record.kind != "name-duplicate" {
            continue;
        }
        let places_text = record_field(&record, "places").unwrap_or("");
        let places: Vec<&str> = places_text
            .split(", ")
            .filter(|place| !place.is_empty())
            .collect();
        let mine = places
            .iter()
            .copied()
            .find(|place| place_is_page(place, &page_string));
        let line = mine.and_then(|place| trailing_line_number(place)).unwrap_or(0);
        let others: Vec<&str> = places
            .iter()
            .copied()
            .filter(|place| Some(*place) != mine)
            .collect();
        out.push(finding(
            "duplicate-name",
            &page_string,
            line,
            0,
            format!(
                "the name {} is also used at {}",
                record.key,
                others.join(", ")
            ),
            "a name is the link target across the ecosystem; give one block another name",
        ));
    }
    out
}

/// Checks a page against the file type it declares with `kind:` on its first
/// block. A page with no `kind:` is not checked, so every old page stays valid.
fn type_findings(lines: Option<&[String]>, who: &str, nodes: &[Node]) -> Vec<Finding> {
    let top = nodes.iter().find_map(|n| match n {
        Node::Block(block) => Some(block),
        _ => None,
    });
    let Some(top) = top else {
        return Vec::new();
    };
    let Some(declared) = property_of(top, "kind") else {
        return Vec::new();
    };
    let type_name = declared.trim();
    match file_type_named(type_name) {
        None => vec![finding(
            "unknown-file-type",
            who,
            top.line,
            0,
            format!(
                "the kind {} is not a file type; the types are {}",
                type_name,
                list_text(&type_names())
            ),
            "write one of the types, or add a module for it to filetypes/types/",
        )],
        Some(found) => {
            let mut out = Vec::new();
            for n in nodes {
                out.extend(walk_type(lines, who, &found, n));
            }
            out.extend(section_findings(lines, who, &found, nodes));
            out.extend(contract_findings(lines, who, &found, nodes));
            out
        }
    }
}

/// Reports every block under `n` that the file type does not allow.
fn walk_type(lines: Option<&[String]>, who: &str, found: &FileType, n: &Node) -> Vec<Finding> {
    let Node::Block(block) = n else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !found
        .allowed_blocks
        .iter()
        .any(|allowed| allowed == &block.name)
    {
        out.push(finding(
            "block-not-in-type",
            who,
            block.line,
            column_at(lines, block.line, block.start),
            format!("a {} page may not use a {} block", found.name, block.name),
            format!(
                "use one of {}, or change the kind",
                list_text(&found.allowed_blocks)
            ),
        ));
    }
    for child in &block.children {
        out.extend(walk_type(lines, who, found, child));
    }
    out
}

/// Reads one node and then its children, so a reader meets the findings of a
/// block before the findings of what is inside it.
fn walk_node(lines: Option<&[String]>, who: &str, targets: &[String], n: &Node) -> Vec<Finding> {
    match n {
        Node::Error(error) => vec![recovered_finding(lines, who, error)],
        Node::Block(block) => {
            let mut out = walk_block(lines, who, targets, block);
            for child in &block.children {
                out.extend(walk_node(lines, who, targets, child));
            }
            out
        }
    }
}

/// Reads one block: first the name the table must know, then every
/// declaration written under its start line, in the order written.
fn walk_block(
    lines: Option<&[String]>,
    who: &str,
    targets: &[String],
    n: &BlockNode,
) -> Vec<Finding> {
    let line = n.line;
    let column = column_at(lines, line, n.start);
    let mut out = Vec::new();
    if !known_name(&n.name) {
        out.push(finding(
            "unknown-element-name",
            who,
            line,
            column,
            format!(
                "the block named {} is not a registered block name; the table knows {}",
                n.name,
                list_text(element_names())
            ),
            format!(
                "write one of {}, or ask for {} to be registered",
                list_text(element_names()),
                n.name
            ),
        ));
    }
    for declaration in &n.declarations {
        out.extend(walk_declaration(lines, who, targets, declaration));
    }
    out
}

/// Reads one declaration: keyword, value, line and byte offset, so a finding
/// can name where the declaration itself is. A keyword nobody registered is
/// refused, never read, so that no file may invent a property.
fn walk_declaration(
    lines: Option<&[String]>,
    who: &str,
    targets: &[String],
    d: &Declaration,
) -> Vec<Finding> {
    let column = column_at(lines, d.line, d.offset);
    if d.keyword == LINK_KEYWORD {
        walk_link(who, targets, &d.value, d.line, column)
    } else if property_keyword(&d.keyword) {
        walk_property(who, &d.keyword, &d.value, d.line, column)
    } else {
        raise_err(
            "collect",
            "collect.rs",
            format!(
                "{} is not a registered declaration keyword; use one of {}",
                d.keyword,
                list_text(PROPERTY_KEYWORDS)
            ),
        )
    }
}

/// Reads one property declaration. An empty value is a finding of its own:
/// the declaration is there and says nothing.
fn walk_property(
    who: &str,
    keyword: &str,
    value: &str,
    line: usize,
    column: usize,
) -> Vec<Finding> {
    if value.trim().is_empty() {
        vec![finding(
            "property-no-value",
            who,
            line,
            column,
            format!("the {} declaration has no value", keyword),
            format!("write a value after the colon, or take the {} line away", keyword),
        )]
    } else if keyword == "tags" {
        walk_tags(who, value, line, column)
    } else {
        Vec::new()
    }
}

/// Reads a tags declaration. A tag names the file it sits in, so the one way
/// a tag can name nothing is to stop being a name at all.
fn walk_tags(who: &str, value: &str, line: usize, column: usize) -> Vec<Finding> {
    let mut out = Vec::new();
    for word in parse_tags(value) {
        if !literal_name(&word) {
            out.push(finding(
                "tag-names-nothing",
                who,
                line,
                column,
                format!(
                    "the tag {} is not a name; a tag is letters and dashes",
                    word
                ),
                "write one tag per word, letters and dashes only",
            ));
        }
    }
    out
}

/// Reads a link declaration. A link carries one target: the file itself, or
/// a block inside it. A link naming neither is a finding, because a reader
/// who follows it arrives nowhere.
fn walk_link(who: &str, targets: &[String], value: &str, line: usize, column: usize) -> Vec<Finding> {
    let target = value.trim();
    if targets.iter().any(|known| known == target) {
        Vec::new()
    } else {
        vec![finding(
            "link-no-target",
            who,
            line,
            column,
            format!(
                "the link names {}, which is not in this document",
                named_target(target)
            ),
            format!(
                "point the link at the file or at a block of it; the document holds {}",
                list_text(targets)
            ),
        )]
    }
}

/// Says an empty target in words, so the sentence reads the same whether the
/// link names something or nothing.
fn named_target(target: &str) -> &str {
    if target.is_empty() {
        "<nothing>"
    } else {
        target
    }
}

/// Lists what a link may point at: every block name in the tree and the file
/// itself, as the document's file line wrote it.
fn link_targets(who: &str, nodes: &[Node]) -> Vec<String> {
    let mut out = block_names(nodes);
    out.push(who.to_string());
    out
}

/// Walks the tree and lists every block name, as the strings a link target is
/// written with.
fn block_names(nodes: &[Node]) -> Vec<String> {
    let mut out = Vec::new();
    for n in nodes {
        if let Node::Block(block) = n {
            out.push(block.name.clone());
            out.extend(block_names(&block.children));
        }
    }
    out
}

/// The finding a parser error node becomes, with the parser's own words.
fn recovered_finding(lines: Option<&[String]>, who: &str, n: &ErrorNode) -> Finding {
    finding(
        "parser-recovery",
        who,
        n.line,
        column_at(lines, n.line, n.offset),
        format!("the parser recovered from {}: {}", n.kind, n.what),
        n.what_to_do.clone(),
    )
}

// ---------------------------------------------------------------------------
// Lines and columns
// ---------------------------------------------------------------------------

/// Splits the page once, so every column is counted against the same lines.
/// With no page there is nothing to count against and every column stays 0.
fn page_lines(page: Option<&str>) -> Option<Vec<String>> {
    page.map(|text| text.split('\n').map(str::to_string).collect())
}

/// A byte offset becomes the 1-based character column on a known 1-based
/// line. Answers 0 when there is no page, no such line, or an offset lying
/// before that line - a column is counted or it is unknown, never guessed.
fn column_at(lines: Option<&[String]>, line: usize, offset: usize) -> usize {
    let Some(lines) = lines else {
        return 0;
    };
    if line < 1 || line > lines.len() {
        return 0;
    }
    let before = bytes_before_line(lines, line);
    1 + chars_before_byte(&lines[line - 1], offset.saturating_sub(before))
}

/// Counts the bytes of every line before the given one, each with its
/// newline, because an offset indexes bytes.
fn bytes_before_line(lines: &[String], line: usize) -> usize {
    let mut at = 0;
    for i in 1..line {
        at += bytes_of_line(&lines[i - 1]);
    }
    at
}

/// Counts one line and the newline after it.
fn bytes_of_line(line: &str) -> usize {
    1 + line.len()
}

/// Counts the characters held by the first `n` bytes of a line. Offsets are
/// bytes and columns are characters, so the two are counted apart here and
/// nowhere else.
fn chars_before_byte(line: &str, n: usize) -> usize {
    let mut bytes = 0;
    let mut chars = 0;
    for c in line.chars() {
        if bytes >= n {
            break;
        }
        bytes += c.len_utf8();
        chars += 1;
    }
    chars
}

// ---------------------------------------------------------------------------
// Page text
// ---------------------------------------------------------------------------

/// The text of the file a document names, or `None` when there is no such
/// file. A caller that holds only the document gives no page, so the section
/// titles are read from the file instead.
fn read_page_text(who: &str) -> Option<String> {
    if !Path::new(who).exists() {
        return None;
    }
    let bytes = std::fs::read(who).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Whether a line of text is a declaration: a registered keyword and a colon
/// at the start of the line.
fn declaration_text(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut at = 1;
    while at < bytes.len() && (bytes[at].is_ascii_lowercase() || bytes[at] == b'-') {
        at += 1;
    }
    if at >= bytes.len() || bytes[at] != b':' {
        return false;
    }
    property_keyword(&text[..at])
}

/// Reads the text of one title block from the page lines: the lines between
/// its start line and its end line, without declaration lines, joined by
/// spaces.
fn section_title_text(lines: &[String], t: &BlockNode) -> String {
    let start = t.line;
    let end = t.end_line;
    let body: &[String] = if start >= 1 && end > start && end <= lines.len() {
        &lines[start..end - 1]
    } else {
        &[]
    };
    let kept: Vec<&str> = body
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty() && !declaration_text(line))
        .collect();
    kept.join(" ").trim().to_string()
}

/// Lists the titles of the top-level sections of a page, in page order.
fn page_section_titles(lines: &[String], nodes: &[Node]) -> Vec<String> {
    let mut out = Vec::new();
    for n in nodes {
        let Node::Block(chapter) = n else {
            continue;
        };
        if chapter.name != "chapter" {
            continue;
        }
        let title = chapter.children.iter().find_map(|child| match child {
            Node::Block(block) if block.name == "title" => Some(block),
            _ => None,
        });
        out.push(match title {
            Some(title) => section_title_text(lines, title),
            None => String::new(),
        });
    }
    out
}

/// Checks the sections a file type requires. The type lists their titles in
/// order; the page must hold a top-level section with each title, in that
/// order. A missing section is one finding, and a wrong order is one finding.
/// Other sections may follow. When the page text cannot be read, nothing is
/// claimed.
fn section_findings(
    lines: Option<&[String]>,
    who: &str,
    found: &FileType,
    nodes: &[Node],
) -> Vec<Finding> {
    let wanted = required_sections_of(&found.name);
    let page_text: Option<Vec<String>> = match lines {
        Some(lines) => Some(lines.to_vec()),
        None => read_page_text(who).map(|text| text.split('\n').map(str::to_string).collect()),
    };
    let Some(tl) = page_text else {
        return Vec::new();
    };
    if wanted.is_empty() {
        return Vec::new();
    }
    let type_name = &found.name;
    let top = nodes.iter().find_map(|n| match n {
        Node::Block(block) => Some(block),
        _ => None,
    });
    let line = top.map(|block| block.line).unwrap_or(0);
    let have = page_section_titles(&tl, nodes);
    let missing: Vec<String> = wanted
        .iter()
        .filter(|title| !have.iter().any(|h| h == *title))
        .cloned()
        .collect();
    let present = remove_duplicates(
        &have
            .iter()
            .filter(|title| wanted.iter().any(|w| w == *title))
            .cloned()
            .collect::<Vec<_>>(),
    );
    let expected: Vec<String> = wanted
        .iter()
        .filter(|title| have.iter().any(|h| h == *title))
        .cloned()
        .collect();
    let mut out = Vec::new();
    for title in &missing {
        out.push(finding(
            "section-missing",
            who,
            line,
            0,
            format!("a {} page needs a chapter titled {}", type_name, title),
            format!(
                "add a chapter whose title is {}; a {} page holds the sections {}",
                title,
                type_name,
                list_text(&wanted)
            ),
        ));
    }
    if present != expected {
        out.push(finding(
            "section-out-of-order",
            who,
            line,
            0,
            format!(
                "the chapters of this {} page are not in the order the type requires",
                type_name
            ),
            format!("put the chapters in this order: {}", list_text(&wanted)),
        ));
    }
    out
}

/// The lines between a block's start line and its end line, leaving out the
/// lines of blocks nested inside it.
fn block_raw_lines(lines: &[String], n: &BlockNode) -> Vec<String> {
    let start = n.line;
    let end = n.end_line;
    let kids: Vec<(usize, usize)> = n
        .children
        .iter()
        .filter_map(|child| match child {
            Node::Block(block) => Some((block.line, block.end_line)),
            Node::Error(_) => None,
        })
        .collect();
    if start >= 1 && end > start && end <= lines.len() {
        lines[start..end - 1]
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let ln = start + 1 + i;
                !kids.iter().any(|&(from, to)| ln >= from && ln <= to)
            })
            .map(|(_, line)| line.clone())
            .collect()
    } else {
        Vec::new()
    }
}

/// The raw lines of a block without blank and declaration lines.
fn block_content_lines(lines: &[String], n: &BlockNode) -> Vec<String> {
    block_raw_lines(lines, n)
        .into_iter()
        .filter(|line| {
            let text = line.trim();
            !(text.is_empty() || declaration_text(text))
        })
        .collect()
}

/// Whether a block carries a declaration with the keyword `kw`.
fn block_declared(lines: &[String], n: &BlockNode, kw: &str) -> bool {
    let prefix = format!("{}:", kw);
    block_raw_lines(lines, n)
        .iter()
        .take_while(|line| declaration_text(line.trim()))
        .any(|line| line.trim().starts_with(&prefix))
}

/// Every block that is not a section, paired with the title of the section it
/// sits in, in page order; the title is "" for a block outside any section.
fn placed_blocks<'a>(
    lines: &[String],
    nodes: &'a [Node],
    sec: &str,
) -> Vec<(&'a BlockNode, String)> {
    let mut out = Vec::new();
    for n in nodes {
        let Node::Block(block) = n else {
            continue;
        };
        if block.name == "chapter" {
            let title = block.children.iter().find_map(|child| match child {
                Node::Block(child) if child.name == "title" => Some(section_title_text(lines, child)),
                _ => None,
            });
            let title = title.unwrap_or_default();
            out.extend(placed_blocks(lines, &block.children, &title));
        } else {
            out.push((block, sec.to_string()));
        }
    }
    out
}

/// Whether a contract names this block in this section; the section "*"
/// means any section.
fn contract_applies(c: &Contract, n: &BlockNode, sec: &str) -> bool {
    c.block() == n.name.as_str() && (c.section() == "*" || c.section() == sec)
}

/// A sentence saying how a block breaks a deterministic rule, or `None` when
/// the block keeps it.
fn rule_failure(lines: &[String], n: &BlockNode, name: &str, arg: &str) -> Option<String> {
    let text = block_content_lines(lines, n).join(" ");
    match name {
        "must-match" => {
            if !regexp_matches(arg, &text) {
                Some(format!("does not match {}", arg))
            } else {
                None
            }
        }
        "must-not-match" => {
            if regexp_matches(arg, &text) {
                Some(format!("must not match {}", arg))
            } else {
                None
            }
        }
        "needs-declaration" => {
            if !block_declared(lines, n, arg) {
                Some(format!("has no {}: declaration", arg))
            } else {
                None
            }
        }
        other => Some(format!("is governed by the unknown rule {}", other)),
    }
}

/// Names the place a contract speaks about.
fn where_text(sec: &str) -> String {
    if sec.is_empty() {
        "the page".to_string()
    } else {
        format!("the chapter {}", sec)
    }
}

/// Answers the findings of every contract that applies to one block. Rules
/// are checked always. Questions are semantic: the checker cannot answer
/// them, so they are reported as unverified, and only when asked.
fn check_placed(
    lines: &[String],
    who: &str,
    cs: &[Contract],
    ask: bool,
    n: &BlockNode,
    sec: &str,
) -> Vec<Finding> {
    let mut out = Vec::new();
    for c in cs {
        if !contract_applies(c, n, sec) {
            continue;
        }
        match c {
            Contract::Rule {
                block,
                rule,
                argument,
                ..
            } => {
                if let Some(bad) = rule_failure(lines, n, rule, argument) {
                    out.push(finding(
                        "rule-violated",
                        who,
                        n.line,
                        0,
                        format!("a {} block in {} {}", block, where_text(sec), bad),
                        format!(
                            "change the block so the rule {} {} holds; the checker never edits it",
                            rule, argument
                        ),
                    ));
                }
            }
            Contract::Question {
                block, question, ..
            } => {
                if ask {
                    out.push(finding(
                        "question-unverified",
                        who,
                        n.line,
                        0,
                        format!(
                            "a {} block in {} must answer: {} (the checker cannot verify this)",
                            block,
                            where_text(sec),
                            question
                        ),
                        "have a person or an AI judge the block against the question",
                    ));
                }
            }
        }
    }
    out
}

/// The folder a page sits in, or `None` when it has none.
fn page_folder(who: &str) -> Option<PathBuf> {
    complete_path(who).parent().map(Path::to_path_buf)
}

/// The id of an answer line `for: q<hex>`, when the line is one.
fn answer_question_id(line: &str) -> Option<&str> {
    let text = line.trim();
    let rest = text.strip_prefix("for:")?;
    let id = rest.trim();
    if id.is_empty() {
        return None;
    }
    let mut chars = id.chars();
    if chars.next()? != 'q' {
        return None;
    }
    if !id[1..]
        .chars()
        .all(|c| matches!(c, '0'..='9' | 'a'..='f'))
    {
        return None;
    }
    Some(id)
}

/// An answer that points at a question id with no contract file.
fn orphan_findings(tl: &[String], who: &str, cs: &[Contract]) -> Vec<Finding> {
    let ids: Vec<&str> = cs
        .iter()
        .filter_map(|c| match c {
            Contract::Question { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let mut out = Vec::new();
    for (i, line) in tl.iter().enumerate() {
        let Some(id) = answer_question_id(line) else {
            continue;
        };
        if ids.iter().any(|known| *known == id) {
            continue;
        }
        out.push(finding(
            "answer-orphan",
            who,
            i + 1,
            0,
            "an answer points at a question id with no contract file",
            "restore the contract file with that id, or delete the answer",
        ));
    }
    out
}

/// Checks the contracts of the page's file type against the page. A type
/// without contracts, or a page whose text cannot be read, gives no findings.
fn contract_findings(
    lines: Option<&[String]>,
    who: &str,
    found: &FileType,
    nodes: &[Node],
) -> Vec<Finding> {
    let name = &found.name;
    let cs = contracts_of(name, page_folder(who).as_deref());
    let tl: Option<Vec<String>> = match lines {
        Some(lines) => Some(lines.to_vec()),
        None => read_page_text(who).map(|text| text.split('\n').map(str::to_string).collect()),
    };
    let Some(tl) = tl else {
        return Vec::new();
    };
    if cs.is_empty() {
        return vec![finding(
            "contract-missing",
            who,
            1,
            0,
            format!("the {} type has no contract files", name),
            format!("add contract files in .runfile/{}/", name),
        )];
    }
    let ask = std::env::var("CONSOLE_QUESTIONS")
        .map(|value| value == "1")
        .unwrap_or(false);
    let mut out = Vec::new();
    for (block, section) in placed_blocks(&tl, nodes, "") {
        out.extend(check_placed(&tl, who, &cs, ask, block, &section));
    }
    out.extend(orphan_findings(&tl, who, &cs));
    out
}

// ---------------------------------------------------------------------------
// A small regular expression matcher
// ---------------------------------------------------------------------------

/// One atom of a pattern. The subset is what contract rules need: literals,
/// `.`, character classes, `*`, `+`, `?`, `^` and `$`.
#[derive(Clone, Debug)]
enum ReAtom {
    Char(char),
    Any,
    Class {
        ranges: Vec<(char, char)>,
        negated: bool,
    },
    Star(Box<ReAtom>),
    Plus(Box<ReAtom>),
    Opt(Box<ReAtom>),
    Start,
    End,
}

/// Parses a pattern into atoms.
fn parse_pattern(pattern: &str) -> Vec<ReAtom> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut atoms: Vec<ReAtom> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let atom = match c {
            '^' => {
                i += 1;
                ReAtom::Start
            }
            '$' => {
                i += 1;
                ReAtom::End
            }
            '.' => {
                i += 1;
                ReAtom::Any
            }
            '\\' => {
                i += 1;
                let escaped = if i < chars.len() { chars[i] } else { '\\' };
                i += 1;
                match escaped {
                    's' => ReAtom::Class {
                        ranges: vec![(' ', ' '), ('\t', '\t'), ('\n', '\n'), ('\r', '\r')],
                        negated: false,
                    },
                    'S' => ReAtom::Class {
                        ranges: vec![(' ', ' '), ('\t', '\t'), ('\n', '\n'), ('\r', '\r')],
                        negated: true,
                    },
                    'd' => ReAtom::Class {
                        ranges: vec![('0', '9')],
                        negated: false,
                    },
                    'w' => ReAtom::Class {
                        ranges: vec![('a', 'z'), ('A', 'Z'), ('0', '9'), ('_', '_')],
                        negated: false,
                    },
                    other => ReAtom::Char(other),
                }
            }
            '[' => {
                i += 1;
                let negated = i < chars.len() && chars[i] == '^';
                if negated {
                    i += 1;
                }
                let mut ranges = Vec::new();
                while i < chars.len() && chars[i] != ']' {
                    let mut first = chars[i];
                    if first == '\\' && i + 1 < chars.len() {
                        i += 1;
                        first = match chars[i] {
                            's' => ' ',
                            'd' => '0',
                            'w' => 'a',
                            other => other,
                        };
                    }
                    i += 1;
                    if i + 1 < chars.len() && chars[i] == '-' && chars[i + 1] != ']' {
                        let last = chars[i + 1];
                        ranges.push((first, last));
                        i += 2;
                    } else {
                        ranges.push((first, first));
                    }
                }
                if i < chars.len() {
                    i += 1;
                }
                ReAtom::Class { ranges, negated }
            }
            '*' | '+' | '?' => {
                i += 1;
                if let Some(previous) = atoms.pop() {
                    atoms.push(match c {
                        '*' => ReAtom::Star(Box::new(previous)),
                        '+' => ReAtom::Plus(Box::new(previous)),
                        _ => ReAtom::Opt(Box::new(previous)),
                    });
                }
                continue;
            }
            other => {
                i += 1;
                ReAtom::Char(other)
            }
        };
        atoms.push(atom);
    }
    atoms
}

/// Whether the pattern matches anywhere in the text.
fn regexp_matches(pattern: &str, text: &str) -> bool {
    let atoms = parse_pattern(pattern);
    let chars: Vec<char> = text.chars().collect();
    (0..=chars.len()).any(|start| match_sequence(&atoms, &chars, start))
}

fn match_sequence(atoms: &[ReAtom], text: &[char], pos: usize) -> bool {
    let Some((first, rest)) = atoms.split_first() else {
        return true;
    };
    match first {
        ReAtom::Start => pos == 0 && match_sequence(rest, text, pos),
        ReAtom::End => pos == text.len() && match_sequence(rest, text, pos),
        ReAtom::Star(inner) => {
            let mut positions = vec![pos];
            let mut at = pos;
            while let Some(next) = match_one(inner, text, at) {
                if next == at {
                    break;
                }
                positions.push(next);
                at = next;
            }
            positions
                .into_iter()
                .rev()
                .any(|p| match_sequence(rest, text, p))
        }
        ReAtom::Plus(inner) => {
            let mut positions = Vec::new();
            let mut at = pos;
            while let Some(next) = match_one(inner, text, at) {
                if next == at {
                    break;
                }
                positions.push(next);
                at = next;
            }
            positions
                .into_iter()
                .rev()
                .any(|p| match_sequence(rest, text, p))
        }
        ReAtom::Opt(inner) => {
            match_sequence(rest, text, pos)
                || match_one(inner, text, pos)
                    .map(|p| match_sequence(rest, text, p))
                    .unwrap_or(false)
        }
        atom => match_one(atom, text, pos)
            .map(|p| match_sequence(rest, text, p))
            .unwrap_or(false),
    }
}

fn match_one(atom: &ReAtom, text: &[char], pos: usize) -> Option<usize> {
    match atom {
        ReAtom::Char(c) => (text.get(pos).copied() == Some(*c)).then_some(pos + 1),
        ReAtom::Any => (pos < text.len()).then_some(pos + 1),
        ReAtom::Class { ranges, negated } => {
            let c = *text.get(pos)?;
            let inside = ranges.iter().any(|&(from, to)| c >= from && c <= to);
            (inside != *negated).then_some(pos + 1)
        }
        ReAtom::Start => (pos == 0).then_some(pos),
        ReAtom::End => (pos == text.len()).then_some(pos),
        ReAtom::Star(_) | ReAtom::Plus(_) | ReAtom::Opt(_) => None,
    }
}
