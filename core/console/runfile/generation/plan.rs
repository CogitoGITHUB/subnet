//! One job: what would be written - the dry-run shape, built and said, and not
//! written.
//!
//! A plan is the whole act before any of it happens: one step per chunk, in the
//! order the chunks may be sent, each carrying the text that would go to disk,
//! the content hash that text is named by, and the decision the store already
//! made about it. Building it touches no file, so the same plan answers the
//! question "what would this run do?" and the question "what did this run do?".
//!
//! Two things are decided here and nowhere else:
//!   - the content hash of a chunk, which is the hash of its source, of every
//!     chunk hash it depends on, and of where it goes. A chunk that depends on
//!     another therefore changes when that other changes, which is what makes
//!     an unchanged hash worth trusting.
//!   - whether a chunk is sent or loaded. A chunk that names no target is
//!     loaded in place and written nowhere; a chunk whose target is a place
//!     inside a file runfile did not write is loaded in place today and
//!     reported by scan, because splicing into a file somebody else owns is
//!     the owner's open decision and not this file's.
//!
//! The skip sentence is NOT written here: a send step carries the decision that
//! `decide_skip` already spoke, so a skip is said once, in one place, whether
//! the run goes on to write or stops at the plan.
//!
//! Narration: the order is announced as a decision, each load is named, and
//! the plan is counted. Every send step speaks through the decision it carries,
//! which the skip journal already said. There is no wait in this file: it
//! builds a shape and writes nothing, so nothing in it can block.

use std::collections::HashSet;

// ---------------------------------------------------------------------------
// The shapes a plan is built from
// ---------------------------------------------------------------------------

/// A chunk of a literate document: its name, its source text, the chunks it
/// depends on, and where it goes, if anywhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub name: String,
    pub source: String,
    pub depends: Vec<String>,
    pub target: Option<Target>,
}

/// Where a chunk goes: the file it names, a word for that place, a label a
/// reader can act on, and whether the chunk is the whole file or a splice into
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub path: String,
    pub place_word: String,
    pub label: String,
    pub whole_file: bool,
}

/// The chunks of one document, in the order the document wrote them, and the
/// file they came from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChunkGraph {
    pub chunks: Vec<Chunk>,
    pub file: Option<String>,
}

/// What the store already decided about one chunk: the sentence to say about
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipDecision {
    /// Whether the step writes anything; a skip says false.
    pub sends: bool,
    /// The sentence to say about the decision.
    pub reason: String,
}

/// The store's memory of what was written before: for a chunk, the place and
/// the hash it would be written under, it answers whether the write can be
/// skipped.
pub trait Store {
    fn decide_skip(&self, name: &str, target_path: &str, hash: &str) -> SkipDecision;
}

// ---------------------------------------------------------------------------
// Reading the shapes
// ---------------------------------------------------------------------------

fn chunk_graph_chunks(graph: &ChunkGraph) -> &[Chunk] {
    &graph.chunks
}

fn chunk_graph_file(graph: &ChunkGraph) -> Option<&str> {
    graph.file.as_deref()
}

fn chunk_for<'a>(graph: &'a ChunkGraph, name: &str) -> &'a Chunk {
    graph
        .chunks
        .iter()
        .find(|chunk| chunk.name == name)
        .expect("the send order names a chunk the graph holds")
}

fn chunk_source(chunk: &Chunk) -> &str {
    &chunk.source
}

fn chunk_depends(chunk: &Chunk) -> &[String] {
    &chunk.depends
}

fn target_of_chunk(chunk: &Chunk) -> Option<&Target> {
    chunk.target.as_ref()
}

fn target_path(target: &Target) -> &str {
    &target.path
}

fn target_place_word(target: &Target) -> &str {
    &target.place_word
}

fn target_label(target: &Target) -> &str {
    &target.label
}

fn whole_file_target(target: &Target) -> bool {
    target.whole_file
}

fn decide_skip(store: &dyn Store, name: &str, target_path: &str, hash: &str) -> SkipDecision {
    store.decide_skip(name, target_path, hash)
}

fn skip_decision_reason(decision: &SkipDecision) -> &str {
    &decision.reason
}

/// Places every chunk after the chunks it depends on, keeping the document's
/// own order wherever the dependencies allow it. A cycle cannot be sent
/// safely, so the chunks still left keep the document's order and the caller
/// sees them all.
fn chunk_send_order(graph: &ChunkGraph) -> Vec<String> {
    let mut ordered = Vec::with_capacity(graph.chunks.len());
    let mut placed: HashSet<&str> = HashSet::new();
    let mut remaining: Vec<&Chunk> = graph.chunks.iter().collect();

    while !remaining.is_empty() {
        let before = ordered.len();
        let mut next = Vec::with_capacity(remaining.len());
        for chunk in remaining {
            if chunk
                .depends
                .iter()
                .all(|dependency| placed.contains(dependency.as_str()))
            {
                ordered.push(chunk.name.clone());
                placed.insert(chunk.name.as_str());
            } else {
                next.push(chunk);
            }
        }
        remaining = next;
        if ordered.len() == before {
            ordered.extend(remaining.iter().map(|chunk| chunk.name.clone()));
            break;
        }
    }

    ordered
}

// ---------------------------------------------------------------------------
// Narration
// ---------------------------------------------------------------------------

fn say_decide(decision: &str, explanation: &str) {
    println!("{decision}");
    println!("  {explanation}");
}

fn say_step(title: &str, text: &str) {
    println!("{title}:");
    println!("  {text}");
}

fn print_line(line: &str) {
    println!("{line}");
}

// ---------------------------------------------------------------------------
// Hashing
// ---------------------------------------------------------------------------

/// Turns the material a chunk's hash is made of into one short, stable name.
/// The pieces are separated before each is folded in, so that no two lists of
/// pieces can produce the same bytes by running together.
fn hash_together(parts: &[&str]) -> String {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    let mut hash = OFFSET;
    for part in parts {
        for byte in part.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(PRIME);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:016x}")
}

// ---------------------------------------------------------------------------
// The plan
// ---------------------------------------------------------------------------

/// One planned act: to send a chunk into a target, or to load a chunk in place.
///
/// `hash` is the content hash the step is named by; `text` is the exact string
/// that would go to disk, and it is `None` for a load because nothing is
/// written; `decision` is what the store said, and it is `None` for a load
/// because nothing was ever going to be written for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanStep {
    pub action: PlanAction,
    pub chunk_name: String,
    pub target_path: String,
    pub hash: String,
    pub text: Option<String>,
    pub decision: Option<SkipDecision>,
}

/// The two acts a plan step can be: writing a chunk into its target, or
/// loading it in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanAction {
    Send,
    Load,
}

/// Reads the graph and answers the whole run, without writing.
pub fn build_plan(graph: &ChunkGraph, store: &dyn Store) -> Vec<PlanStep> {
    let order = chunk_send_order(graph);
    if !order.is_empty() {
        say_decide(
            &format!("the order to send in: {}", names_as_one_phrase(&order)),
            "each chunk is sent after every chunk it depends on, so no chunk is sent against text that has not been sent yet",
        );
    }
    let steps = plan_steps_in_order(graph, store, &order, &[]);
    say_step(
        "the plan",
        &format!(
            "{} chunk(s) in {}: {} to send and {} to load in place; nothing is written until the plan is carried out",
            chunk_graph_chunks(graph).len(),
            chunk_graph_file(graph).unwrap_or("a document with no file name"),
            plan_sends(&steps),
            plan_loads(&steps)
        ),
    );
    steps
}

/// Walks the send order and builds each step. `hashes` is the (name, hash)
/// pairs placed so far, which is how a chunk's material reaches the chunks it
/// depends on: they are placed first, so their hashes are known by the time
/// they are needed. A dependency no chunk carries is material in its own
/// right - its name goes into the hash - so a document that fixes the missing
/// chunk changes this chunk's hash and this chunk is sent again.
fn plan_steps_in_order(
    graph: &ChunkGraph,
    store: &dyn Store,
    order: &[String],
    hashes: &[(String, String)],
) -> Vec<PlanStep> {
    let Some((name, rest)) = order.split_first() else {
        return Vec::new();
    };

    let chunk = chunk_for(graph, name);
    let target = target_of_chunk(chunk);
    let sends = target.is_some_and(|target| whole_file_target(target));
    let dependency = dependency_material(hashes, chunk_depends(chunk));
    let hash = hash_together(&[
        chunk_source(chunk),
        target.map_or("loads in place", |target| target_place_word(target)),
        target.map_or("", |target| target_path(target)),
        dependency.as_str(),
    ]);

    let step = if sends {
        let path = target.map_or("", |target| target_path(target));
        PlanStep {
            action: PlanAction::Send,
            chunk_name: name.clone(),
            target_path: path.to_string(),
            hash: hash.clone(),
            text: Some(written_text(chunk_source(chunk))),
            decision: Some(decide_skip(store, name, path, &hash)),
        }
    } else {
        PlanStep {
            action: PlanAction::Load,
            chunk_name: name.clone(),
            target_path: target.map_or("", |target| target_path(target)).to_string(),
            hash: hash.clone(),
            text: None,
            decision: None,
        }
    };

    if !sends {
        say_step(&format!("loading the chunk {name}"), &load_reason(target));
    }

    let mut placed = Vec::with_capacity(hashes.len() + 1);
    placed.push((name.clone(), hash));
    placed.extend_from_slice(hashes);

    let mut steps = vec![step];
    steps.extend(plan_steps_in_order(graph, store, rest, &placed));
    steps
}

/// What a chunk's dependencies contribute to its hash: each dependency's hash
/// when it has one, and its name when nothing carries it. The two are joined so
/// that neither can be mistaken for the other.
fn dependency_material(hashes: &[(String, String)], deps: &[String]) -> String {
    deps.iter()
        .map(
            |dependency| match hashes.iter().find(|(name, _)| name == dependency) {
                Some((_, hash)) => hash.to_owned(),
                None => format!("no chunk named {dependency}"),
            },
        )
        .collect::<Vec<_>>()
        .join(" ")
}

/// The exact string a target file would hold. The source is the body lines
/// joined without a final newline, because the newline that ends the last line
/// belongs to the file; adding it back is what makes a generated file end with
/// exactly one newline.
fn written_text(source: &str) -> String {
    let mut text = source.to_owned();
    text.push('\n');
    text
}

/// Says why a chunk is not written anywhere, in words a reader can act on. The
/// two reasons are different things: one is a decision the author wrote, the
/// other is a gap this program has not closed yet.
fn load_reason(target: Option<&Target>) -> String {
    match target {
        None => {
            "it names no into: line, so it loads in place and is written nowhere".to_owned()
        }
        Some(target) => format!(
            "its target names {}, which this run does not write into; the source stays in the document and the target is left as it is",
            target_label(target)
        ),
    }
}

/// Counts the steps that send a chunk into a target.
fn plan_sends(steps: &[PlanStep]) -> usize {
    steps
        .iter()
        .filter(|step| step.action == PlanAction::Send)
        .count()
}

/// Counts the other half of the steps: the chunks that load in place and are
/// written nowhere.
fn plan_loads(steps: &[PlanStep]) -> usize {
    steps
        .iter()
        .filter(|step| step.action == PlanAction::Load)
        .count()
}

/// One step as one line, for a dry run: what would happen, to which file,
/// under which hash, and what the store said. A skip shows the sentence
/// `decide_skip` spoke, so a dry run carries the same words a real run does.
fn plan_step_line(step: &PlanStep) -> String {
    let name = &step.chunk_name;
    let hash = &step.hash;
    match step.action {
        PlanAction::Load => {
            format!("load  {name}  hash {hash}  in place; nothing is written for it")
        }
        PlanAction::Send => format!(
            "send  {name}  →  {}  hash {hash}  {}",
            step.target_path,
            plan_step_reason(step)
        ),
    }
}

/// The reason a send step carries, and for a skip it is the sentence that
/// names the hash that matched.
pub fn plan_step_reason(step: &PlanStep) -> &str {
    match step.decision.as_ref() {
        Some(decision) => skip_decision_reason(decision),
        None => "",
    }
}

/// Prints the plan through the one printer in the package, one line per step
/// and one line of count. It is the dry run: it writes nothing.
pub fn print_plan(steps: &[PlanStep]) {
    for line in steps.iter().map(plan_step_line) {
        print_line(&line);
    }
    print_line(&format!(
        "{} plan step(s): {} to send, {} to load in place",
        steps.len(),
        plan_sends(steps),
        plan_loads(steps)
    ));
}

/// Writes a list of names as one phrase, so a message reads "a, b, c" instead
/// of "(a b c)".
fn names_as_one_phrase(names: &[String]) -> String {
    names.join(", ")
}
