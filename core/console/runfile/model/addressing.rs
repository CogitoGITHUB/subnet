//! One job: how a send names a node (contract step 9).
//!
//! The contract says it in one sentence:
//!
//! > "Address: names a node by kind and position — title, paragraph, code block,
//! >  chunk — computed, never authored; stable while the document is edited
//! >  elsewhere; readable by the owner and by an agent alike."
//!
//! So an address here is computed from a node's kind and position and nothing
//! else. There is no way to write one by hand, and a node that carries an
//! authored id has no address from this module. That last part is the open
//! contract question in the README: an authored id is a different thing, and
//! this module does not invent it.

use std::fmt;

/// A block node: a named block at a 1-based line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockNode {
    pub name: String,
    pub line: usize,
}

impl BlockNode {
    pub fn new(name: impl Into<String>, line: usize) -> Self {
        Self {
            name: name.into(),
            line,
        }
    }
}

/// An error node: an error of some kind at a 1-based line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorNode {
    pub kind: String,
    pub line: usize,
}

impl ErrorNode {
    pub fn new(kind: impl Into<String>, line: usize) -> Self {
        Self {
            kind: kind.into(),
            line,
        }
    }
}

/// A document node, as far as addressing knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Block(BlockNode),
    Error(ErrorNode),
    /// A node kind that this module does not know how to address.
    Unknown { line: usize },
}

impl Node {
    /// The 1-based line a node sits on.
    pub fn line(&self) -> usize {
        match self {
            Node::Block(block) => block.line,
            Node::Error(error) => error.line,
            Node::Unknown { line } => *line,
        }
    }
}

/// Why a node could not be addressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddressingError {
    /// The node is neither a block nor an error.
    NoAddress,
    /// More than one node sits on the same line.
    SharedLine { count: usize, line: usize },
}

impl fmt::Display for AddressingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AddressingError::NoAddress => {
                write!(
                    f,
                    "a node that is neither a block nor an error has no address"
                )
            }
            AddressingError::SharedLine { count, line } => {
                write!(f, "{count} nodes share line {line}; no single address")
            }
        }
    }
}

impl std::error::Error for AddressingError {}

/// Builds the address of one node: its kind, its name and its 1-based line.
/// Nothing else goes into it.
pub fn address_of(n: &Node) -> Result<String, AddressingError> {
    match n {
        Node::Block(block) => Ok(format!("{}:{}@{}", block.name, block.name, block.line)),
        Node::Error(error) => Ok(format!("error:{}@{}", error.kind, error.line)),
        // A node kind this address does not know is refused, not guessed.
        Node::Unknown { .. } => Err(AddressingError::NoAddress),
    }
}

/// Builds the address of the node on a 1-based line.
pub fn address_of_at(nodes: &[Node], line: usize) -> Result<Option<String>, AddressingError> {
    let found: Vec<&Node> = nodes.iter().filter(|n| n.line() == line).collect();
    match found.as_slice() {
        [] => Ok(None),
        [only] => address_of(only).map(Some),
        // Two nodes on one line is not something this module invents an address
        // for; it says so instead.
        many => Err(AddressingError::SharedLine {
            count: many.len(),
            line,
        }),
    }
}

/// Lists the address of every node, in tree order.
pub fn addresses(nodes: &[Node]) -> Result<Vec<String>, AddressingError> {
    nodes.iter().map(address_of).collect()
}
