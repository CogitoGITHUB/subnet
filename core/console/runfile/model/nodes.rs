//! One job: what a node is; identity; blocks and error nodes only.
//!
//! There is no node kind for loose text (the README, rule b). Text outside a
//! block becomes a stray-text **error node** that keeps its span, so the
//! reader can find it and the text is never deleted.

/// A declaration: the keyword, its value, the line it is on and the byte it
/// starts at.
///
/// It is a tuple and not a struct because a declaration has exactly one shape,
/// decided here: keyword, value, line, offset.
///
/// The keyword is a symbol name, because the registered keyword names are
/// compared as names and never as quoted strings.
///
/// The value is the text itself, with the quotes taken off, so a value that
/// holds a quote is the value and not a quotation of the value.
pub type Declaration = (String, String, usize, usize);

/// Keyword of a declaration.
pub fn declaration_keyword(d: &Declaration) -> &str {
    &d.0
}

/// Value of a declaration, with the quotes off.
pub fn declaration_value(d: &Declaration) -> &str {
    &d.1
}

/// Line a declaration sits on.
pub fn declaration_line(d: &Declaration) -> usize {
    d.2
}

/// Byte offset a declaration starts at.
pub fn declaration_offset(d: &Declaration) -> usize {
    d.3
}

/// A block node: a name, where it is, how deep it sits, what it declares, and
/// what is inside it.
///
/// The end line is its own field and not guessed from the end offset, because
/// the frozen document shape carries both, and a reader that had to derive one
/// from the other would be reading a different shape.
///
/// The depth is how many blocks are open above it. It is the field that lets a
/// reader put a child under its parent without counting anything.
///
/// The fields are public and mutable through `&mut`, because the reader builds
/// the tree by filling it in: a block's children and declarations are known
/// only as the document is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockNode {
    pub name: String,
    pub line: usize,
    pub start: usize,
    pub end_line: usize,
    pub end: usize,
    pub depth: usize,
    pub declarations: Vec<Declaration>,
    pub children: Vec<Node>,
}

/// An error node: which error, where, and what the reader can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorNode {
    pub kind: String,
    pub line: usize,
    pub offset: usize,
    pub opener_line: Option<usize>,
    pub what: String,
    pub what_to_do: String,
}

/// A node of the parse tree.
///
/// The enum is closed: every value is either a block or an error, so the
/// dynamic type tests of the source become ordinary pattern matching and a
/// "not a node" state cannot be constructed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Block(BlockNode),
    Error(ErrorNode),
}

impl Node {
    /// Whether this node is a block.
    pub fn is_block(&self) -> bool {
        matches!(self, Node::Block(_))
    }

    /// Whether this node is an error.
    pub fn is_error(&self) -> bool {
        matches!(self, Node::Error(_))
    }
}

/// Line of every node, so a caller never asks a node what kind it is just to
/// find out where it is.
pub fn node_line(n: &Node) -> usize {
    match n {
        Node::Block(block) => block.line,
        Node::Error(error) => error.line,
    }
}

/// Byte span every node came from, which is what the renderer cuts text out
/// of.
pub fn node_span(n: &Node) -> (usize, usize) {
    match n {
        Node::Block(block) => (block.start, block.end),
        Node::Error(error) => (error.offset, error.offset),
    }
}

/// How deep every node sits. An error carries no depth of its own in the
/// document, so it answers the depth of the block it was found in, which is
/// the block it belongs to.
pub fn node_depth(n: &Node) -> usize {
    match n {
        Node::Block(block) => block.depth,
        Node::Error(_) => 0,
    }
}

/// Write one field the way the frozen document shape writes it: in double
/// quotes, with a double quote inside written twice (the README, "Quoting").
/// A field written this way reads back as the same text.
pub fn quote_field(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// Print one node back as a parse-tree-document, with the declarations that
/// were written inside it and everything nested under it, so the model can
/// hand a document on without inventing a second shape.
pub fn node_to_document(n: &Node, depth: usize) -> String {
    match n {
        Node::Block(block) => {
            let mut out = format!(
                "node block {} {} {} {} {} {}\n",
                block.name,
                block.line,
                block.start,
                block.end_line,
                block.end,
                depth
            );
            for declaration in &block.declarations {
                out.push_str(&declaration_to_document(declaration));
            }
            for child in &block.children {
                out.push_str(&node_to_document(child, depth + 1));
            }
            out
        }
        Node::Error(error) => format!(
            "error {} {} {} {} {} {}\n",
            error.kind,
            error.line,
            error.offset,
            error.opener_line.unwrap_or(0),
            quote_field(&error.what),
            quote_field(&error.what_to_do)
        ),
    }
}

/// Print one declaration back as a document line.
pub fn declaration_to_document(d: &Declaration) -> String {
    format!(
        "decl {} {} {} {}\n",
        declaration_keyword(d),
        quote_field(declaration_value(d)),
        declaration_line(d),
        declaration_offset(d)
    )
}
