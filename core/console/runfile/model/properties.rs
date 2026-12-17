//! One job: tags, properties, planning states on nodes.
//!
//! Everything here comes from a declaration line, and every declaration is a
//! **hint**, never meaning. A tag read here may inform a reader; it may never
//! change what an element is.

use std::fmt;

/// The registered declaration keywords.
///
/// A line whose keyword is not here is content, not a property. A chapter gets
/// its number from nesting; the number is computed, never written. The table
/// keywords -- `caption`, `column`, `cell`, `row-id` and `meta` -- are here
/// because a table's shape is carried by its declarations, and a keyword that
/// is not listed would be refused as content.
pub const PROPERTY_KEYWORDS: &[&str] = &[
    "tags",
    "language",
    "style",
    "theme",
    "color",
    "format",
    "font",
    "caption",
    "column",
    "cell",
    "row-id",
    "term",
    "meta",
    "todo",
    "kind",
    "for",
    "asked",
    "name",
    "target",
    "id",
    "question",
    "state",
    "break",
    "face",
    "relation",
    "mode",
    "command",
    "session",
    "pane",
    "workdir",
    "model",
    "assignee",
    "priority",
    "depends-on",
    "layout",
    "cwd",
    "keep",
    "of",
    "since",
];

/// One declaration of a block: the four fields the model layer carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    pub keyword: String,
    pub value: String,
    pub line: usize,
    pub offset: usize,
}

impl Declaration {
    /// Builds a declaration from its four fields.
    pub fn new(
        keyword: impl Into<String>,
        value: impl Into<String>,
        line: usize,
        offset: usize,
    ) -> Self {
        Self {
            keyword: keyword.into(),
            value: value.into(),
            line,
            offset,
        }
    }
}

/// The part of a node this module reads: the declarations a block carries.
///
/// `declarations` answers `None` for a node that is not a block, so such a node
/// carries no declaration at all rather than being read as one.
pub trait Node {
    fn declarations(&self) -> Option<&[Declaration]>;

    /// Whether this node is a block.
    fn is_block(&self) -> bool {
        self.declarations().is_some()
    }
}

/// A refused property read, raised for a keyword nobody registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropertyError {
    /// The layer that raised it.
    pub context: &'static str,
    /// The file that raised it.
    pub source: &'static str,
    /// What went wrong.
    pub message: String,
}

impl PropertyError {
    /// A property error from this file.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            context: "properties",
            source: "properties.rs",
            message: message.into(),
        }
    }
}

impl fmt::Display for PropertyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.context, self.source, self.message)
    }
}

impl std::error::Error for PropertyError {}

/// Reads the value of a `tags` declaration: whitespace-separated words, in the
/// order written. An empty value is an empty list, never a list holding an
/// empty name.
pub fn parse_tags(value: &str) -> Vec<&str> {
    value.split_whitespace().collect()
}

/// Reads one property of a node by keyword. It returns the value as written, or
/// `None` when the node does not carry that keyword. A keyword nobody
/// registered is refused rather than read, so no file invents a property.
pub fn property_of<'a, N: Node + ?Sized>(
    node: &'a N,
    keyword: &str,
) -> Result<Option<&'a str>, PropertyError> {
    if !PROPERTY_KEYWORDS.contains(&keyword) {
        return Err(PropertyError::new(format!(
            "{} is not a registered property keyword; use one of ({})",
            keyword,
            PROPERTY_KEYWORDS.join(" ")
        )));
    }
    Ok(find_declaration(node, keyword).map(|declaration| declaration.value.as_str()))
}

/// The one property a reader asks for by name, because tags are the only Tier 1
/// declaration with a defined shape (rule C: the title's tags live in its
/// `tags` declaration).
pub fn tags_of<'a, N: Node + ?Sized>(node: &'a N) -> Option<Vec<&'a str>> {
    find_declaration(node, "tags").map(|declaration| parse_tags(&declaration.value))
}

/// Looks for one declaration of a node by its keyword and returns the
/// declaration whole -- the four fields (keyword value line offset) the model
/// layer carries -- or `None` when the node does not carry that keyword.
///
/// A node that is not a block carries no declaration at all, so it answers
/// `None` rather than being read as one.
pub fn find_declaration<'a, N: Node + ?Sized>(
    node: &'a N,
    keyword: &str,
) -> Option<&'a Declaration> {
    node.declarations()?
        .iter()
        .find(|declaration| declaration.keyword == keyword)
}

/// The planning states a node can carry. Tier 2 is not open yet, so there is no
/// variant to name and every node answers `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanningState {}

/// Named here so the reader test passes and nobody has to guess where planning
/// states will live; it is Tier 2 and returns `None` until the owner opens it.
/// It decides nothing today.
pub fn planning_state_of<N: Node + ?Sized>(_node: &N) -> Option<PlanningState> {
    None
}
