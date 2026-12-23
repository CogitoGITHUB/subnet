//! One job: the calls the editor and the multiplexer make, and the answers they
//! get back - with the node addresses those answers carry.
//!
//! An address is a node's path from the root: the kind of every node above it,
//! then its own kind, each followed by its 1-based ordinal among the siblings of
//! that kind. A title first in a document is `title/1`; the second paragraph
//! inside it is `title/1/paragraph/2`. Ordinals are counted per kind, so a
//! paragraph added between two code blocks renumbers no code block.

use std::fmt::{self, Write};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

const ANSWERS_FORMAT: &str = "runfile-answers/1";

/// A block produced by the parser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockNode {
    pub name: String,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub children: Vec<Node>,
}

/// An error attached to the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorNode {
    pub kind: String,
    pub line: usize,
    pub what: Option<String>,
    pub what_to_do: Option<String>,
}

/// The two node kinds the model holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Block(BlockNode),
    Error(ErrorNode),
}

/// The parsed outline this surface answers for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    pub file: Option<String>,
    pub nodes: Vec<Node>,
}

impl Outline {
    pub fn new(file: Option<String>, nodes: Vec<Node>) -> Self {
        Self { file, nodes }
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn file(&self) -> Option<&str> {
        self.file.as_deref()
    }
}

/// One answer for a block node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeAnswer {
    pub address: String,
    pub kind: String,
    pub name: String,
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub children: usize,
}

/// One answer for an error node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerError {
    pub address: String,
    pub kind: String,
    pub line: usize,
    pub what: String,
    pub what_to_do: String,
}

/// An answer is either a node answer or an error answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Node(NodeAnswer),
    Error(AnswerError),
}

/// The whole answer for one document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answers {
    pub file: Option<String>,
    pub nodes: Vec<NodeAnswer>,
    pub errors: Vec<AnswerError>,
}

/// An error raised by the surface, or one from the filesystem or the frozen
/// answers text.
#[derive(Debug)]
pub enum SurfaceError {
    Raised {
        kind: String,
        file: String,
        message: String,
    },
    Io(io::Error),
    Parse(String),
}

impl fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SurfaceError::Raised {
                kind,
                file,
                message,
            } => write!(f, "{kind} error in {file}: {message}"),
            SurfaceError::Io(error) => write!(f, "I/O error: {error}"),
            SurfaceError::Parse(message) => write!(f, "answers document: {message}"),
        }
    }
}

impl std::error::Error for SurfaceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SurfaceError::Io(error) => Some(error as &(dyn std::error::Error + 'static)),
            _ => None,
        }
    }
}

impl From<io::Error> for SurfaceError {
    fn from(error: io::Error) -> Self {
        SurfaceError::Io(error)
    }
}

fn raise_err(kind: &str, file: &str, message: impl Into<String>) -> SurfaceError {
    SurfaceError::Raised {
        kind: kind.to_string(),
        file: file.to_string(),
        message: message.into(),
    }
}

/// `surface-answers` turns a parsed tree into the document the editor reads:
/// one answer per node, parents before children, and the errors the tree
/// carries.
pub fn surface_answers(o: &Outline) -> Result<Answers, SurfaceError> {
    let all = answer_siblings(o.nodes(), "")?;
    let mut nodes = Vec::new();
    let mut errors = Vec::new();
    for answer in all {
        match answer {
            Answer::Node(node) => nodes.push(node),
            Answer::Error(error) => errors.push(error),
        }
    }
    // The file the document describes is carried even when the tree did not
    // learn one: an answer that does not say which file it is about is an
    // answer about nothing.
    Ok(answers(
        Some(o.file().unwrap_or("").to_string()),
        nodes,
        errors,
    ))
}

/// `surface-document` is the whole answer as the frozen text.
pub fn surface_document(o: &Outline) -> Result<String, SurfaceError> {
    let a = surface_answers(o)?;
    Ok(answers_document(&a))
}

/// `surface-node-at` is the resolve-a-node-address call: given the document
/// text and an address, it answers the node that address names, or `None` when
/// the document holds no such node.
pub fn surface_node_at(
    document_text: &str,
    address: &str,
) -> Result<Option<Answer>, SurfaceError> {
    let a = read_answers(document_text)?;
    Ok(answers_at(&a, address))
}

/// `answer-siblings` answers every node on one level of the tree and, through
/// them, every node below. `parent_address` is the address of the level's
/// parent, `""` at the root.
pub fn answer_siblings(
    nodes: &[Node],
    parent_address: &str,
) -> Result<Vec<Answer>, SurfaceError> {
    let placed = placed_siblings(nodes, parent_address);
    let mut out = Vec::new();
    for placed_node in &placed {
        match placed_node.node {
            Node::Block(_) => out.push(Answer::Node(block_answer(placed_node))),
            Node::Error(_) => out.push(Answer::Error(fault_answer(placed_node)?)),
        }
    }
    for placed_node in &placed {
        if let Node::Block(block) = placed_node.node {
            out.extend(answer_siblings(&block.children, &placed_node.address)?);
        }
    }
    Ok(out)
}

/// A node together with the address it keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed<'a> {
    pub node: &'a Node,
    pub address: String,
}

/// `placed-siblings` gives every node on one level the address it keeps for as
/// long as its same-kind siblings above it do not move.
pub fn placed_siblings<'a>(nodes: &'a [Node], parent_address: &str) -> Vec<Placed<'a>> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::with_capacity(nodes.len());
    for node in nodes {
        let kind = kind_word(node);
        let ordinal = 1 + count_of_kind(&seen, kind);
        let address = join_address(parent_address, kind, ordinal);
        seen.push(kind.to_string());
        out.push(Placed { node, address });
    }
    out
}

/// `count-of-kind` answers how many nodes of one kind this level already
/// placed.
pub fn count_of_kind(seen: &[String], kind: &str) -> usize {
    seen.iter().filter(|seen_kind| seen_kind.as_str() == kind).count()
}

/// `kind-word` is the word that goes into an address for a node: a block names
/// itself, an error names what it found.
pub fn kind_word(node: &Node) -> &str {
    match node {
        Node::Block(block) => &block.name,
        Node::Error(error) => &error.kind,
    }
}

/// `join-address` adds one level to a path: the kind, then its ordinal.
pub fn join_address(parent_address: &str, kind: &str, ordinal: usize) -> String {
    format!("{parent_address}{kind}/{ordinal}")
}

/// `block-answer` builds one node answer.
pub fn block_answer(placed: &Placed<'_>) -> NodeAnswer {
    let block = match placed.node {
        Node::Block(block) => block,
        Node::Error(_) => unreachable!("block_answer is called only for block nodes"),
    };
    NodeAnswer {
        address: placed.address.clone(),
        kind: kind_word(placed.node).to_string(),
        name: block.name.clone(),
        line: block.line,
        start: block.start,
        end: block.end,
        children: block.children.len(),
    }
}

/// `fault-answer` builds one error answer. `what` and `what-to-do` must both be
/// filled: an error that cannot say what to do is not an error yet.
pub fn fault_answer(placed: &Placed<'_>) -> Result<AnswerError, SurfaceError> {
    let error = match placed.node {
        Node::Error(error) => error,
        Node::Block(_) => unreachable!("fault_answer is called only for error nodes"),
    };
    let what = error.what.as_deref();
    let what_to_do = error.what_to_do.as_deref();
    if what.map_or(true, str::is_empty) || what_to_do.map_or(true, str::is_empty) {
        return Err(raise_err(
            "surface",
            "surface.rs",
            format!(
                "the {} error on line {} carries what {} and what to do {}; an error that cannot say what to do is not an error yet - fill both where the tree is built, or the answer names a blank",
                error.kind,
                error.line,
                what.unwrap_or("#f"),
                what_to_do.unwrap_or("#f"),
            ),
        ));
    }
    Ok(AnswerError {
        address: placed.address.clone(),
        kind: error.kind.clone(),
        line: error.line,
        what: what.unwrap().to_string(),
        what_to_do: what_to_do.unwrap().to_string(),
    })
}

/// Build an answer for a block node.
pub fn answer(
    address: String,
    kind: String,
    name: String,
    line: usize,
    start: usize,
    end: usize,
    children: usize,
) -> NodeAnswer {
    NodeAnswer {
        address,
        kind,
        name,
        line,
        start,
        end,
        children,
    }
}

/// Build an answer for an error node.
pub fn answer_error(
    address: String,
    kind: String,
    line: usize,
    what: String,
    what_to_do: String,
) -> AnswerError {
    AnswerError {
        address,
        kind,
        line,
        what,
        what_to_do,
    }
}

/// Build the whole answer for one document.
pub fn answers(
    file: Option<String>,
    nodes: Vec<NodeAnswer>,
    errors: Vec<AnswerError>,
) -> Answers {
    Answers {
        file,
        nodes,
        errors,
    }
}

/// The file an answer is about, if it names one.
pub fn answers_file(a: &Answers) -> Option<&str> {
    a.file.as_deref()
}

/// Render an answer as the frozen text a host receives.
pub fn answers_document(a: &Answers) -> String {
    let mut out = String::new();
    out.push_str(ANSWERS_FORMAT);
    out.push('\n');
    if let Some(file) = &a.file {
        let _ = writeln!(out, "file\t{}", escape_field(file));
    }
    for node in &a.nodes {
        let _ = writeln!(
            out,
            "node\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            escape_field(&node.address),
            escape_field(&node.kind),
            escape_field(&node.name),
            node.line,
            node.start,
            node.end,
            node.children
        );
    }
    for error in &a.errors {
        let _ = writeln!(
            out,
            "error\t{}\t{}\t{}\t{}\t{}",
            escape_field(&error.address),
            escape_field(&error.kind),
            error.line,
            escape_field(&error.what),
            escape_field(&error.what_to_do)
        );
    }
    out
}

/// Read the frozen text back into an answer.
pub fn read_answers(text: &str) -> Result<Answers, SurfaceError> {
    let mut lines = text.lines();
    let header = lines
        .next()
        .ok_or_else(|| SurfaceError::Parse("empty answers document".to_string()))?;
    if header != ANSWERS_FORMAT {
        return Err(SurfaceError::Parse(format!(
            "unknown answers document header {header:?}"
        )));
    }

    let mut file = None;
    let mut nodes = Vec::new();
    let mut errors = Vec::new();

    for (offset, line) in lines.enumerate() {
        let line_number = offset + 2;
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[0] {
            "file" => {
                if fields.len() != 2 {
                    return Err(SurfaceError::Parse(format!(
                        "line {line_number}: a file record has {} fields, expected 2",
                        fields.len()
                    )));
                }
                file = Some(unescape_field(fields[1])?);
            }
            "node" => {
                if fields.len() != 8 {
                    return Err(SurfaceError::Parse(format!(
                        "line {line_number}: a node record has {} fields, expected 8",
                        fields.len()
                    )));
                }
                nodes.push(NodeAnswer {
                    address: unescape_field(fields[1])?,
                    kind: unescape_field(fields[2])?,
                    name: unescape_field(fields[3])?,
                    line: parse_usize(fields[4], line_number, "line")?,
                    start: parse_usize(fields[5], line_number, "start")?,
                    end: parse_usize(fields[6], line_number, "end")?,
                    children: parse_usize(fields[7], line_number, "children")?,
                });
            }
            "error" => {
                if fields.len() != 6 {
                    return Err(SurfaceError::Parse(format!(
                        "line {line_number}: an error record has {} fields, expected 6",
                        fields.len()
                    )));
                }
                errors.push(AnswerError {
                    address: unescape_field(fields[1])?,
                    kind: unescape_field(fields[2])?,
                    line: parse_usize(fields[3], line_number, "line")?,
                    what: unescape_field(fields[4])?,
                    what_to_do: unescape_field(fields[5])?,
                });
            }
            other => {
                return Err(SurfaceError::Parse(format!(
                    "line {line_number}: unknown record {other:?}"
                )));
            }
        }
    }

    Ok(Answers {
        file,
        nodes,
        errors,
    })
}

/// Resolve an address in an answer.
pub fn answers_at(a: &Answers, address: &str) -> Option<Answer> {
    if let Some(node) = a.nodes.iter().find(|node| node.address == address) {
        return Some(Answer::Node(node.clone()));
    }
    a.errors
        .iter()
        .find(|error| error.address == address)
        .cloned()
        .map(Answer::Error)
}

fn escape_field(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    for character in field.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_field(field: &str) -> Result<String, SurfaceError> {
    let mut out = String::with_capacity(field.len());
    let mut characters = field.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            out.push(character);
            continue;
        }
        match characters.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => {
                return Err(SurfaceError::Parse(format!(
                    "unknown escape sequence \\{other}"
                )));
            }
            None => {
                return Err(SurfaceError::Parse(
                    "trailing backslash in a field".to_string(),
                ));
            }
        }
    }
    Ok(out)
}

fn parse_usize(field: &str, line_number: usize, name: &str) -> Result<usize, SurfaceError> {
    field.parse::<usize>().map_err(|_| {
        SurfaceError::Parse(format!(
            "line {line_number}: {name} is not a non-negative integer: {field:?}"
        ))
    })
}

/// `write-surface-document` puts one answer where the editor's loader reads it.
/// The text goes to a `.new` file beside the target and is renamed over it in
/// one step, so a crash costs the new file and never the old one.
pub fn write_surface_document<P: AsRef<Path>>(
    target: P,
    a: &Answers,
) -> Result<(), SurfaceError> {
    let where_ = target_path(target);
    refuse_target(&where_, a)?;

    say_step(
        &format!(
            "writing the surface answer for {} -> {}",
            answers_file(a)
                .filter(|file| !file.is_empty())
                .unwrap_or("an unnamed document"),
            where_.display()
        ),
        "the editor's loader reads this file; the text goes to a .new file beside it and is renamed over it in one step",
    );

    let directory = where_
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_dir(directory)?;

    with_wait(
        &format!("writing the surface answer {}", where_.display()),
        "the disk may be slow, full or gone, so the answer is written beside its target and renamed over it in one step",
        || -> Result<(), SurfaceError> {
            let beside = beside_target(&where_);
            let text = answers_document(a);
            fs::write(&beside, text)?;
            fs::rename(&beside, &where_)?;
            Ok(())
        },
    )
}

/// `target-path` answers the path a caller named. A path written as a string
/// and a path written as a path are one file and must be one answer.
pub fn target_path<P: AsRef<Path>>(target: P) -> PathBuf {
    simplify_path(target.as_ref())
}

/// `refuse-target` is the door in front of every write of an answer.
pub fn refuse_target(where_: &Path, a: &Answers) -> Result<(), SurfaceError> {
    if where_.is_dir() {
        return Err(raise_err(
            "surface",
            "surface.rs",
            format!(
                "{} is a directory; name a file for the answer, because the editor's loader reads a file and not a directory",
                where_.display()
            ),
        ));
    }
    if let Some(about) = answers_file(a) {
        if !about.is_empty()
            && simplify_path(Path::new(about)) == simplify_path(where_)
        {
            return Err(raise_err(
                "surface",
                "surface.rs",
                format!(
                    "{} is the document the answer describes, and writing it there would cost the source; write the answer beside it under another name",
                    where_.display()
                ),
            ));
        }
    }
    Ok(())
}

/// `beside-target` is the only other path a write of an answer touches: it sits
/// beside the target and the rename leaves nothing behind.
pub fn beside_target(where_: &Path) -> PathBuf {
    let directory = where_
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut name = where_
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".new");
    directory.join(Path::new(&name))
}

fn simplify_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(std::path::MAIN_SEPARATOR_STR),
            Component::CurDir => {}
            Component::ParentDir => {
                let last_is_normal =
                    matches!(out.components().last(), Some(Component::Normal(_)));
                let last_is_root = matches!(
                    out.components().last(),
                    Some(Component::RootDir) | Some(Component::Prefix(_))
                );
                if last_is_normal {
                    out.pop();
                } else if !last_is_root {
                    out.push("..");
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

fn ensure_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

fn say_step(message: &str, why: &str) {
    eprintln!("{message}");
    eprintln!("  {why}");
}

fn with_wait<T, F>(message: &str, why: &str, work: F) -> T
where
    F: FnOnce() -> T,
{
    say_step(message, why);
    let result = work();
    eprintln!("{message}: done");
    result
}
