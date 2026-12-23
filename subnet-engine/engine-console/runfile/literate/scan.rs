//! One job: dependency scanning over the chunks — what waits on what, and what
//! a reader must be told about.
//!
//! Scanning reads names and depends: lines and runs nothing. That is the whole
//! discipline (the README: the graph is scanned without executing anything),
//! and it is why a chunk that would need a language to run is still safe to
//! list here.
//!
//! Scanning answers two questions. The first is what is wrong with the graph:
//! a name two chunks share, a chunk that waits on itself, a dependency nothing
//! carries, a loop nobody can send in, a target this run may not write. Each
//! answer is a finding — data, never a printed line — and each one is said out
//! loud as it is found, because a finding that is only stored is a finding the
//! reader never meets.
//!
//! The second answer is the send order: a chunk is sent after every chunk it
//! depends on, so a chunk is never sent before the text it was written against.
//! That order is computed here and nowhere else; a loop has no order, so a
//! graph with a loop in it is refused the order instead of being given one
//! that happens to work today.
//!
//! Narration: one step line and one warn per finding. There is no wait: the
//! graph is in memory, so nothing in this file can block.

use std::fmt;

// The graph and target types this scan reads. They are mirrored here so the
// scan stands on its own: a graph is chunks, edges and the document's name.

/// One chunk of a document: its name, the line its block opens on, the names
/// it depends on, and the place it is written into.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chunk {
    pub name: String,
    pub line: usize,
    pub depends: Vec<String>,
    pub into: String,
}

/// One declared edge of the graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub line: usize,
}

/// The whole chunk graph of one document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChunkGraph {
    pub file: Option<String>,
    pub chunks: Vec<Chunk>,
    pub edges: Vec<Edge>,
}

/// A chunk's target: a whole file, or a place inside a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    WholeFile { file: String },
    Place { file: String, place: String },
}

impl Target {
    fn parse(written: &str) -> Target {
        match written.split_once(" at ") {
            Some((file, place)) => Target::Place {
                file: file.to_string(),
                place: place.to_string(),
            },
            None => Target::WholeFile {
                file: written.to_string(),
            },
        }
    }
}

/// The error `raise_err` builds: who raised it, from which file, and what it
/// says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanError {
    pub who: String,
    pub file: String,
    pub message: String,
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ScanError {}

/// raise_err is how this file refuses: it names the raiser and the file, so a
/// reader of the error knows where to look.
pub fn raise_err(who: &str, file: &str, message: String) -> ScanError {
    ScanError {
        who: who.to_string(),
        file: file.to_string(),
        message,
    }
}

/// say-step is the one line a step prints.
pub fn say_step(title: &str, detail: &str) {
    eprintln!("step  {}: {}", title, detail);
}

/// say-warn is the one line a finding prints.
pub fn say_warn(what: &str, what_to_do: &str) {
    eprintln!("warn  {}: {}", what, what_to_do);
}

/// chunk-for is the chunk a name means, if any chunk carries it.
pub fn chunk_for<'a>(graph: &'a ChunkGraph, name: &str) -> Option<&'a Chunk> {
    graph.chunks.iter().find(|c| c.name == name)
}

/// chunk-names lists every chunk's name, in document order.
pub fn chunk_names(graph: &ChunkGraph) -> Vec<String> {
    graph.chunks.iter().map(|c| c.name.clone()).collect()
}

/// chunk-dependencies lists the names a chunk depends on.
pub fn chunk_dependencies(graph: &ChunkGraph, name: &str) -> Vec<String> {
    graph
        .chunks
        .iter()
        .filter(|c| c.name == name)
        .flat_map(|c| c.depends.iter().cloned())
        .collect()
}

/// target-of-chunk reads a chunk's into: place as a target, if it names one.
pub fn target_of_chunk(c: &Chunk) -> Option<Target> {
    if c.into.is_empty() {
        None
    } else {
        Some(Target::parse(&c.into))
    }
}

/// whole-file-target? says a target is a whole file, which this run may write.
pub fn whole_file_target(t: &Target) -> bool {
    matches!(t, Target::WholeFile { .. })
}

/// One thing a reader must know about the graph. `who` is the document it is
/// about, `line` is the 1-based line where the thing sits, `what` is wrong in
/// one sentence, and `what_to_do` is never empty — the shape
/// diagnostics/collect.rkt already uses, because a reader can act on it. This
/// struct is not that struct: adding a kind of finding to diagnostics/ is a
/// change in that area, and this one is reported rather than made from here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanFinding {
    pub who: String,
    pub line: usize,
    pub what: String,
    pub what_to_do: String,
}

impl ScanFinding {
    pub fn new(
        who: impl Into<String>,
        line: usize,
        what: impl Into<String>,
        what_to_do: impl Into<String>,
    ) -> ScanFinding {
        ScanFinding {
            who: who.into(),
            line,
            what: what.into(),
            what_to_do: what_to_do.into(),
        }
    }
}

/// scan-chunks reads the whole graph and returns every finding, in the order
/// they were looked for. The order is fixed so two runs over one document give
/// the same list, and each group is said out loud as it is found: a later group
/// that refuses must not take the earlier findings down with it.
pub fn scan_chunks(graph: &ChunkGraph) -> Vec<ScanFinding> {
    let who = graph
        .file
        .clone()
        .unwrap_or_else(|| "a document with no file name".to_string());
    say_step(
        "scanning the chunks",
        &format!(
            "{} chunk(s) and {} declared edge(s) in {}, read without running anything",
            graph.chunks.len(),
            graph.edges.len(),
            who
        ),
    );
    let mut found: Vec<ScanFinding> = Vec::new();
    note(&mut found, shared_name_findings(graph, &who));
    note(&mut found, self_findings(graph, &who));
    note(&mut found, unknown_findings(graph, &who));
    note(&mut found, loop_findings(graph, &who));
    note(&mut found, place_findings(graph, &who));
    found
}

/// note! says each finding out loud, then keeps it.
fn note(found: &mut Vec<ScanFinding>, more: Vec<ScanFinding>) {
    for f in &more {
        say_warn(&f.what, &f.what_to_do);
    }
    found.extend(more);
}

/// shared-name-findings: two chunks with one name. A send names a chunk by
/// name and by nothing else, so a repeated name leaves the run unable to say
/// which chunk it means.
pub fn shared_name_findings(graph: &ChunkGraph, who: &str) -> Vec<ScanFinding> {
    repeated_names(&graph.chunks)
        .into_iter()
        .map(|n| {
            ScanFinding::new(
                who,
                line_of(graph, &n),
                format!("two chunks are both named {}", n),
                "give each chunk its own name; a send names a chunk by name alone",
            )
        })
        .collect()
}

/// repeated-names lists a name more than once, each name once.
pub fn repeated_names(chunks: &[Chunk]) -> Vec<String> {
    let names: Vec<String> = chunks.iter().map(|c| c.name.clone()).collect();
    let mut repeated: Vec<String> = Vec::new();
    for n in &names {
        if names.iter().filter(|x| *x == n).count() > 1 && !repeated.contains(n) {
            repeated.push(n.clone());
        }
    }
    repeated
}

/// self-findings: a chunk that declares itself as a dependency.
pub fn self_findings(graph: &ChunkGraph, who: &str) -> Vec<ScanFinding> {
    chunk_names(graph)
        .into_iter()
        .filter(|n| chunk_dependencies(graph, n).contains(n))
        .map(|n| {
            ScanFinding::new(
                who,
                line_of(graph, &n),
                format!("the chunk {} depends on itself", n),
                "drop its own name from the depends: line; a chunk cannot wait on itself",
            )
        })
        .collect()
}

/// unknown-findings: a dependency no chunk carries. It is kept in the graph on
/// purpose (chunks.rkt), so that the report is here and not silently gone.
pub fn unknown_findings(graph: &ChunkGraph, who: &str) -> Vec<ScanFinding> {
    unknown_dependencies(graph)
        .into_iter()
        .map(|(chunk, name)| {
            ScanFinding::new(
                who,
                line_of(graph, &chunk),
                format!(
                    "the chunk {} depends on {}, and no chunk in this document carries that name",
                    chunk, name
                ),
                format!(
                    "write {} as a chunk: name in the document, or drop it from the depends: line of {}",
                    name, chunk
                ),
            )
        })
        .collect()
}

/// unknown-dependencies lists the (chunk, name) pairs that name nothing.
pub fn unknown_dependencies(graph: &ChunkGraph) -> Vec<(String, String)> {
    let mut unknown: Vec<(String, String)> = Vec::new();
    for c in &graph.chunks {
        for d in &c.depends {
            if chunk_for(graph, d).is_none() {
                unknown.push((c.name.clone(), d.clone()));
            }
        }
    }
    unknown
}

/// loop-findings: chunks that wait on each other, and the chunks that queue up
/// behind them. The two are named apart: one is a loop the reader must break,
/// the other is only waiting for the loop to be broken.
pub fn loop_findings(graph: &ChunkGraph, who: &str) -> Vec<ScanFinding> {
    let waiting = waiting_chunks(graph);
    let looping: Vec<String> = waiting
        .iter()
        .filter(|n| waits_on_waiting(graph, n, &waiting))
        .cloned()
        .collect();
    if looping.is_empty() {
        return Vec::new();
    }
    let queue: Vec<String> = waiting
        .iter()
        .filter(|n| !looping.contains(n))
        .cloned()
        .collect();
    vec![ScanFinding::new(
        who,
        line_of(graph, &looping[0]),
        format!(
            "the chunks {} wait on each other; no order sends them",
            looping_names(&looping)
        ),
        if queue.is_empty() {
            "remove one of the depends: lines so that each chunk waits only on chunks before it"
                .to_string()
        } else {
            format!(
                "remove one of the depends: lines among them; {} wait on them and cannot be sent first either",
                looping_names(&queue)
            )
        },
    )]
}

/// waits-on-waiting? says a name depends on another name that also cannot go.
pub fn waits_on_waiting(graph: &ChunkGraph, name: &str, waiting: &[String]) -> bool {
    chunk_dependencies(graph, name)
        .iter()
        .any(|d| waiting.contains(d))
}

/// looping-names writes a list of names as one phrase, so a message reads
/// "a, b and c" instead of "(a b c)".
pub fn looping_names(names: &[String]) -> String {
    names.join(", ")
}

/// place-findings: a target this run may not write into. It is a finding and
/// not a refusal, so one chunk with such a target does not stop the others
/// from being planned; the run loads that chunk in place and says so.
pub fn place_findings(graph: &ChunkGraph, who: &str) -> Vec<ScanFinding> {
    graph
        .chunks
        .iter()
        .filter(|c| place_not_writable(graph, c))
        .map(|c| {
            ScanFinding::new(
                who,
                c.line,
                format!(
                    "the chunk {} names {}, which this run does not write into",
                    c.name,
                    place_as_written(&c.into)
                ),
                "name the whole file after into: to have it sent; a place inside a file runfile did not write is not spliced yet",
            )
        })
        .collect()
}

/// place-not-writable? asks targets, which owns what a target may be.
pub fn place_not_writable(_graph: &ChunkGraph, c: &Chunk) -> bool {
    match target_of_chunk(c) {
        Some(t) => !whole_file_target(&t),
        None => false,
    }
}

/// place-as-written is the place without the path, for a finding about the
/// place alone.
pub fn place_as_written(written: &str) -> String {
    match written.split_once(" at ") {
        Some((_, place)) => place.to_string(),
        None => "the whole file".to_string(),
    }
}

/// chunk-send-order lists the chunk names in the order they may be sent: a
/// chunk comes after every chunk it depends on. A graph with a loop in it has
/// no such order, so this raises rather than returning one that only happens
/// to work today. scan-chunks says the same thing as a finding first.
pub fn chunk_send_order(graph: &ChunkGraph) -> Result<Vec<String>, ScanError> {
    let (placed, waiting) = placed_chunks(graph);
    if !waiting.is_empty() {
        return Err(raise_err(
            "scan",
            "scan.rkt",
            format!(
                "the chunks {} wait on each other, so there is no order to send them in; scan-chunks names them",
                looping_names(&waiting)
            ),
        ));
    }
    Ok(placed)
}

/// waiting-chunks lists the chunks that cannot be sent yet: after every chunk
/// that can go has gone, they are the ones left, and they are the loop.
pub fn waiting_chunks(graph: &ChunkGraph) -> Vec<String> {
    let (placed, waiting) = placed_chunks(graph);
    waiting
        .into_iter()
        .filter(|n| !placed.contains(n))
        .collect()
}

/// placed-chunks returns the names in the order they may be sent — a chunk
/// after every chunk it depends on, never before — and the names still waiting
/// when a whole round moves nothing. It is a fixpoint: each round places every
/// chunk whose dependencies have already gone. There is no recursion here, so
/// a long chain of chunks cannot cost a stack.
pub fn placed_chunks(graph: &ChunkGraph) -> (Vec<String>, Vec<String>) {
    let mut placed: Vec<String> = Vec::new();
    let mut left: Vec<String> = chunk_names(graph);
    loop {
        let moved: Vec<String> = left
            .iter()
            .filter(|n| ready_now(graph, &placed, n))
            .cloned()
            .collect();
        if moved.is_empty() {
            return (placed, left);
        }
        placed.extend(moved.iter().cloned());
        left.retain(|n| !moved.contains(n));
    }
}

/// ready-now? says every chunk this one depends on has already gone. A
/// dependency no chunk carries cannot be waited for: unknown-findings reports
/// it, and holding the whole graph for it would say the same thing twice.
pub fn ready_now(graph: &ChunkGraph, placed: &[String], name: &str) -> bool {
    chunk_dependencies(graph, name)
        .iter()
        .all(|d| chunk_for(graph, d).is_none() || placed.contains(d))
}

/// line-of is the line a chunk's block opens on, so a finding points at the
/// place in the document rather than at the chunk in general.
pub fn line_of(graph: &ChunkGraph, name: &str) -> usize {
    chunk_for(graph, name).map(|c| c.line).unwrap_or(0)
}
