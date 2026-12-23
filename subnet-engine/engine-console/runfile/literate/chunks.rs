//! One job: named chunks and their graph.
//!
//! A chunk is a code block that says its own name:
//!
//! ```text
//! code start
//! chunk: build-the-index
//! into: docs/example.run
//! depends: read-the-nodes
//! <the code itself, line for line>
//! code end
//! ```
//!
//! The three keyword lines at the top are the chunk's header and are not part
//! of the source it sends; everything after them is source, kept byte for byte.
//! A code block with no `chunk:` line is an ordinary code block and is left
//! alone: it is content, not work.
//!
//! Three frozen rules decide this file:
//!   - rule B: a declaration is a hint, never meaning. `chunk`, `into` and
//!     `depends` decide what a run sends, never what a reader reads.
//!   - rule D: a code block's body is opaque to the parser. Those bytes belong
//!     to this area, which is why the body is read here and nowhere else.
//!   - rule A: only an exact matching end line closes a block, so where the
//!     body ends is found by that same rule and never guessed.
//!
//! This is a self-contained Rust translation: the outline, dispatch,
//! narration and error objects the Racket file imported are represented by the
//! small std-only types and functions below.

use std::fmt;

/// A chunk: the name it declares, the code block it sits on, the source loaded
/// out of that block, the names it depends on, and the `into:` value as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub name: String,
    pub node: Node,
    pub source: String,
    pub depends: Vec<String>,
    pub into: Option<String>,
}

/// The graph: which document, which chunks, and every edge between them. An
/// edge is written `(from, to)` and is declared, not found: an edge to a name no
/// chunk carries stays in the graph so it can be reported rather than disappear
/// quietly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkGraph {
    pub file: Option<String>,
    pub chunks: Vec<Chunk>,
    pub edges: Vec<(String, String)>,
}

/// The header keywords this area reads, named once so that no second place
/// decides what a chunk header is.
const CHUNK_HEADER_KEYWORDS: &[&str] = &["chunk", "into", "depends"];

/// The block names the dispatcher treats as opaque. A chunk can only sit in an
/// opaque block.
const OPAQUE_BLOCK_NAMES: &[&str] = &["code"];

/// One node of a document outline. Non-block nodes exist too, so `block` keeps
/// the distinction the Racket predicates made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub line: usize,
    pub end: usize,
    pub block: bool,
}

/// The outline of one document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outline {
    pub file: Option<String>,
    pub nodes: Vec<Node>,
}

/// An error of the same shape the Racket `raise-err` call used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkError {
    pub kind: &'static str,
    pub file: &'static str,
    pub message: String,
}

impl fmt::Display for ChunkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.kind, self.file, self.message)
    }
}

impl std::error::Error for ChunkError {}

pub type Result<T> = std::result::Result<T, ChunkError>;

fn raise_err(kind: &'static str, file: &'static str, message: String) -> ChunkError {
    ChunkError {
        kind,
        file,
        message,
    }
}

fn say_step(step: &str, detail: &str) {
    eprintln!("{step}: {detail}");
}

fn say_note(what: &str, note: &str) {
    eprintln!("note: {what}: {note}");
}

fn say_warn(what: &str, warning: &str) {
    eprintln!("warning: {what}: {warning}");
}

/// The name-to-meaning door: whether a block name is opaque to the parser.
fn opaque(name: &str) -> bool {
    OPAQUE_BLOCK_NAMES
        .iter()
        .any(|candidate| *candidate == name)
}

/// `read-chunks` reads every chunk in a document. `page` is the source text the
/// document's line numbers index into, and nothing in it is run.
pub fn read_chunks(o: &Outline, page: &str) -> Result<Vec<Chunk>> {
    let blocks: Vec<&Node> = o.nodes.iter().filter(|node| opaque_block(node)).collect();

    say_step(
        "reading the chunks",
        &format!(
            "{} code block(s) in {}, read for a chunk name; nothing was run",
            blocks.len(),
            o.file
                .as_deref()
                .unwrap_or("a document with no file name")
        ),
    );

    let lines = page_lines(page);
    let mut chunks = Vec::new();

    for node in blocks {
        if let Some(chunk) = chunk_in_block(&lines, node)? {
            chunks.push(chunk);
        }
    }

    Ok(chunks)
}

/// `opaque-block?` says a node is a block the parser does not read inside.
fn opaque_block(node: &Node) -> bool {
    node.block && opaque(&node.name)
}

/// `chunk-in-block` reads one code block and answers the chunk it holds, or
/// `None` when the block names none. The source is joined back with the newline
/// that was cut on, so the text is the bytes the page holds (rule F).
fn chunk_in_block(lines: &[String], node: &Node) -> Result<Option<Chunk>> {
    let body_start = node.line + 1;
    let body_end = chunk_end_line(lines, node, body_start)?;
    let body = lines_between(lines, body_start, body_end - 1);
    let (header, source) = take_header(&body)?;

    let chunk_entry = header.iter().find(|(keyword, _)| keyword == "chunk");

    match chunk_entry {
        None => Ok(None),
        Some((_, name)) => Ok(Some(Chunk {
            name: chunk_name_of(name, node)?,
            node: node.clone(),
            source: source.join("\n"),
            depends: chunk_depends_of(&header),
            into: chunk_into_of(&header),
        })),
    }
}

/// `chunk-end-line` finds the line where the block opened on this node closes.
/// Rule A decides it: only an exact matching end line closes a block.
fn chunk_end_line(lines: &[String], node: &Node, body_start: usize) -> Result<usize> {
    let wanted = node.name.as_str();
    let start = body_start.saturating_sub(1);

    // The end line is the FIRST line that closes this block, so every line is
    // looked at and the first match is taken.
    let found = (start..lines.len())
        .find(|&i| {
            let line = &lines[i];
            end_line(line) && name_of(line) == wanted
        })
        .map(|i| i + 1);

    let found = match found {
        Some(line) => line,
        None => {
            return Err(raise_err(
                "chunks",
                "chunks.rkt",
                format!(
                    "the code block that starts on line {} has no matching \"{}\" end line; its body cannot be read",
                    node.line, wanted
                ),
            ))
        }
    };

    check_end_offset(lines, node, found);
    Ok(found)
}

/// `check-end-offset` compares the walk with what the tree already knows: a
/// node entry carries the end byte offset. When the two disagree the run says
/// so and keeps the walk's answer, because the frozen matching rule is the one
/// the parser followed too. A CR LF page is skipped: its bytes do not line up
/// with its lines, and a comparison that cannot be true must not be reported as
/// a failure.
fn check_end_offset(lines: &[String], node: &Node, line: usize) {
    if lines.iter().any(|l| l.contains('\r')) {
        say_note(
            &format!("the end of the block on line {line}"),
            "this page ends its lines with CR LF, so its bytes do not line up with its lines; the end comes from the rule alone",
        );
    } else {
        let Some(closing_line) = lines.get(line.saturating_sub(1)) else {
            return;
        };

        // The tree's end offset is the byte just past the LAST CHARACTER of
        // the end line, so the rule's offset must be the same thing and not the
        // start of the line.
        let walked = line_start_offset(lines, line) + closing_line.len();
        let known = node.end;

        if walked != known {
            say_warn(
                &format!("the block that ends on line {line}"),
                &format!(
                    "the tree ends it at byte {known} and the rule at byte {walked}; the source was cut by the rule, and the difference is the reader's to judge"
                ),
            );
        }
    }
}

/// `line-start-offset` counts the bytes before a 1-based line: every earlier
/// line plus the newline that ends it. Offsets are bytes, lines are UTF-8 text
/// (rule F).
fn line_start_offset(lines: &[String], line: usize) -> usize {
    lines
        .iter()
        .take(line.saturating_sub(1))
        .map(|l| l.len() + 1)
        .sum()
}

/// `page-lines` splits the page into its lines. Empty lines are kept and the CR
/// of a CR LF page stays on the line it belongs to, so a cut and a join give
/// back the same bytes (rule F).
fn page_lines(page: &str) -> Vec<String> {
    page.split('\n').map(str::to_owned).collect()
}

/// `lines-between` returns the 1-based lines `first_line` through
/// `last_line`, and never walks past the end of the page it was given.
fn lines_between(lines: &[String], first_line: usize, last_line: usize) -> Vec<String> {
    let start = first_line.saturating_sub(1);
    let end = last_line.saturating_sub(1);

    (start..end)
        .filter(|&i| i < lines.len())
        .map(|i| lines[i].clone())
        .collect()
}

/// `take-header` splits a body into its header and its source: the header is
/// the run of keyword lines at the very top, and the source is every line after
/// them, untouched. A keyword line that comes after a line of source is source,
/// because the header is the head of the block or it is nothing.
fn take_header(body: &[String]) -> Result<(Vec<(String, String)>, Vec<String>)> {
    let mut left = body;
    let mut header: Vec<(String, String)> = Vec::new();

    loop {
        let line = left.first().map(String::as_str).unwrap_or("");
        let keyword = header_keyword(line);

        if left.is_empty() || keyword.is_none() {
            header.reverse();
            return Ok((header, left.to_vec()));
        }

        let keyword = keyword.expect("checked above");

        if header.iter().any(|(name, _)| name == &keyword) {
            return Err(raise_err(
                "chunks",
                "chunks.rkt",
                format!("the chunk names {keyword} twice; a header says each thing once"),
            ));
        }

        header.push((keyword, header_value(line)));
        left = &left[1..];
    }
}

/// `string-index` finds the 0-based index of character `ch` in `s`, or `None`
/// if not found.
fn string_index(s: &str, ch: char) -> Option<usize> {
    s.chars().position(|c| c == ch)
}

/// The byte offset of a character index, used when slicing a UTF-8 string.
fn byte_index(s: &str, char_index: usize) -> usize {
    s.char_indices()
        .nth(char_index)
        .map(|(byte, _)| byte)
        .unwrap_or(s.len())
}

/// `header-keyword` reads the keyword of a header line, or `None` when the line
/// is not one of this area's declarations. The keyword ends at the first colon,
/// which is where rule B puts it, and it must be one this area registered.
fn header_keyword(line: &str) -> Option<String> {
    let colon = string_index(line, ':')?;
    let keyword = line[..byte_index(line, colon)].trim();

    if CHUNK_HEADER_KEYWORDS
        .iter()
        .any(|known| *known == keyword)
    {
        Some(keyword.to_owned())
    } else {
        None
    }
}

/// `header-value` is what follows the colon, with the space after it removed.
fn header_value(line: &str) -> String {
    let colon = string_index(line, ':').expect("a header line has a colon");
    let start = byte_index(line, colon + 1);
    line[start..].trim().to_owned()
}

/// `chunk-name-of` holds a chunk name to the one rule the package already has:
/// a literal name, so a name that may be typed on a phone and quoted in a
/// message is the same name everywhere.
fn chunk_name_of(value: &str, node: &Node) -> Result<String> {
    if !literal_name(value) {
        return Err(raise_err(
            "chunks",
            "chunks.rkt",
            format!(
                "the chunk on line {} is named \"{}\", which is not a name; a name is a lowercase word with dashes, such as build-the-index",
                node.line, value
            ),
        ));
    }

    Ok(value.to_owned())
}

/// The shape of a literal name: a lowercase word with dashes.
fn literal_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && value.split('-').all(|part| !part.is_empty())
        && value.chars().any(|c| c.is_ascii_lowercase())
}

/// `chunk-depends-of` reads the names a chunk declares it depends on. They are
/// separated by spaces and split with the one splitter the package has.
fn chunk_depends_of(header: &[(String, String)]) -> Vec<String> {
    header
        .iter()
        .find(|(keyword, _)| keyword == "depends")
        .map(|(_, value)| parse_tags(value))
        .unwrap_or_default()
}

/// The package's one word-list splitter.
fn parse_tags(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

/// `chunk-into-of` keeps the target as the document wrote it. Reading it is
/// another area's one job, and nothing here guesses what it means.
fn chunk_into_of(header: &[(String, String)]) -> Option<String> {
    header
        .iter()
        .find(|(keyword, _)| keyword == "into")
        .map(|(_, value)| value.clone())
}

/// `chunk-line` is the line the chunk's block opens on, so a message points at
/// the place in the document instead of at the chunk in general.
pub fn chunk_line(c: &Chunk) -> usize {
    c.node.line
}

/// `read-chunk-graph` reads the chunks and the edges between them.
pub fn read_chunk_graph(o: &Outline, page: &str) -> Result<ChunkGraph> {
    let chunks = read_chunks(o, page)?;
    let edges = chunk_edges(&chunks);

    Ok(ChunkGraph {
        file: o.file.clone(),
        chunks,
        edges,
    })
}

/// `chunk-edges` lists every declared edge, from the chunk that declared it to
/// the name it declared. Order is the order the chunks were read in.
fn chunk_edges(chunks: &[Chunk]) -> Vec<(String, String)> {
    let mut edges = Vec::new();

    for chunk in chunks {
        for dependency in &chunk.depends {
            edges.push((chunk.name.clone(), dependency.clone()));
        }
    }

    edges
}

/// `chunk-names` lists the names in reading order, which is the order the page
/// was written in. The order chunks are sent in is another area's job.
pub fn chunk_names(graph: &ChunkGraph) -> Vec<String> {
    graph.chunks.iter().map(|c| c.name.clone()).collect()
}

/// `chunk-for` finds one chunk by name, which is how a send says which chunk it
/// means. It answers `None` for a name nothing carries; it never guesses.
pub fn chunk_for<'a>(graph: &'a ChunkGraph, name: &str) -> Option<&'a Chunk> {
    graph.chunks.iter().find(|c| c.name == name)
}

/// `chunk-dependencies` lists the names one chunk declares, in the order it
/// declares them. A name no chunk carries is kept: an unknown dependency is
/// something to report, not something to drop here.
pub fn chunk_dependencies(graph: &ChunkGraph, name: &str) -> Vec<String> {
    chunk_for(graph, name)
        .map(|c| c.depends.clone())
        .unwrap_or_default()
}

/// True when a line is the closing line of a block, such as `code end`.
fn end_line(line: &str) -> bool {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut words = line.split_whitespace();

    matches!(
        (words.next(), words.next(), words.next()),
        (Some(_), Some("end"), None)
    )
}

/// The block name on an end line (`code` in `code end`).
fn name_of(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}
