//! One job: the tree built from parsed elements.
//!
//! It reads a parse-tree-document, the plain text the parser printed, and
//! builds the node tree. It reads only the frozen shape, so the parser and the
//! model cannot drift without one of them failing.
//!
//! Three things happen here and nowhere else: declarations are attached to the
//! block they were written in, children are put under the block they belong to,
//! and the tree prints back in the shape it came in.
//!
//! The depth field is what puts a child under its parent, so the reader counts
//! nothing: a node at depth 0 is a root, a node at depth 1 is a child of the
//! root above it, and so on.

use std::fmt;

/// The frozen header.
pub const DOCUMENT_HEADER: &str = "RUNFILE-DOCUMENT 1";

/// The nearest Rust equivalent of a symbol: the document's names are strings.
pub type Symbol = String;

/// An outline is the tree of a document: its shape version, the file it came
/// from, and its nodes in the order they were read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    pub version: u32,
    pub file: Option<String>,
    pub nodes: Vec<Node>,
}

impl Outline {
    pub fn new(version: u32, file: Option<String>, nodes: Vec<Node>) -> Self {
        Self {
            version,
            file,
            nodes,
        }
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }
}

/// A node is either a block or an error found while parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Block(BlockNode),
    Error(ErrorNode),
}

impl Node {
    pub fn as_block(&self) -> Option<&BlockNode> {
        match self {
            Node::Block(block) => Some(block),
            Node::Error(_) => None,
        }
    }

    pub fn as_error(&self) -> Option<&ErrorNode> {
        match self {
            Node::Error(error) => Some(error),
            Node::Block(_) => None,
        }
    }

    pub fn depth(&self) -> Option<usize> {
        match self {
            Node::Block(block) => Some(block.depth),
            Node::Error(_) => None,
        }
    }
}

/// A block node: its name, source span, depth, children, and declarations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockNode {
    pub name: Symbol,
    pub start_line: usize,
    pub start_offset: usize,
    pub end_line: usize,
    pub end_offset: usize,
    pub depth: usize,
    pub children: Vec<Node>,
    pub declarations: Vec<Declaration>,
}

impl BlockNode {
    pub fn new(
        name: Symbol,
        start_line: usize,
        start_offset: usize,
        end_line: usize,
        end_offset: usize,
        depth: usize,
        children: Vec<Node>,
        declarations: Vec<Declaration>,
    ) -> Self {
        Self {
            name,
            start_line,
            start_offset,
            end_line,
            end_offset,
            depth,
            children,
            declarations,
        }
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn children(&self) -> &[Node] {
        &self.children
    }

    pub fn declarations(&self) -> &[Declaration] {
        &self.declarations
    }
}

/// An error node found by the parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorNode {
    pub kind: String,
    pub line: usize,
    pub offset: usize,
    pub opener_line: Option<usize>,
    pub what: String,
    pub what_to_do: String,
}

/// A declaration attached to a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub keyword: Symbol,
    pub value: String,
    pub line: usize,
    pub offset: usize,
}

impl Declaration {
    pub fn new(keyword: Symbol, value: String, line: usize, offset: usize) -> Self {
        Self {
            keyword,
            value,
            line,
            offset,
        }
    }
}

/// The error raised when a document does not have the frozen shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineError {
    pub kind: &'static str,
    pub source: &'static str,
    pub message: String,
}

impl OutlineError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            kind: "outline",
            source: "outline.rs",
            message: message.into(),
        }
    }
}

impl fmt::Display for OutlineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}: {}: {}",
            self.kind, self.source, self.message
        )
    }
}

impl std::error::Error for OutlineError {}

/// `read_outline` parses a document text into an outline.
pub fn read_outline(text: &str) -> Result<Outline, OutlineError> {
    let lines: Vec<&str> = text.split('\n').collect();
    let start_lines = if !lines.is_empty() && lines[0] == DOCUMENT_HEADER {
        &lines[1..]
    } else {
        &lines[..]
    };

    let mut file_path = None;
    let mut open: Vec<usize> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    let mut current: Option<usize> = None;
    let mut ended = false;
    let mut arena: Vec<NodeData> = Vec::new();

    for &line in start_lines {
        if ended {
            break;
        }

        if line.is_empty() {
            continue;
        }

        if line == "end" {
            ended = true;
            continue;
        }

        let trimmed = line.trim();

        if trimmed.starts_with("file ") {
            let rest: String = line.chars().skip(5).collect();
            file_path = Some(unquote_field(rest.trim()));
        } else if trimmed.starts_with("node ") {
            let block = parse_node_line(trimmed)?;
            let depth = block.depth;
            let index = arena.len();
            arena.push(NodeData::Block(block));
            current = Some(index);
            open = keep_blocks_above(&open, &arena, depth);

            if let Some(&parent) = open.last() {
                add_child(&mut arena, parent, index);
            } else {
                roots.push(index);
            }

            open.push(index);
        } else if trimmed.starts_with("error ") {
            let error = parse_error_line(trimmed)?;
            let index = arena.len();
            arena.push(NodeData::Error(error));
            current = None;

            if let Some(&parent) = open.last() {
                add_child(&mut arena, parent, index);
            } else {
                roots.push(index);
            }
        } else if trimmed.starts_with("decl ") {
            let block = match current {
                Some(index) if matches!(arena[index], NodeData::Block(_)) => index,
                _ => {
                    return Err(OutlineError::new(format!(
                        "a declaration line follows no block: {line}"
                    )))
                }
            };

            let declaration = parse_declaration_line(trimmed)?;
            add_declaration(&mut arena, block, declaration);
        } else {
            return Err(OutlineError::new(format!(
                "the document holds a line this shape does not define: {line}"
            )));
        }
    }

    if !ended {
        return Err(OutlineError::new(
            "the document has no end line; it is truncated, so the tree is not whole",
        ));
    }

    let nodes = roots
        .into_iter()
        .map(|index| materialize(&arena, index))
        .collect();

    Ok(Outline::new(1, file_path, nodes))
}

/// `keep_blocks_above` answers the open blocks that sit higher than a depth, so
/// a block that closes at that depth no longer counts as open.
fn keep_blocks_above(open: &[usize], arena: &[NodeData], depth: usize) -> Vec<usize> {
    open.iter()
        .copied()
        .filter(|&index| match &arena[index] {
            NodeData::Block(block) => block.depth < depth,
            NodeData::Error(_) => false,
        })
        .collect()
}

/// `add_child` puts a node inside a block.
fn add_child(arena: &mut [NodeData], block: usize, child: usize) {
    if let NodeData::Block(block) = &mut arena[block] {
        block.children.push(child);
    }
}

/// `add_declaration` puts a declaration inside the block it was written in.
fn add_declaration(arena: &mut [NodeData], block: usize, declaration: Declaration) {
    if let NodeData::Block(block) = &mut arena[block] {
        block.declarations.push(declaration);
    }
}

/// `parse_node_line` reads
/// `node block <name> <startLine> <startOffset> <endLine> <endOffset> <depth>`.
fn parse_node_line(line: &str) -> Result<BlockData, OutlineError> {
    let fields = split_fields(line);

    if fields.len() < 8 {
        return Err(OutlineError::new(format!(
            "a node line is not its eight fields: {line}"
        )));
    }

    Ok(BlockData {
        name: fields[2].clone(),
        start_line: number_field(&fields, 3, line)?,
        start_offset: number_field(&fields, 4, line)?,
        end_line: number_field(&fields, 5, line)?,
        end_offset: number_field(&fields, 6, line)?,
        depth: number_field(&fields, 7, line)?,
        children: Vec::new(),
        declarations: Vec::new(),
    })
}

/// `parse_declaration_line` reads
/// `decl <keyword> <value> <line> <offset>`.
fn parse_declaration_line(line: &str) -> Result<Declaration, OutlineError> {
    let fields = split_fields(line);

    if fields.len() < 5 {
        return Err(OutlineError::new(format!(
            "a declaration line is not its five fields: {line}"
        )));
    }

    Ok(Declaration::new(
        fields[1].clone(),
        unquote_field(&fields[2]),
        number_field(&fields, 3, line)?,
        number_field(&fields, 4, line)?,
    ))
}

/// `parse_error_line` reads
/// `error <kind> <line> <offset> <openerLine> "<what>" "<whatToDo>"`.
fn parse_error_line(line: &str) -> Result<ErrorData, OutlineError> {
    let fields = split_fields(line);

    if fields.len() < 7 {
        return Err(OutlineError::new(format!(
            "an error line is not its seven fields: {line}"
        )));
    }

    let opener_line = number_field(&fields, 4, line)?;

    Ok(ErrorData {
        kind: fields[1].clone(),
        line: number_field(&fields, 2, line)?,
        offset: number_field(&fields, 3, line)?,
        opener_line: if opener_line == 0 {
            None
        } else {
            Some(opener_line)
        },
        what: unquote_field(&fields[5]),
        what_to_do: unquote_field(&fields[6]),
    })
}

fn number_field(fields: &[String], index: usize, line: &str) -> Result<usize, OutlineError> {
    fields[index].parse::<usize>().map_err(|_| {
        OutlineError::new(format!(
            "a number field is not a number: {}: {line}",
            fields[index]
        ))
    })
}

/// `split_fields` splits a document line into its fields. A field in double
/// quotes is one field and keeps the spaces inside it. A doubled quote inside a
/// quoted field is one quote in the value, and the closing quote is the one that
/// is not doubled.
fn split_fields(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut in_quote = false;
    let mut index = 0;

    while index < len {
        let character = chars[index];

        if in_quote && character == '"' && index + 1 < len && chars[index + 1] == '"' {
            // A doubled quote inside a quoted field is one quote in the value.
            field.push('"');
            index += 2;
        } else if in_quote && character == '"' {
            // The closing quote of a quoted field. The quotes stay, because
            // `unquote_field` is the one that takes them off.
            field.push('"');
            in_quote = false;
            index += 1;
        } else if !in_quote && character == '"' {
            // The opening quote of a quoted field.
            field.push('"');
            in_quote = true;
            index += 1;
        } else if !in_quote && character == ' ' {
            fields.push(std::mem::take(&mut field));
            index += 1;
        } else {
            field.push(character);
            index += 1;
        }
    }

    if !field.is_empty() {
        fields.push(field);
    }

    fields
}

/// `unquote_field` reads a quoted field: the quotes come off and a doubled quote
/// inside becomes one quote.
fn unquote_field(field: &str) -> String {
    let trimmed = field.trim();
    let inner = if trimmed.chars().count() >= 2
        && trimmed.starts_with('"')
        && trimmed.ends_with('"')
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };

    inner.replace("\"\"", "\"")
}

/// `outline_errors` lists the error nodes in the tree, in order.
pub fn outline_errors(outline: &Outline) -> Vec<&ErrorNode> {
    outline
        .nodes
        .iter()
        .filter_map(|node| match node {
            Node::Error(error) => Some(error),
            Node::Block(_) => None,
        })
        .collect()
}

/// `outline_document` prints the tree back as a parse-tree-document, so the
/// model never needs a second shape for the same thing.
pub fn outline_document(outline: &Outline) -> String {
    let mut document = String::new();

    document.push_str(DOCUMENT_HEADER);
    document.push('\n');
    document.push_str(&format!(
        "file \"{}\"\n",
        outline.file.as_deref().unwrap_or("")
    ));

    for node in &outline.nodes {
        document.push_str(&node_to_document(node, 0));
    }

    document.push_str("end\n");
    document
}

fn node_to_document(node: &Node, depth: usize) -> String {
    let indent = "  ".repeat(depth);

    match node {
        Node::Block(block) => {
            let mut document = String::new();
            document.push_str(&format!(
                "{indent}node block {} {} {} {} {} {}\n",
                block.name,
                block.start_line,
                block.start_offset,
                block.end_line,
                block.end_offset,
                block.depth
            ));

            for declaration in &block.declarations {
                document.push_str(&format!(
                    "{indent}  decl {} {} {} {}\n",
                    declaration.keyword,
                    quote_field(&declaration.value),
                    declaration.line,
                    declaration.offset
                ));
            }

            for child in &block.children {
                document.push_str(&node_to_document(child, depth + 1));
            }

            document
        }
        Node::Error(error) => format!(
            "{indent}error {} {} {} {} {} {}\n",
            error.kind,
            error.line,
            error.offset,
            error.opener_line.unwrap_or(0),
            quote_field(&error.what),
            quote_field(&error.what_to_do)
        ),
    }
}

fn quote_field(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

#[derive(Debug, Clone)]
enum NodeData {
    Block(BlockData),
    Error(ErrorData),
}

#[derive(Debug, Clone)]
struct BlockData {
    name: Symbol,
    start_line: usize,
    start_offset: usize,
    end_line: usize,
    end_offset: usize,
    depth: usize,
    children: Vec<usize>,
    declarations: Vec<Declaration>,
}

#[derive(Debug, Clone)]
struct ErrorData {
    kind: String,
    line: usize,
    offset: usize,
    opener_line: Option<usize>,
    what: String,
    what_to_do: String,
}

fn materialize(arena: &[NodeData], index: usize) -> Node {
    match &arena[index] {
        NodeData::Block(block) => Node::Block(BlockNode::new(
            block.name.clone(),
            block.start_line,
            block.start_offset,
            block.end_line,
            block.end_offset,
            block.depth,
            block
                .children
                .iter()
                .map(|&child| materialize(arena, child))
                .collect(),
            block.declarations.clone(),
        )),
        NodeData::Error(error) => Node::Error(ErrorNode {
            kind: error.kind.clone(),
            line: error.line,
            offset: error.offset,
            opener_line: error.opener_line,
            what: error.what.clone(),
            what_to_do: error.what_to_do.clone(),
        }),
    }
}
