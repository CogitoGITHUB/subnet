//! One job: the command table - one name, one function.
//!
//! A command reads the document it was given, says what it found, and hands
//! back the exit code a shell may trust. The table is closed: a name nobody
//! registered is refused here, so a command cannot be added by accident.
//!
//! The exit codes are three and each means exactly one thing:
//!
//! - [`EXIT_CLEAN`]: the command finished and there was nothing to report.
//! - [`EXIT_FINDINGS`]: the document holds something the command names - an
//!   error in the parse tree, or a finding in the chunk graph - and nothing was
//!   written.
//! - [`EXIT_REFUSED`]: the run was refused before it began: no document named,
//!   no document at that path, or a command name nobody registered. Nothing
//!   was written.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};

use crate::data::json;
use crate::data::run_text;
use crate::diagnostics::collect;
use crate::diagnostics::report;
use crate::generation::{plan, write};
use crate::literate::{chunks, scan, skip_journal, targets};
use crate::model::outline;
use crate::narration::narration::{say_note, say_step};
use crate::narration::print_console::print_line;
use crate::narration::wait_door::with_wait;

use super::mcp::mcp;

/// The exit code a command hands back when it found nothing wrong.
pub const EXIT_CLEAN: i32 = 0;

/// The exit code a command hands back when the report holds a finding.
pub const EXIT_FINDINGS: i32 = 1;

/// The exit code a command hands back when the command did not run at all:
/// bad arguments, or a file it was told to read and could not.
pub const EXIT_REFUSED: i32 = 2;

/// The shape of a command: it receives the arguments after its name and
/// returns the exit code for the shell.
pub type CommandFn = fn(&[String]) -> i32;

/// `check` reads a parse-tree-document text and reports every error in it.
///
/// It returns the exit code: [`EXIT_CLEAN`] when the document holds no error,
/// [`EXIT_FINDINGS`] when it holds at least one. Every line it prints names the
/// file, the line, what is wrong and what to do.
pub fn check(args: &[String]) -> i32 {
    let path = args.first().map(String::as_str).unwrap_or("");

    if path.is_empty() {
        print_line("check: name one document to read");
        return EXIT_REFUSED;
    }

    if !Path::new(path).exists() {
        print_line(&format!("check: no such file: {path}"));
        process::exit(EXIT_REFUSED);
    }

    let bin = env::var("RUNFILE_BIN").unwrap_or_default();
    if bin.is_empty() {
        print_line("check: the runfile binary is not named");
        print_line("set RUNFILE_BIN to the runfile binary, or use tools/run.nu");
        process::exit(EXIT_REFUSED);
    }

    let text = if bin.is_empty() {
        String::new()
    } else {
        run_runfile(&bin, path)
    };
    let outline =
        outline::read_outline(&text).unwrap_or_else(|_| outline::Outline::new(1, None, Vec::new()));
    let file_name = outline
        .file()
        .map(|name| name.to_string())
        .unwrap_or_else(|| path.to_string());

    // The page is the file text, so columns can be counted. A document
    // carries offsets and no page; with no page no column can be counted, and
    // every finding says its column is unknown rather than naming a wrong one.
    let page = match fs::read(path) {
        Ok(bytes) => bytes_to_string_utf8(&bytes, '?'),
        Err(_) => String::new(),
    };

    let collected = collect::collect_findings(Some(&page), &collect_outline(&outline));
    let findings = collected.iter().map(report_finding).collect();
    let report = report::build_report(&file_name, findings);
    let body = report::report_text(&report);

    // The exit code comes from the report, not from a count read here, so one
    // place decides what a finding is worth to the shell.
    let code = report::report_exit_code(&report);

    if !body.is_empty() {
        print_line(&body);
    }

    if code == EXIT_CLEAN {
        print_line(&format!(
            "{file_name}: no errors in the parse tree document"
        ));
        code
    } else {
        print_line(&format!(
            "{file_name}: {} finding(s); the document is not clean",
            report::report_count(&report)
        ));
        code
    }
}

/// `literate` reads a document's chunk graph and reports it: every finding,
/// with what is wrong and what to do, and the order the chunks may be sent in.
///
/// It writes nothing at all - no target, no store entry, no lock - and it never
/// asks for the store path, because asking for that path creates the run's
/// state directory, and a write hidden inside a read is the one thing a
/// read-only command may not do.
pub fn literate(args: &[String]) -> i32 {
    let who = "literate";
    let path = args.first().map(String::as_str).unwrap_or("");

    if path.is_empty() {
        return refuse(who, "name one document to read", &run_with(who));
    }

    if !Path::new(path).exists() {
        return refuse(
            who,
            &format!("there is no document at {path}"),
            "check the path you were given, or write the document first",
        );
    }

    // The page is read once and held twice over: read_outline builds the tree
    // out of it and read_chunk_graph reads the chunk bodies out of the same
    // text, so the lines a chunk came from are the lines the tree named.
    let page = document_text(path);
    let outline = match outline::read_outline(&page) {
        Ok(outline) => outline,
        Err(error) => {
            print_line(&format!("{who}: {error}"));
            return EXIT_FINDINGS;
        }
    };
    let graph = match chunks::read_chunk_graph(&chunks_outline(&outline), &page) {
        Ok(graph) => graph,
        Err(error) => {
            print_line(&format!("{who}: {error}"));
            return EXIT_FINDINGS;
        }
    };
    let file_name = graph.file.clone().unwrap_or_else(|| path.to_string());
    let scanned = scan_graph(&graph);
    let findings = scan::scan_chunks(&scanned);

    if findings.is_empty() {
        let order = match scan::chunk_send_order(&scanned) {
            Ok(order) => order,
            Err(error) => {
                print_line(&format!("{who}: {error}"));
                return EXIT_FINDINGS;
            }
        };

        // One name per line, read down a screen: a list printed on one line
        // reads as "(a b c)", which is not an order anybody can act on.
        say_step(
            &format!("the order to send {} in", order.len()),
            "each chunk comes after every chunk it depends on, so no chunk is sent against text that has not been sent yet; this command sent none of them",
        );
        for name in &order {
            print_line(&format!("  {name}"));
        }
        say_note(
            who,
            &format!(
                "{file_name}: {} chunk(s), no findings, and nothing was written",
                order.len()
            ),
        );
        EXIT_CLEAN
    } else {
        say_note(
            who,
            &format!(
                "{file_name}: the chunk graph holds {} finding(s); the lines above name each one and what to do, so fix them and run literate again",
                findings.len()
            ),
        );
        EXIT_FINDINGS
    }
}

/// `send-chunks` is the send command: it reads a document's chunk graph,
/// builds the whole run as a plan, prints that plan, and then carries it out.
///
/// The order of those three acts is the whole discipline. Nothing is planned
/// until the graph is clean, because a chunk that waits on a chunk no document
/// carries has no hash worth sending. Nothing is written until the plan has
/// been printed, so a reader has seen every file that is about to change before
/// the first of them changes.
///
/// A chunk whose content hash is already on disk is not written again: the
/// skip decision was made while the plan was built and said out loud, and a
/// skip that writes anyway is not a skip. A chunk that loads in place is not
/// written either, and the plan already said why. What is left is exactly what
/// changed, and the write module is the only place that writes a byte of it -
/// every disk touch it makes is wrapped in the same wait door, from the store
/// directory opened here to the last store entry recorded.
///
/// The command name is `send` and the function is `send_chunks`, so a reader
/// never has to ask which `send` a line means.
pub fn send_chunks(args: &[String]) -> i32 {
    let who = "send";
    let path = args.first().map(String::as_str).unwrap_or("");

    if path.is_empty() {
        return refuse(who, "name one document to send", &run_with(who));
    }

    if !Path::new(path).exists() {
        return refuse(
            who,
            &format!("there is no document at {path}"),
            "check the path you were given, or write the document first",
        );
    }

    let page = document_text(path);
    let outline = match outline::read_outline(&page) {
        Ok(outline) => outline,
        Err(error) => {
            print_line(&format!("{who}: {error}"));
            return EXIT_FINDINGS;
        }
    };
    let graph = match chunks::read_chunk_graph(&chunks_outline(&outline), &page) {
        Ok(graph) => graph,
        Err(error) => {
            print_line(&format!("{who}: {error}"));
            return EXIT_FINDINGS;
        }
    };
    let file_name = graph.file.clone().unwrap_or_else(|| path.to_string());
    let scanned = scan_graph(&graph);
    let findings = scan::scan_chunks(&scanned);

    if !findings.is_empty() {
        say_note(
            who,
            &format!(
                "{file_name}: the chunk graph holds {} finding(s); the lines above name each one and what to do, so fix them and run send again. Nothing was planned and nothing was written",
                findings.len()
            ),
        );
        EXIT_FINDINGS
    } else {
        // The store is where the last run of this document recorded what it
        // sent, and asking for its path creates the directory that holds it:
        // the first write of this command, and the wait door says why before it
        // blocks. The store is named by the hash of the document's own path, so
        // two documents never share one.
        let store = with_wait(
            &format!("opening the generation store for {path}"),
            "the store is where the last run of this document recorded what it already sent, and the same content hash found there is a chunk this run will not send again",
            || skip_journal::store_path(path),
        );
        let graph_for_plan = match plan_graph(&graph) {
            Ok(graph) => graph,
            Err(error) => {
                print_line(&format!("{who}: {error}"));
                return EXIT_REFUSED;
            }
        };
        let journal = JournalStore {
            store: store.clone(),
            document: PathBuf::from(path),
        };
        let steps = plan::build_plan(&graph_for_plan, &journal);
        plan::print_plan(&steps);

        let write_steps: Vec<write::PlanStep> = steps.iter().map(write_step).collect();
        let mut write_store = write::Store::new();
        for target in journal_targets(&store) {
            write_store.own(target);
        }
        match write::send_plans(Path::new(path), &write_steps, &mut write_store) {
            Ok(results) => {
                for result in &results {
                    if !write::send_wrote(result) {
                        continue;
                    }
                    if let Some(step) = write_steps
                        .iter()
                        .find(|step| step.chunk_name == result.chunk_name)
                    {
                        let _ = skip_journal::record_send(
                            &store,
                            &result.target_path,
                            &step.hash,
                            &step.text,
                        );
                    }
                }
                EXIT_CLEAN
            }
            Err(error) => {
                print_line(&format!("{who}: {error}"));
                EXIT_REFUSED
            }
        }
    }
}

/// Reads the named document as text.
///
/// The read is a block on a disk that may be slow, full or gone, so it says
/// what it is about to do and why before it blocks and again when it is
/// through. `check` does not read through here: its lines are the ones the
/// diagnostics report promises a reader, and a read that grew a wait line
/// would change what a reader of a clean document is shown.
fn document_text(path: &str) -> String {
    with_wait(
        &format!("reading {path}"),
        "the document may sit on a disk that is slow or gone, and a read that blocks without saying so is the failure this package exists to prevent",
        || file_to_string(path),
    )
}

/// Prints one refusal and hands back an exit code.
///
/// Every refusal a command makes carries the same three parts: who refuses
/// (the command name), what is wrong, and what to do next. It is printed
/// rather than raised, because what calls a command reads an exit code, and an
/// exception that leaves the program prints a stack trace where this package
/// promises one line.
fn refuse(who: &str, what: &str, what_to_do: &str) -> i32 {
    print_line(&format!("{who}: {what}; what to do: {what_to_do}"));
    EXIT_REFUSED
}

/// The what-to-do shared by every command refused for want of an argument:
/// the shape of an invocation, and the names that do exist.
fn run_with(who: &str) -> String {
    format!(
        "run `runfile {who} <document>`, or one of the other commands: {}",
        command_names_display()
    )
}

/// Turns a page into JSON: the structured value the Nushell side and any
/// other tool wants, instead of text.
///
/// The parse tree comes from the Rust binary, because the Rust crate is the
/// parser; the binary is named by the environment variable `RUNFILE_BIN`.
/// When it is not set the command refuses and says what to do, because a
/// command that guesses a path is a command that fails in a way nobody can
/// act on.
pub fn json(args: &[String]) -> i32 {
    let who = "json";
    let path = args.first().map(String::as_str).unwrap_or("");

    if path.is_empty() {
        return refuse(who, "name one page to read", &run_with(who));
    }

    if !Path::new(path).exists() {
        return refuse(
            who,
            &format!("there is no page at {path}"),
            "check the path you were given, or write the page first",
        );
    }

    let bin = env::var("RUNFILE_BIN").unwrap_or_default();
    if bin.is_empty() {
        refuse(
            who,
            "the runfile binary is not named, and the page cannot be read without it",
            "set RUNFILE_BIN to the runfile binary, or use tools/run.nu, which sets it for you",
        )
    } else {
        let document = run_runfile(&bin, path);
        let outline = match outline::read_outline(&document) {
            Ok(outline) => outline,
            Err(error) => {
                print_line(&format!("{who}: {error}"));
                return EXIT_FINDINGS;
            }
        };
        let page = file_to_bytes(path);
        let value = json::blocks_to_json(&outline_blocks(&outline, &page));
        print_line(&json::json_to_text(&value));
        EXIT_CLEAN
    }
}

/// Turns a JSON file into a `.run` page, written to the standard output.
///
/// The other way round of the `json` command, and the way a JSON file becomes
/// a page a person can read.
pub fn from_json(args: &[String]) -> i32 {
    let who = "from-json";
    let path = args.first().map(String::as_str).unwrap_or("");

    if path.is_empty() {
        return refuse(who, "name one JSON file to read", &run_with(who));
    }

    if !Path::new(path).exists() {
        return refuse(
            who,
            &format!("there is no file at {path}"),
            "check the path you were given, or write the file first",
        );
    }

    let value = match json::parse_json(&file_to_string(path)) {
        Ok(value) => value,
        Err(error) => {
            print_line(&format!("{who}: {error}"));
            return EXIT_FINDINGS;
        }
    };
    let blocks = match json::json_to_blocks(&value) {
        Ok(blocks) => blocks,
        Err(error) => {
            print_line(&format!("{who}: {error}"));
            return EXIT_FINDINGS;
        }
    };
    let words: Vec<run_text::Value> = blocks.iter().map(run_text_block).collect();
    match run_text::blocks_to_run_text(&words) {
        Ok(text) => {
            print_line(&text);
            EXIT_CLEAN
        }
        Err(error) => {
            print_line(&format!("{who}: {error}"));
            EXIT_FINDINGS
        }
    }
}

// ---------------------------------------------------------------------------
// Bridges between the areas
// ---------------------------------------------------------------------------

/// Turns the model's outline into the one diagnostics collects findings from.
fn collect_outline(outline: &outline::Outline) -> collect::Outline {
    collect::Outline {
        file: outline.file.clone(),
        nodes: outline.nodes.iter().map(collect_node).collect(),
    }
}

fn collect_node(node: &outline::Node) -> collect::Node {
    match node {
        outline::Node::Block(block) => collect::Node::Block(collect::BlockNode {
            name: block.name.clone(),
            line: block.start_line,
            start: block.start_offset,
            end_line: block.end_line,
            declarations: block
                .declarations
                .iter()
                .map(|declaration| collect::Declaration {
                    keyword: declaration.keyword.clone(),
                    value: declaration.value.clone(),
                    line: declaration.line,
                    offset: declaration.offset,
                })
                .collect(),
            children: block.children.iter().map(collect_node).collect(),
        }),
        outline::Node::Error(error) => collect::Node::Error(collect::ErrorNode {
            kind: error.kind.clone(),
            what: error.what.clone(),
            what_to_do: error.what_to_do.clone(),
            line: error.line,
            offset: error.offset,
        }),
    }
}

/// Turns one collected finding into the record the report renders.
fn report_finding(finding: &collect::Finding) -> report::Finding {
    report::Finding {
        who: finding.who.clone(),
        kind: finding.kind.to_string(),
        what: finding.what.clone(),
        what_to_do: finding.what_to_do.clone(),
        line: finding.line,
        column: finding.column,
    }
}

/// Turns the model's outline into the flat node list the chunk reader walks.
fn chunks_outline(outline: &outline::Outline) -> chunks::Outline {
    fn walk(node: &outline::Node, nodes: &mut Vec<chunks::Node>) {
        match node {
            outline::Node::Block(block) => {
                nodes.push(chunks::Node {
                    name: block.name.clone(),
                    line: block.start_line,
                    end: block.end_line,
                    block: true,
                });
                for child in &block.children {
                    walk(child, nodes);
                }
            }
            outline::Node::Error(error) => nodes.push(chunks::Node {
                name: error.kind.clone(),
                line: error.line,
                end: error.line,
                block: false,
            }),
        }
    }

    let mut nodes = Vec::new();
    for node in &outline.nodes {
        walk(node, &mut nodes);
    }
    chunks::Outline {
        file: outline.file.clone(),
        nodes,
    }
}

/// Turns the chunk reader's graph into the one the scan reads.
fn scan_graph(graph: &chunks::ChunkGraph) -> scan::ChunkGraph {
    let line_of = |name: &str| {
        graph
            .chunks
            .iter()
            .find(|chunk| chunk.name == name)
            .map(|chunk| chunk.node.line)
            .unwrap_or(0)
    };
    scan::ChunkGraph {
        file: graph.file.clone(),
        chunks: graph
            .chunks
            .iter()
            .map(|chunk| scan::Chunk {
                name: chunk.name.clone(),
                line: chunk.node.line,
                depends: chunk.depends.clone(),
                into: chunk.into.clone().unwrap_or_default(),
            })
            .collect(),
        edges: graph
            .edges
            .iter()
            .map(|(from, to)| scan::Edge {
                from: from.clone(),
                to: to.clone(),
                line: line_of(from),
            })
            .collect(),
    }
}

/// The `into:` value of a chunk, as the targets door reads it.
struct IntoLine<'a>(Option<&'a str>);

impl targets::ChunkInto for IntoLine<'_> {
    fn chunk_into(&self) -> Option<&str> {
        self.0
    }
}

/// Turns the chunk reader's graph into the one the planner reads.
fn plan_graph(graph: &chunks::ChunkGraph) -> Result<plan::ChunkGraph, targets::TargetError> {
    let mut planned = Vec::with_capacity(graph.chunks.len());
    for chunk in &graph.chunks {
        let target = targets::target_of_chunk(&IntoLine(chunk.into.as_deref()))?;
        planned.push(plan::Chunk {
            name: chunk.name.clone(),
            source: chunk.source.clone(),
            depends: chunk.depends.clone(),
            target: target.as_ref().map(plan_target),
        });
    }
    Ok(plan::ChunkGraph {
        chunks: planned,
        file: graph.file.clone(),
    })
}

fn plan_target(target: &targets::Target) -> plan::Target {
    plan::Target {
        path: target.path.clone(),
        place_word: targets::target_place_word(target),
        label: targets::target_label(target),
        whole_file: targets::whole_file_target(target),
    }
}

/// The store the planner asks, answered by the send journal on disk.
struct JournalStore {
    store: PathBuf,
    document: PathBuf,
}

impl plan::Store for JournalStore {
    fn decide_skip(&self, name: &str, target_path: &str, hash: &str) -> plan::SkipDecision {
        let target = write::resolved_target(&self.document, Path::new(target_path));
        let decision = skip_journal::decide_skip(&self.store, name, &target, hash);
        plan::SkipDecision {
            sends: skip_journal::decision_sends(&decision),
            reason: decision.reason,
        }
    }
}

/// Turns one planned step into the step the writer carries out.
fn write_step(step: &plan::PlanStep) -> write::PlanStep {
    let action = match step.action {
        plan::PlanAction::Send => write::StepAction::Send,
        plan::PlanAction::Load => write::StepAction::Load,
    };
    let sends = step
        .decision
        .as_ref()
        .map(|decision| decision.sends)
        .unwrap_or(false);
    write::PlanStep {
        action,
        chunk_name: step.chunk_name.clone(),
        target_path: PathBuf::from(&step.target_path),
        decision: write::Decision { sends },
        reason: plan::plan_step_reason(step).to_string(),
        text: step.text.clone().unwrap_or_default(),
        hash: step.hash.clone(),
    }
}

/// The targets the send journal already knows, so the writer may replace them.
fn journal_targets(store: &Path) -> Vec<PathBuf> {
    let mut targets = Vec::new();
    if let Ok(entries) = fs::read_dir(store) {
        for entry in entries.flatten() {
            if let Some(target) = skip_journal::entry_target(&entry.path()) {
                targets.push(target);
            }
        }
    }
    targets.sort();
    targets.dedup();
    targets
}

// ---------------------------------------------------------------------------
// The JSON commands
// ---------------------------------------------------------------------------

impl json::BlockNode for outline::BlockNode {
    fn block_node_p(&self) -> bool {
        true
    }

    fn block_node_name(&self) -> &str {
        &self.name
    }

    fn block_node_start(&self) -> usize {
        self.start_offset
    }

    fn block_node_end(&self) -> usize {
        self.end_offset
    }
}

/// The top-level blocks of an outline, described as JSON data.
fn outline_blocks(outline: &outline::Outline, page: &[u8]) -> Vec<json::Block> {
    outline
        .nodes
        .iter()
        .filter_map(|node| node.as_block())
        .map(|block| node_block(block, page))
        .collect()
}

fn node_block(block: &outline::BlockNode, page: &[u8]) -> json::Block {
    let words = json::block_words(page, block, crate::model::properties::PROPERTY_KEYWORDS);
    match block.name.as_str() {
        "title" => json::Block {
            kind: json::BlockKind::Title,
            spec: json::BlockSpec::Value(json::JsonValue::String(words)),
        },
        "paragraph" => json::Block {
            kind: json::BlockKind::Paragraph,
            spec: json::BlockSpec::Value(json::JsonValue::String(words)),
        },
        "table" => json::Block {
            kind: json::BlockKind::Table,
            spec: json::BlockSpec::Table(table_spec(block)),
        },
        "code" => json::Block {
            kind: json::BlockKind::Code,
            spec: json::BlockSpec::Value(json::JsonValue::String(words)),
        },
        _ => json::Block {
            kind: json::BlockKind::Data,
            spec: json::BlockSpec::Value(json::JsonValue::String(words)),
        },
    }
}

fn table_spec(block: &outline::BlockNode) -> json::TableSpec {
    let mut spec = json::TableSpec::default();
    for declaration in &block.declarations {
        match declaration.keyword.as_str() {
            "caption" => {
                spec.caption = json::JsonValue::String(declaration.value.clone());
            }
            "column" => spec.columns.push(column_spec(&declaration.value)),
            _ => {}
        }
    }
    if let Some(header) = block
        .children
        .iter()
        .filter_map(|node| node.as_block())
        .find(|child| child.name == "header")
    {
        spec.header = json::JsonValue::Array(cells_of(&header.declarations));
    }
    spec.rows = block
        .children
        .iter()
        .filter_map(|node| node.as_block())
        .filter(|child| child.name == "row")
        .map(|row| json::RowSpec {
            id: row
                .declarations
                .iter()
                .find(|declaration| declaration.keyword == "row-id")
                .map(|declaration| declaration.value.clone())
                .unwrap_or_default(),
            cells: row
                .declarations
                .iter()
                .filter(|declaration| declaration.keyword == "cell")
                .map(|declaration| json::CellSpec {
                    value: json::JsonValue::String(declaration.value.clone()),
                    present: !declaration.value.trim().is_empty(),
                })
                .collect(),
        })
        .collect();
    spec
}

fn column_spec(text: &str) -> json::ColumnSpec {
    let parts: Vec<&str> = text.split_whitespace().collect();
    json::ColumnSpec {
        name: parts.first().copied().unwrap_or("").to_string(),
        column_type: parts.get(1).copied().unwrap_or("text").to_string(),
        optional: parts.get(2) == Some(&"optional"),
    }
}

fn cells_of(declarations: &[outline::Declaration]) -> Vec<json::JsonValue> {
    declarations
        .iter()
        .filter(|declaration| declaration.keyword == "cell")
        .map(|declaration| {
            json::JsonValue::Array(vec![
                json::JsonValue::String(declaration.value.clone()),
                json::JsonValue::Bool(!declaration.value.trim().is_empty()),
            ])
        })
        .collect()
}

/// Turns one described JSON block into the value the RUN writer reads.
fn run_text_block(block: &json::Block) -> run_text::Value {
    let key = match block.kind {
        json::BlockKind::Title => "title",
        json::BlockKind::Paragraph => "paragraph",
        json::BlockKind::Table => "table",
        json::BlockKind::Code => "code",
        json::BlockKind::Data => "data",
    };
    let value = match &block.spec {
        json::BlockSpec::Value(value) => run_text_value(value),
        json::BlockSpec::Table(spec) => run_text_table(spec),
    };
    run_text::Value::list(vec![run_text::Value::symbol(key), value])
}

fn run_text_value(value: &json::JsonValue) -> run_text::Value {
    match value {
        json::JsonValue::Null => run_text::Value::Null,
        json::JsonValue::Bool(flag) => run_text::Value::Bool(*flag),
        json::JsonValue::Number(json::JsonNumber::Integer(number)) => {
            run_text::Value::Number(*number as f64)
        }
        json::JsonValue::Number(json::JsonNumber::Real(number)) => run_text::Value::Number(*number),
        json::JsonValue::String(text) => run_text::Value::string(text.clone()),
        json::JsonValue::Array(items) => {
            run_text::Value::list(items.iter().map(run_text_value).collect::<Vec<_>>())
        }
        json::JsonValue::Object(object) => run_text::Value::Object(
            object
                .entries()
                .iter()
                .map(|(key, value)| (key.clone(), run_text_value(value)))
                .collect::<Vec<_>>(),
        ),
    }
}

fn run_text_table(spec: &json::TableSpec) -> run_text::Value {
    let columns: Vec<run_text::Value> = spec
        .columns
        .iter()
        .map(|column| {
            run_text::Value::list(vec![
                run_text::Value::symbol("name"),
                run_text::Value::string(column.name.clone()),
                run_text::Value::symbol("type"),
                run_text::Value::string(column.column_type.clone()),
                run_text::Value::symbol("optional"),
                run_text::Value::Bool(column.optional),
            ])
        })
        .collect();
    let header: Vec<run_text::Value> = match &spec.header {
        json::JsonValue::Array(cells) => cells.iter().map(run_text_cell).collect(),
        _ => Vec::new(),
    };
    let rows: Vec<run_text::Value> = spec
        .rows
        .iter()
        .map(|row| {
            run_text::Value::list(vec![
                run_text::Value::symbol("id"),
                run_text::Value::string(row.id.clone()),
                run_text::Value::symbol("cells"),
                run_text::Value::list(
                    row.cells
                        .iter()
                        .map(|cell| {
                            run_text::Value::list(vec![
                                run_text_value(&cell.value),
                                run_text::Value::Bool(cell.present),
                            ])
                        })
                        .collect::<Vec<_>>(),
                ),
            ])
        })
        .collect();
    run_text::Value::list(vec![
        run_text::Value::symbol("caption"),
        run_text_value(&spec.caption),
        run_text::Value::symbol("columns"),
        run_text::Value::list(columns),
        run_text::Value::symbol("header"),
        run_text::Value::list(header),
        run_text::Value::symbol("rows"),
        run_text::Value::list(rows),
    ])
}

fn run_text_cell(cell: &json::JsonValue) -> run_text::Value {
    match cell {
        json::JsonValue::Array(items) if items.len() >= 2 => {
            run_text::Value::list(vec![run_text_value(&items[0]), run_text_value(&items[1])])
        }
        other => run_text::Value::list(vec![run_text_value(other), run_text::Value::Bool(true)]),
    }
}

/// Runs the Rust binary over a page and gives back the parse-tree document it
/// printed.
///
/// The binary's own output is what is wanted, so it is captured instead of
/// being printed, and the binary's complaints go to nowhere rather than into
/// the JSON.
fn run_runfile(bin: &str, path: &str) -> String {
    let output = Command::new(bin)
        .arg("parse")
        .arg(path)
        .stderr(Stdio::null())
        .output();

    match output {
        Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
        Err(_) => String::new(),
    }
}

/// The one table: one name, one function.
///
/// Adding a command is a decision for the owner, so the table says what exists
/// rather than what might. The name is what a reader types and the function is
/// what this file calls it.
pub static COMMANDS: &[(&str, CommandFn)] = &[
    ("check", check),
    ("literate", literate),
    ("send", send_chunks),
    ("json", json),
    ("from-json", from_json),
    ("mcp", mcp),
];

/// Lists the registered command names, for `--list` and for refusal messages.
pub fn command_names() -> Vec<&'static str> {
    COMMANDS.iter().map(|(name, _)| *name).collect()
}

/// Returns the function for a name, or `None`.
pub fn command_for(name: &str) -> Option<CommandFn> {
    COMMANDS
        .iter()
        .find(|(command_name, _)| *command_name == name)
        .map(|(_, command)| *command)
}

/// Dispatches one argv list to one command and returns its exit code.
///
/// An unknown command is refused through the same door every other refusal
/// uses, carrying the same three parts - who, what, what to do - and the names
/// that do exist, because a usage string a reader cannot act on is a refusal
/// with two of its three parts missing. It is never treated as a success.
pub fn run(argv: &[String]) -> i32 {
    match argv.split_first() {
        None => refuse("runfile", "name a command to run", &names_to_run()),
        Some((name, args)) => match command_for(name) {
            Some(command) => command(args),
            None => refuse(
                "runfile",
                &format!("there is no command named {name}"),
                &names_to_run(),
            ),
        },
    }
}

/// The what-to-do the table itself speaks: the commands that exist, written
/// the way [`run_with`] writes them, so a reader is given the same answer
/// wherever they asked.
fn names_to_run() -> String {
    format!(
        "run one of the commands that exist: {}",
        command_names_display()
    )
}

/// Renders the command names the way a list is displayed in a message.
fn command_names_display() -> String {
    format!("({})", command_names().join(" "))
}

/// Reads a file as bytes.
fn file_to_bytes(path: &str) -> Vec<u8> {
    fs::read(path).unwrap_or_default()
}

/// Reads a file as text, replacing invalid UTF-8 with the replacement
/// character.
fn file_to_string(path: &str) -> String {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    }
}

/// Decodes UTF-8 bytes, putting `replacement` where a byte sequence is invalid.
fn bytes_to_string_utf8(bytes: &[u8], replacement: char) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut rest = bytes;

    while !rest.is_empty() {
        match std::str::from_utf8(rest) {
            Ok(text) => {
                out.push_str(text);
                break;
            }
            Err(error) => {
                let valid_up_to = error.valid_up_to();
                let valid = std::str::from_utf8(&rest[..valid_up_to])
                    .expect("from_utf8 reported this prefix as valid");
                out.push_str(valid);
                out.push(replacement);

                let invalid_len = error.error_len().unwrap_or(rest.len() - valid_up_to);
                rest = &rest[valid_up_to + invalid_len..];
            }
        }
    }

    out
}
