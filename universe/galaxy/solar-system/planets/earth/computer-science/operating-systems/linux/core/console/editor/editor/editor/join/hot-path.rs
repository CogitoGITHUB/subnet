
#[path = "../bridge/location.rs"]
mod location;
#[path = "../buffer/buffer.rs"]
mod buffer;
#[allow(dead_code)]
#[path = "../buffer/selection.rs"]
mod selection;
#[path = "../input/read.rs"]
mod input;
#[path = "../journal/journal.rs"]
mod journal;
#[path = "../security/security.rs"]
mod security;
#[allow(dead_code)]
#[path = "../errors/err-shared.rs"]
mod err_shared;
#[allow(dead_code)]
#[path = "../entry/documents.rs"]
mod documents;
#[path = "git-facts.rs"]
mod git_facts;
#[path = "../bridge/document-shared.rs"]
mod document_shared;
#[path = "../bridge/where-shared.rs"]
mod where_shared;
#[path = "../plugins/seam.rs"]
mod seam;
#[path = "../tui/style/style.rs"]
mod style;
#[allow(dead_code)]
#[path = "../tui/blocks/blocks-keys-shared.rs"]
mod blocks_keys;
#[allow(dead_code)]
#[path = "../tui/undo/undo-keys-shared.rs"]
mod undo_keys;
#[allow(dead_code)]
#[path = "../tui/float/pins-keys-shared.rs"]
mod pin_keys;
#[allow(dead_code)]
#[path = "../tui/bar/bar-keys-shared.rs"]
mod bar_keys;
#[allow(dead_code)]
#[path = "../tui/multi/multi-keys-shared.rs"]
mod multi_keys;
#[allow(dead_code)]
#[path = "../tui/split/split-keys-shared.rs"]
mod split_keys;
#[allow(dead_code)]
#[path = "../tui/tabs/finder-keys-shared.rs"]
mod finder_keys;
#[allow(dead_code)]
#[path = "../tui/tabs/tabs-keys-shared.rs"]
mod tab_keys;
#[allow(dead_code)]
#[path = "../errors/render-shared.rs"]
mod render_shared;
#[allow(dead_code)]
#[path = "../tui/float/float-state-shared.rs"]
mod float_state;
#[allow(dead_code)]
#[path = "../tui/text/clip-notes.rs"]
mod clip_notes;
#[allow(dead_code)]
#[path = "../tui/multi/multi-notes.rs"]
mod multi_notes;
#[allow(dead_code)]
#[path = "../tui/bar/bar-git-shared.rs"]
mod bar_git;
#[allow(dead_code)]
#[path = "../tui/blocks/blocks-kind.rs"]
mod blocks_kind;
#[allow(dead_code)]
#[path = "../journal/replay-shared.rs"]
mod replay_report;
#[allow(dead_code)]
#[path = "../narration/wait-door.rs"]
mod wait_door;
#[allow(dead_code)]
#[path = "../tui/bar/bar-rows-shared.rs"]
mod bar_rows;
#[allow(dead_code)]
#[path = "../commands/tasks.rs"]
mod tasks_logic;
#[allow(dead_code)]
#[path = "../entry/quick.rs"]
mod quick;
#[allow(dead_code)]
#[path = "../tui/blocks/blockview-boxes.rs"]
mod blockview_rows;
#[allow(dead_code)]
#[path = "../tui/blocks/blocks-view.rs"]
mod blocks_view;
#[allow(dead_code)]
#[path = "../tui/text/clip.rs"]
mod clip;
#[allow(dead_code)]
#[path = "../entry/update/update-drive-live.rs"]
mod update_live;
#[allow(dead_code)]
#[path = "../entry/update/update-drive.rs"]
mod update_drive;
#[allow(dead_code)]
#[path = "../entry/update/update-table.rs"]
mod update_table;
#[path = "../tui/text/text-motion.rs"]
mod text_motion;
#[path = "../tui/float/box-shared.rs"]
mod box_shared;
#[path = "../tui/notify/notify.rs"]
mod notify;
#[path = "wire-json.rs"]
mod wire_json;
#[path = "protocol-shared.rs"]
mod protocol_shared;
#[path = "rust-exports.rs"]
mod rust_exports;
#[path = "../send/bundle.rs"]
mod bundle;
#[path = "../tui/bar/bar-state-shared.rs"]
mod bar_state;
#[path = "../tui/bar/bar-clock-shared.rs"]
mod bar_clock;
#[path = "../tui/undo/undo-git.rs"]
mod undo_git;
#[path = "../tui/undo/undo-tree.rs"]
mod undo_tree;
#[path = "../machine/small.rs"]
mod small;
#[path = "../tui/split/split-paint.rs"]
mod split_paint;
#[path = "../commands/session-shared.rs"]
mod session_shared;
#[path = "../tui/layout/layout-buffers-shared.rs"]
mod layout_buffers;
#[path = "../tui/gutter/gutter.rs"]
mod gutter;

#[path = "../tui/split/split-state.rs"]
mod split_state;

#[path = "../drawing/screen-width.rs"]
mod screen_width;

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() >= 4 && args[1] == "serve" {
        serve(&args[2], &args[3]);
        return;
    }
    if args.len() < 3 {
        eprintln!("the hot path needs the request file and the answer file");
        std::process::exit(2);
    }
    let request_path = args[1].clone();
    let answer_path = args[2].clone();

    let request_text = match fs::read_to_string(&request_path) {
        Ok(text) => text,
        Err(why) => {
            eprintln!("the request file cannot be read: {}", why);
            std::process::exit(2);
        }
    };
    let line = request_text.lines().next().unwrap_or("");
    let request = match wire_json::read_request(line) {
        Some(request) => request,
        None => {
            write_answer(
                &answer_path,
                false,
                &[
                    ("kind".to_string(), "err-bad-request".to_string()),
                    ("what".to_string(), "the request line is not a request".to_string()),
                    ("what_to_do".to_string(), "ask for one op with string args".to_string()),
                ],
            );
            return;
        }
    };

    let (ok, data) = answer_for(&request);
    write_answer(&answer_path, ok, &data);
}

fn serve(request_path: &str, answer_path: &str) {
    let input = match fs::File::open(request_path) {
        Ok(file) => file,
        Err(why) => {
            eprintln!("the request pipe cannot be opened: {}", why);
            std::process::exit(2);
        }
    };
    let mut output = match fs::OpenOptions::new().write(true).open(answer_path) {
        Ok(file) => file,
        Err(why) => {
            eprintln!("the answer pipe cannot be opened: {}", why);
            std::process::exit(2);
        }
    };
    let reader = BufReader::new(input);
    for line in reader.lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let (ok, data) = match wire_json::read_request(&line) {
            Some(request) => answer_for(&request),
            None => (
                false,
                vec![
                    ("kind".to_string(), "err-bad-request".to_string()),
                    ("what".to_string(), "the request line is not a request".to_string()),
                    ("what_to_do".to_string(), "ask for one op with string args".to_string()),
                ],
            ),
        };
        let text = wire_json::write_response(ok, &data);
        if writeln!(output, "{}", text).is_err() {
            break;
        }
        if output.flush().is_err() {
            break;
        }
    }
}

fn answer_for(request: &wire_json::Request) -> (bool, Vec<(String, String)>) {
    let file = wire_json::arg(request, "file");
    let journal_path = wire_json::arg(request, "journal");
    let op = request.op.as_str();

    match op {
        rust_exports::OP_BOX_PAD => {
            let n = wire_json::arg(request, "n")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            (
                true,
                vec![(
                    "text".to_string(),
                    box_shared::box_pad(&wire_json::arg(request, "s"), n),
                )],
            )
        }
        rust_exports::OP_EDGE_LINE => {
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            (
                true,
                vec![(
                    "text".to_string(),
                    box_shared::edge_line(
                        &wire_json::arg(request, "l"),
                        &wire_json::arg(request, "r"),
                        &wire_json::arg(request, "left"),
                        &wire_json::arg(request, "right"),
                        width,
                    ),
                )],
            )
        }
        rust_exports::OP_RULE_LINE => {
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            (
                true,
                vec![(
                    "text".to_string(),
                    box_shared::rule_line(
                        &wire_json::arg(request, "l"),
                        &wire_json::arg(request, "r"),
                        width,
                    ),
                )],
            )
        }
        rust_exports::OP_BODY_LINE => {
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            (
                true,
                vec![(
                    "text".to_string(),
                    box_shared::body_line(&wire_json::arg(request, "text"), width),
                )],
            )
        }
        rust_exports::OP_JOIN_EDGE => {
            let line = wire_json::arg(request, "line");
            match box_shared::join_edge(&line) {
                Some(text) => (true, vec![("text".to_string(), text)]),
                None => (
                    false,
                    vec![
                        ("kind".to_string(), "err-short-line".to_string()),
                        (
                            "what".to_string(),
                            format!("the line has no ends to join: {:?}", line),
                        ),
                        (
                            "what_to_do".to_string(),
                            "join a line of two characters or more".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_GIT_HISTORY => {
            let path = std::path::Path::new(&file);
            (true, git_facts::history(path))
        }        rust_exports::OP_GIT_DIFF => {
            let path = std::path::Path::new(&file);
            let asked = wire_json::arg(request, "comparison");
            (true, git_facts::diff(path, &asked))
        }
        rust_exports::OP_GUTTER_HUNKS => {
            let hunks = gutter::hunks_of(&file);
            (
                true,
                vec![("hunks".to_string(), gutter::hunks_text(&hunks))],
            )
        }
        rust_exports::OP_RUNFILE => {
            let text = current_text(&file, &journal_path);
            let document = runfile::rust_exports::parse_document(&file, &text);
            (
                true,
                vec![("document".to_string(), document)],
            )
        }
        rust_exports::OP_RUNFILE_RENDER => {
            let text = current_text(&file, &journal_path);
            let rendered = runfile::plain::render_plain(&text);
            (true, vec![("text".to_string(), rendered)])
        }
        rust_exports::OP_RUNFILE_VIEW => {
            let text = current_text(&file, &journal_path);
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(56);
            let read = wire_json::arg(request, "mode").trim().to_string();
            match runfile_view(&text, width, &file, &read) {
                Ok(rendered) => (true, vec![("text".to_string(), rendered)]),
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-view-unavailable".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "build the runfile package's own binary, or set RUNFILE_BIN"
                                .to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_GIT => {
            let path = std::path::Path::new(&file);
            (true, git_facts::facts(path))
        }
        rust_exports::OP_OPEN => {
            let text = current_text(&file, &journal_path);
            let text = if journal::records(&journal_path).is_empty() { let synced = sync_contracts(&text, &file); if synced != text { let _ = fs::write(&file, &synced); } synced } else { text };
            let state = buffer::new_buffer(&text);
            let pending = journal::records(&journal_path).len();
            let mut facts = vec![
                ("file".to_string(), file.clone()),
                ("lines".to_string(), buffer::line_count(&state).to_string()),
                ("bytes".to_string(), buffer::byte_len(&state).to_string()),
                ("pending".to_string(), pending.to_string()),
            ];
            (true, facts)
        }
        rust_exports::OP_INSERT => {
            let more = wire_json::arg(request, "text");
            let text = current_text(&file, &journal_path);
            if locked(&text, text.len(), 0, &more) {
                return refused();
            }
            let mut state = buffer::new_buffer(&text);
            let bytes = buffer::append(&mut state, &more);
            let record = format!("insert {}", journal::escape(&more));
            let pending = journal::append_record(&journal_path, &record);
            (
                true,
                vec![
                    ("bytes".to_string(), bytes.to_string()),
                    ("lines".to_string(), buffer::line_count(&state).to_string()),
                    ("pending".to_string(), pending.to_string()),
                ],
            )
        }
        rust_exports::OP_SAVE => {
            let text = current_text(&file, &journal_path);
            let text = sync_contracts(&text, &file);
            let before = fs::read_to_string(&file).unwrap_or_default();
            if let Err(why) = fs::write(&file, &text) {
                return (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-save".to_string()),
                        ("what".to_string(), format!("the file cannot be written: {}", why)),
                        ("what_to_do".to_string(), "check the path and its permissions".to_string()),
                    ],
                );
            }
            notify_server(&file, &text);
            journal::archive(&journal_path, &before);
            journal::clear(&journal_path);
            let state = buffer::new_buffer(&text);
            (
                true,
                vec![
                    ("file".to_string(), file),
                    ("bytes".to_string(), buffer::byte_len(&state).to_string()),
                    ("lines".to_string(), buffer::line_count(&state).to_string()),
                    ("pending".to_string(), "0".to_string()),
                ],
            )
        }
        rust_exports::OP_SHOW => {
            let text = current_text(&file, &journal_path);
            let state = buffer::new_buffer(&text);
            (
                true,
                vec![
                    ("text".to_string(), buffer::text_of(&state).to_string()),
                    ("lines".to_string(), buffer::line_count(&state).to_string()),
                    ("bytes".to_string(), buffer::byte_len(&state).to_string()),
                ],
            )
        }
        rust_exports::OP_JOURNAL => {
            let records = journal::records(&journal_path);
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), records.join("\n")),
                ],
            )
        }
        rust_exports::OP_REPLAY => {
            let text = current_text(&file, &journal_path);
            let state = buffer::new_buffer(&text);
            let records = journal::records(&journal_path);
            (
                true,
                vec![
                    ("text".to_string(), buffer::text_of(&state).to_string()),
                    ("lines".to_string(), buffer::line_count(&state).to_string()),
                    ("bytes".to_string(), buffer::byte_len(&state).to_string()),
                    ("pending".to_string(), records.len().to_string()),
                    ("records".to_string(), records.join("\n")),
                ],
            )
        }
        rust_exports::OP_KEYS => {
            let bytes = input::from_hex(&wire_json::arg(request, "bytes"));
            let mut reader = input::new_reader();
            input::push(&mut reader, &bytes);
            let mut names: Vec<String> = Vec::new();
            let mut lengths: Vec<String> = Vec::new();
            loop {
                match input::next_key(&mut reader) {
                    Some(key) => {
                        names.push(key.name);
                        lengths.push(key.length.to_string());
                    }
                    None => break,
                }
            }
            (
                true,
                vec![
                    ("count".to_string(), names.len().to_string()),
                    ("names".to_string(), names.join(" ")),
                    ("lengths".to_string(), lengths.join(",")),
                    ("pending".to_string(), input::pending(&reader).to_string()),
                ],
            )
        }
        rust_exports::OP_INSERT_AT => {
            let at = wire_json::arg(request, "at")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let more = wire_json::arg(request, "text");
            let text = current_text(&file, &journal_path);
            if locked(&text, at, 0, &more) {
                return refused();
            }
            let mut state = buffer::new_buffer(&text);
            let bytes = buffer::insert_at(&mut state, at, &more);
            let record = format!("insert-at {} {}", at, journal::escape(&more));
            let pending = journal::append_record(&journal_path, &record);
            (
                true,
                vec![
                    ("bytes".to_string(), bytes.to_string()),
                    ("lines".to_string(), buffer::line_count(&state).to_string()),
                    ("at".to_string(), at.to_string()),
                    ("pending".to_string(), pending.to_string()),
                ],
            )
        }
        rust_exports::OP_DELETE_AT => {
            let at = wire_json::arg(request, "at")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let count = wire_json::arg(request, "count")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let text = current_text(&file, &journal_path);
            if count > 0 && locked(&text, at, count, "") {
                return refused();
            }
            let mut state = buffer::new_buffer(&text);
            let bytes = buffer::delete_at(&mut state, at, count);
            let record = format!("delete-at {} {}", at, count);
            let pending = journal::append_record(&journal_path, &record);
            (
                true,
                vec![
                    ("bytes".to_string(), bytes.to_string()),
                    ("lines".to_string(), buffer::line_count(&state).to_string()),
                    ("pending".to_string(), pending.to_string()),
                ],
            )
        }
        rust_exports::OP_MOVE => {
            let at = wire_json::arg(request, "at")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let direction = wire_json::arg(request, "direction");
            let text = current_text(&file, &journal_path);
            let state = buffer::new_buffer(&text);
            (
                true,
                vec![
                    ("at".to_string(), buffer::move_point(&state, at, &direction).to_string()),
                    ("line".to_string(), buffer::line_of(&state, at).to_string()),
                ],
            )
        }
        rust_exports::OP_SELECT => {
            let from = wire_json::arg(request, "from")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let to = wire_json::arg(request, "to")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let text = current_text(&file, &journal_path);
            let state = buffer::new_buffer(&text);
            let chosen = buffer::text_range(&state, from, to);
            (
                true,
                vec![
                    ("text".to_string(), chosen),
                    ("bytes".to_string(), buffer::byte_len(&state).to_string()),
                ],
            )
        }
        rust_exports::OP_KEY_BYTES => {
            let name = wire_json::arg(request, "name");
            match input::encode_name(&name) {
                Some(bytes) => (
                    true,
                    vec![
                        ("name".to_string(), name),
                        ("bytes".to_string(), input::to_hex(&bytes)),
                    ],
                ),
                None => (
                    false,
                    vec![
                        ("kind".to_string(), "err-unknown-key".to_string()),
                        ("what".to_string(), format!("there is no key named {}", name)),
                        ("what_to_do".to_string(), "ask for a key the decoder knows".to_string()),
                    ],
                ),
            }
        }
        rust_exports::OP_NOTIFY_ADD => {
            let secs = notify::add(
                &wire_json::arg(request, "level"),
                &wire_json::arg(request, "text"),
            );
            (true, vec![("secs".to_string(), secs.to_string())])
        }
        rust_exports::OP_NOTIFY_EXPIRE => {
            notify::expire();
            (true, vec![])
        }
        rust_exports::OP_NOTIFY_OVERLAY => {
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let height = wire_json::arg(request, "height")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let row = wire_json::arg(request, "row")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            (
                true,
                vec![("text".to_string(), notify::overlay(width, height, row))],
            )
        }
        rust_exports::OP_STYLE_SGR => {
            let role = wire_json::arg(request, "role");
            (true, vec![("sgr".to_string(), style::hex(&style::sgr(&role)))])
        }
        rust_exports::OP_STYLE_RGB => {
            let role = wire_json::arg(request, "role");
            let rgb = match style::rgb(&role) {
                Some((r, g, b)) => format!("{} {} {}", r, g, b),
                None => String::new(),
            };
            (true, vec![("rgb".to_string(), rgb)])
        }
        rust_exports::OP_STYLE_STAMP => (
            true,
            vec![
                ("stamp".to_string(), style::stamp().to_string()),
                ("file".to_string(), style::file_stamp()),
            ],
        ),
        rust_exports::OP_STYLE_REFRESH => {
            let (stamp, changed) = style::refresh_now();
            (
                true,
                vec![
                    ("stamp".to_string(), stamp.to_string()),
                    ("changed".to_string(), if changed { "1" } else { "0" }.to_string()),
                    ("file".to_string(), style::file_stamp()),
                ],
            )
        }
        rust_exports::OP_SEAM_CALL_NAMES => (
            true,
            vec![("names".to_string(), seam::call_names().join(" "))],
        ),
        rust_exports::OP_SEAM_KNOWN => {
            let call = wire_json::arg(request, "call");
            (
                true,
                vec![(
                    "answer".to_string(),
                    if seam::known(&call) { "1" } else { "0" }.to_string(),
                )],
            )
        }
        rust_exports::OP_SEAM_MEANING => {
            let call = wire_json::arg(request, "call");
            (
                true,
                vec![(
                    "meaning".to_string(),
                    seam::meaning(&call).unwrap_or("").to_string(),
                )],
            )
        }
        rust_exports::OP_SEAM_REQUEST => {
            let path = wire_json::arg(request, "path");
            let call = wire_json::arg(request, "call");
            let args = wire_json::arg(request, "args");
            match seam::request(&path, &call, &args) {
                Ok(saved) => (true, vec![("path".to_string(), saved)]),
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-seam-request".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "check the path and give the arguments as JSON".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_SEAM_ANSWER => {
            let path = wire_json::arg(request, "path");
            (
                true,
                vec![("answer".to_string(), seam::answer(&path).unwrap_or_default())],
            )
        }
        rust_exports::OP_ENSURE_PLACE => {
            let path = wire_json::arg(request, "path");
            match seam::ensure_place(&path) {
                Ok(placed) => (true, vec![("path".to_string(), placed)]),
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-place".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "check the path and its permissions".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_WHERE_BLOCK_AT => {
            let page = where_shared::page_from_json(&wire_json::arg(request, "page"));
            let offset = wire_json::arg(request, "offset");
            (
                true,
                vec![(
                    "index".to_string(),
                    index_text(where_shared::block_at_index(&page, &offset)),
                )],
            )
        }
        rust_exports::OP_WHERE_BLOCK_LINE => {
            let block = where_shared::block_from_json(&wire_json::arg(request, "block"));
            (true, vec![("text".to_string(), where_shared::block_line(&block))])
        }
        rust_exports::OP_WHERE_BLOCKS_TEXT => {
            let page = where_shared::page_from_json(&wire_json::arg(request, "page"));
            (true, vec![("text".to_string(), where_shared::blocks_text(&page))])
        }
        rust_exports::OP_WHERE_FAULT_AS_TEXT => {
            let fault = where_shared::fault_from_json(&wire_json::arg(request, "fault"));
            (
                true,
                vec![("text".to_string(), where_shared::fault_as_text(&fault))],
            )
        }
        rust_exports::OP_WHERE_FAULTS_TEXT => {
            let page = where_shared::page_from_json(&wire_json::arg(request, "page"));
            (true, vec![("text".to_string(), where_shared::faults_text(&page))])
        }
        rust_exports::OP_WHERE_BLOCK_START_AFTER => {
            let page = where_shared::page_from_json(&wire_json::arg(request, "page"));
            let offset = wire_json::arg(request, "offset");
            (
                true,
                vec![(
                    "index".to_string(),
                    index_text(where_shared::block_start_after_index(&page, &offset)),
                )],
            )
        }
        rust_exports::OP_WHERE_BLOCK_START_BEFORE => {
            let page = where_shared::page_from_json(&wire_json::arg(request, "page"));
            let offset = wire_json::arg(request, "offset");
            (
                true,
                vec![(
                    "index".to_string(),
                    index_text(where_shared::block_start_before_index(&page, &offset)),
                )],
            )
        }
        rust_exports::OP_WHERE_BLOCK_CLOSING => {
            let page = where_shared::page_from_json(&wire_json::arg(request, "page"));
            let offset = wire_json::arg(request, "offset");
            (
                true,
                vec![(
                    "index".to_string(),
                    index_text(where_shared::block_closing_index(&page, &offset)),
                )],
            )
        }
        rust_exports::OP_TEXT_MOTION => {
            let bytes = input::from_hex(&wire_json::arg(request, "bytes"));
            let at = wire_json::arg(request, "at")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let moved = match wire_json::arg(request, "motion").as_str() {
                "left" => text_motion::multi_left(&bytes, at),
                "right" => text_motion::multi_right(&bytes, at),
                "line-start" => text_motion::multi_line_start(&bytes, at),
                "line-end" => text_motion::multi_line_end(&bytes, at),
                "col" => text_motion::multi_col(&bytes, at),
                "up" => text_motion::multi_up(&bytes, at),
                "down" => text_motion::multi_down(&bytes, at),
                "word-fwd" => text_motion::multi_word_fwd(&bytes, at),
                "word-back" => text_motion::multi_word_back(&bytes, at),
                _ => at,
            };
            (true, vec![("at".to_string(), moved.to_string())])
        }
        rust_exports::OP_TEXT_MOTION_AT_COL => {
            let bytes = input::from_hex(&wire_json::arg(request, "bytes"));
            let number = |name: &str| {
                wire_json::arg(request, name)
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0)
            };
            let start = number("start");
            let end = number("end");
            let col = number("col");
            (
                true,
                vec![(
                    "at".to_string(),
                    text_motion::multi_at_col(&bytes, start, end, col).to_string(),
                )],
            )
        }
        rust_exports::OP_TEXT_MOTION_WORD_AT => {
            let bytes = input::from_hex(&wire_json::arg(request, "bytes"));
            let at = wire_json::arg(request, "at")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let (start, end) = text_motion::multi_word_at(&bytes, at);
            (
                true,
                vec![
                    ("start".to_string(), start.to_string()),
                    ("end".to_string(), end.to_string()),
                ],
            )
        }
        rust_exports::OP_TEXT_MOTION_PREDICATE => {
            let b = wire_json::arg(request, "byte")
                .trim()
                .parse::<u8>()
                .unwrap_or(0);
            let value = match wire_json::arg(request, "kind").as_str() {
                "cont" => text_motion::multi_cont(b),
                "word" => text_motion::multi_word(b),
                _ => false,
            };
            (
                true,
                vec![(
                    "value".to_string(),
                    if value { "1" } else { "0" }.to_string(),
                )],
            )
        }
        rust_exports::OP_SECURITY_STATE_CHANGING => {
            let action = wire_json::arg(request, "action");
            (
                true,
                vec![(
                    "answer".to_string(),
                    security::state_changing(&action).to_string(),
                )],
            )
        }
        rust_exports::OP_SECURITY_REVERSIBLE => {
            let action = wire_json::arg(request, "action");
            (
                true,
                vec![(
                    "answer".to_string(),
                    security::reversible(&action).to_string(),
                )],
            )
        }
        rust_exports::OP_SECURITY_CHECKPOINT_NEEDED => {
            let action = wire_json::arg(request, "action");
            (
                true,
                vec![(
                    "answer".to_string(),
                    security::checkpoint_needed(&action).to_string(),
                )],
            )
        }
        rust_exports::OP_SPLIT_FIT_PLAIN => {
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            (
                true,
                vec![(
                    "text".to_string(),
                    split_paint::fit_plain(&wire_json::arg(request, "text"), width),
                )],
            )
        }
        rust_exports::OP_SPLIT_PANE_BOX => {
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let height = wire_json::arg(request, "height")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let focused = wire_json::arg(request, "focused") == "1";
            let lines = split_paint::lines_from_json(&wire_json::arg(request, "lines"));
            let boxed = split_paint::pane_box(
                &wire_json::arg(request, "title"),
                &lines,
                width,
                height,
                focused,
            );
            (
                true,
                vec![("lines".to_string(), split_paint::lines_to_json(&boxed))],
            )
        }
        rust_exports::OP_SPLIT_COMPOSE => {
            let height = wire_json::arg(request, "height")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let rects = split_paint::rects_from_json(&wire_json::arg(request, "rects"));
            let boxes = split_paint::boxes_from_json(&wire_json::arg(request, "boxes"));
            match split_paint::compose(&rects, &boxes, height) {
                Some(text) => (true, vec![("text".to_string(), text)]),
                None => (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-pane-line".to_string()),
                        (
                            "what".to_string(),
                            "a pane has no box or no line at that row".to_string(),
                        ),
                        (
                            "what_to_do".to_string(),
                            "give every rectangle a box with enough lines".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_SPLIT_STATE => {
            let (state, mut data) = split_state::call(
                &wire_json::arg(request, "state"),
                &wire_json::arg(request, "action"),
                &request.args,
            );
            data.push(("state".to_string(), state));
            (true, data)
        }
        rust_exports::OP_RUNFILE_LOCATION => {
            let dir = wire_json::arg(request, "dir");
            (
                true,
                vec![(
                    "bin".to_string(),
                    location::runfile_bin_from(&dir).unwrap_or_default(),
                )],
            )
        }
        rust_exports::OP_BUNDLE => {
            let what = wire_json::arg(request, "what");
            let text = wire_json::arg(request, "bundle");
            (true, bundle::answer(&what, &text))
        }
        rust_exports::OP_SESSION_ANSWER_LINE => {
            let ok = wire_json::arg(request, "ok") == "1";
            let refused = wire_json::arg(request, "what");
            let pairs = session_shared::pairs_from_json(&wire_json::arg(request, "pairs"));
            (
                true,
                vec![(
                    "text".to_string(),
                    session_shared::answer_line(ok, &pairs, &refused),
                )],
            )
        }
        rust_exports::OP_BLOCKS_MOVE_KEYS => (
            true,
            vec![("text".to_string(), blocks_keys::move_keys_text())],
        ),
        rust_exports::OP_UNDO_MOVE_KEYS => (
            true,
            vec![("text".to_string(), undo_keys::undo_keys_text())],
        ),
        rust_exports::OP_PIN_KEYS => (
            true,
            vec![("text".to_string(), pin_keys::pin_keys_text())],
        ),
        rust_exports::OP_BAR_KEYS => (
            true,
            vec![
                ("keys".to_string(), bar_keys::lines_of(bar_keys::BAR_KEYS)),
                (
                    "level".to_string(),
                    bar_keys::lines_of(bar_keys::BAR_LEVEL_KEYS),
                ),
            ],
        ),
        rust_exports::OP_MULTI_KEYS => (
            true,
            vec![
                (
                    "select".to_string(),
                    multi_keys::lines_of(multi_keys::SELECT_KEYS),
                ),
                (
                    "cursor".to_string(),
                    multi_keys::lines_of(multi_keys::CURSOR_KEYS),
                ),
            ],
        ),
        rust_exports::OP_SPLIT_KEYS => (
            true,
            vec![("text".to_string(), split_keys::split_keys_text())],
        ),
        rust_exports::OP_FINDER_KEYS => (
            true,
            vec![("text".to_string(), finder_keys::find_keys_text())],
        ),
        rust_exports::OP_TAB_KEYS => (
            true,
            vec![
                ("keys".to_string(), tab_keys::lines_of(tab_keys::TAB_KEYS)),
                (
                    "level".to_string(),
                    tab_keys::lines_of(tab_keys::TAB_LEVEL_KEYS),
                ),
            ],
        ),
        rust_exports::OP_FLOAT_STATE => {
            let action = wire_json::arg(request, "action");
            let n = |name: &str| wire_json::arg(request, name).parse::<i64>().unwrap_or(0);
            let number = |value: i64| vec![("n".to_string(), value.to_string())];
            let out = match action.as_str() {
                "next-preset" => number(float_state::next_preset(n("n"))),
                "pane-id" => number(float_state::pane_id_of(n("n"))),
                "next-share" => number(float_state::next_share(n("n"))),
                "grow" => number(float_state::grow_share(n("n"))),
                "shrink" => number(float_state::shrink_share(n("n"))),
                "rect" => {
                    let (x, y, w, h) = float_state::rect(n("preset"), n("columns"), n("rows"));
                    vec![
                        ("x".to_string(), x.to_string()),
                        ("y".to_string(), y.to_string()),
                        ("w".to_string(), w.to_string()),
                        ("h".to_string(), h.to_string()),
                    ]
                }
                "tabs-text" => vec![("text".to_string(), float_state::tabs_text(n("active")))],
                "two-digits" => vec![("text".to_string(), float_state::two_digits(n("n")))],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_CLIP_NOTE => {
            let action = wire_json::arg(request, "action");
            let n = wire_json::arg(request, "n").parse::<i64>().unwrap_or(0);
            (
                true,
                vec![("text".to_string(), clip_notes::note(&action, n))],
            )
        }
        rust_exports::OP_MULTI_NOTE => {
            let action = wire_json::arg(request, "action");
            let n = wire_json::arg(request, "n").parse::<i64>().unwrap_or(0);
            (
                true,
                vec![("text".to_string(), multi_notes::note(&action, n))],
            )
        }
        rust_exports::OP_BAR_GIT => {
            let action = wire_json::arg(request, "action");
            let row = wire_json::arg(request, "row");
            let out = match action.as_str() {
                "facts" => vec![(
                    "row".to_string(),
                    bar_git::facts(
                        &wire_json::arg(request, "status"),
                        &wire_json::arg(request, "log"),
                    ),
                )],
                "text" => vec![("text".to_string(), bar_git::text(&row))],
                "letters" => vec![("letters".to_string(), bar_git::letters(&row))],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_BLOCKS_KIND => (
            true,
            vec![(
                "text".to_string(),
                blocks_kind::kind_commands_text(),
            )],
        ),
        rust_exports::OP_REPLAY_REPORT => {
            let ok = wire_json::arg(request, "ok") == "1";
            let entries = wire_json::arg(request, "entries");
            (
                true,
                vec![("text".to_string(), replay_report::report(ok, &entries))],
            )
        }
        rust_exports::OP_WAIT_DOOR => {
            let action = wire_json::arg(request, "action");
            let what = wire_json::arg(request, "what");
            let on_event = wire_json::arg(request, "on-event");
            let text = match action.as_str() {
                "wait-text" => wait_door::wait_text(
                    &what,
                    &wire_json::arg(request, "why"),
                    &on_event,
                ),
                "done-text" => wait_door::done_text(&what, &on_event),
                _ => String::new(),
            };
            (true, vec![("text".to_string(), text)])
        }
        rust_exports::OP_BAR_ROWS => {
            let action = wire_json::arg(request, "action");
            let width: i64 = wire_json::arg(request, "width").parse().unwrap_or(0);
            let out = match action.as_str() {
                "keys-line" => vec![(
                    "line".to_string(),
                    bar_rows::keys_line(&wire_json::arg(request, "all"), width),
                )],
                "key-rows" => {
                    let names = wire_json::arg(request, "names");
                    let list: Vec<&str> = if names.is_empty() {
                        vec![]
                    } else {
                        names.split('\n').collect()
                    };
                    vec![(
                        "rows".to_string(),
                        bar_rows::key_rows(&list, width).join("\n"),
                    )]
                }
                "center-edge" => vec![(
                    "text".to_string(),
                    bar_rows::center_edge(
                        &wire_json::arg(request, "l"),
                        &wire_json::arg(request, "r"),
                        &wire_json::arg(request, "text"),
                        width,
                    ),
                )],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_TASKS => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "doc-line" => {
                    let source = wire_json::arg(request, "source");
                    let name = wire_json::arg(request, "name");
                    match tasks_logic::doc_line(&source, &name) {
                        Some(doc) => vec![
                            ("found".to_string(), "1".to_string()),
                            ("doc".to_string(), doc),
                        ],
                        None => vec![
                            ("found".to_string(), "0".to_string()),
                            ("doc".to_string(), String::new()),
                        ],
                    }
                }
                "task-line" => {
                    let doc = wire_json::arg(request, "doc");
                    let found = wire_json::arg(request, "found") == "1";
                    vec![(
                        "line".to_string(),
                        tasks_logic::task_line(
                            &wire_json::arg(request, "name"),
                            if found { Some(doc.as_str()) } else { None },
                        ),
                    )]
                }
                "no-task" => {
                    let names = wire_json::arg(request, "names");
                    let list: Vec<&str> = if names.is_empty() {
                        vec![]
                    } else {
                        names.split('\n').collect()
                    };
                    vec![(
                        "text".to_string(),
                        tasks_logic::no_task(&wire_json::arg(request, "name"), &list),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_QUICK => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "size" => {
                    let (rows, cols) = quick::size_of(&wire_json::arg(request, "text"));
                    vec![
                        ("rows".to_string(), rows.to_string()),
                        ("cols".to_string(), cols.to_string()),
                    ]
                }
                "frame" => {
                    let lines = wire_json::arg(request, "lines");
                    let list: Vec<&str> = if lines.is_empty() {
                        vec![]
                    } else {
                        lines.split('\n').collect()
                    };
                    let n = |name: &str| wire_json::arg(request, name).parse::<i64>().unwrap_or(0);
                    vec![(
                        "text".to_string(),
                        quick::frame(&list, n("rows"), n("cols"), &wire_json::arg(request, "name")),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_BLOCKVIEW_ROWS => {
            let action = wire_json::arg(request, "action");
            let blocks =
                blockview_rows::parse_blocks(&wire_json::arg(request, "blocks"));
            let point = wire_json::arg(request, "point")
                .parse::<i64>()
                .unwrap_or(0);
            let out = match action.as_str() {
                "inside" => vec![(
                    "index".to_string(),
                    blockview_rows::inside(&blocks, point)
                        .map(|i| i.to_string())
                        .unwrap_or_default(),
                )],
                "target" => {
                    let starts = wire_json::arg(request, "starts");
                    let list: Vec<i64> = if starts.is_empty() {
                        vec![]
                    } else {
                        starts.split('\n').filter_map(|s| s.parse().ok()).collect()
                    };
                    vec![(
                        "start".to_string(),
                        blockview_rows::target(&blocks, point, &list)
                            .map(|s| s.to_string())
                            .unwrap_or_default(),
                    )]
                }
                "parent" => {
                    let index = wire_json::arg(request, "index")
                        .parse::<usize>()
                        .unwrap_or(0);
                    vec![(
                        "index".to_string(),
                        blockview_rows::parent(&blocks, index)
                            .map(|i| i.to_string())
                            .unwrap_or_default(),
                    )]
                }
                "ranges" => {
                    let text = wire_json::arg(request, "lines");
                    let list: Vec<String> = if text.is_empty() {
                        vec![]
                    } else {
                        text.split('\n').map(|l| l.to_string()).collect()
                    };
                    vec![(
                        "ranges".to_string(),
                        blockview_rows::ranges(&blocks, &list)
                            .iter()
                            .map(|(start, from, to)| format!("{start}\t{from}\t{to}"))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )]
                }
                "drawn" => vec![(
                    "indices".to_string(),
                    blockview_rows::drawn(&blocks)
                        .iter()
                        .map(|i| i.to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                )],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_BLOCKS_VIEW => {
            let action = wire_json::arg(request, "action");
            let n = |name: &str| wire_json::arg(request, name).parse::<i64>().unwrap_or(0);
            let out = match action.as_str() {
                "focus-pad" => {
                    let (text, at, top) = blocks_view::focus_pad(
                        n("from"),
                        n("to"),
                        n("height"),
                        &wire_json::arg(request, "text"),
                        n("at"),
                        n("top"),
                    );
                    vec![
                        ("text".to_string(), text),
                        ("at".to_string(), at.to_string()),
                        ("top".to_string(), top.to_string()),
                    ]
                }
                "lit" => {
                    let from = n("from");
                    let to = n("to");
                    let count = n("count").max(0) as usize;
                    let multi_text = wire_json::arg(request, "multi");
                    let multi: Vec<(i64, i64)> = multi_text
                        .lines()
                        .filter_map(|line| line.split_once('\t'))
                        .filter_map(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
                        .collect();
                    vec![(
                        "flags".to_string(),
                        blocks_view::lit_flags(from, to, &multi, count)
                            .iter()
                            .map(|lit| if *lit { '1' } else { '0' })
                            .collect::<String>(),
                    )]
                }
                "auto-pins" => {
                    let blocks =
                        blockview_rows::parse_blocks(&wire_json::arg(request, "blocks"));
                    let manual = wire_json::arg(request, "manual");
                    let manual_list: Vec<i64> = if manual.is_empty() {
                        vec![]
                    } else {
                        manual.split('\n').filter_map(|s| s.parse().ok()).collect()
                    };
                    vec![(
                        "pins".to_string(),
                        blocks_view::auto_pins(
                            &wire_json::arg(request, "raw"),
                            &blocks,
                            &manual_list,
                            &wire_json::arg(request, "now"),
                        )
                        .iter()
                        .map(|(start, word)| format!("{start}\t{word}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    )]
                }
                "focus-top" => vec![(
                    "top".to_string(),
                    blocks_view::focus_top(n("from"), n("to"), n("height"), n("top")).to_string(),
                )],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_CLIP => {
            let action = wire_json::arg(request, "action");
            let n = |name: &str| wire_json::arg(request, name).parse::<i64>().unwrap_or(0);
            let out = match action.as_str() {
                "first" => {
                    let items = wire_json::arg(request, "items");
                    let list: Vec<String> = if items.is_empty() {
                        vec![]
                    } else {
                        items.split('\n').map(|s| s.to_string()).collect()
                    };
                    vec![("items".to_string(), clip::first(n("n"), &list).join("\n"))]
                }
                "slice" => vec![(
                    "text".to_string(),
                    clip::slice(&wire_json::arg(request, "text"), n("lo"), n("hi")),
                )],
                "blen" => vec![(
                    "n".to_string(),
                    clip::blen(&wire_json::arg(request, "text")).to_string(),
                )],
                "line-bounds" => {
                    let (start, end) =
                        clip::line_bounds(&wire_json::arg(request, "text"), n("at"));
                    vec![
                        ("start".to_string(), start.to_string()),
                        ("end".to_string(), end.to_string()),
                    ]
                }
                "range" => {
                    let anchor = wire_json::arg(request, "anchor");
                    let anchor = if anchor.is_empty() {
                        None
                    } else {
                        anchor.parse().ok()
                    };
                    let (lo, hi) = clip::range(n("head"), anchor);
                    vec![
                        ("lo".to_string(), lo.to_string()),
                        ("hi".to_string(), hi.to_string()),
                    ]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_LIVE_WANTED => (
            true,
            vec![(
                "wanted".to_string(),
                if update_live::wanted(
                    wire_json::arg(request, "live") == "1",
                    &wire_json::arg(request, "msg"),
                ) {
                    "1".to_string()
                } else {
                    "0".to_string()
                },
            )],
        ),
        rust_exports::OP_ARG_VALUE => {
            let args = wire_json::arg(request, "args");
            let list: Vec<String> = if args.is_empty() {
                vec![]
            } else {
                args.split('\n').map(|a| a.to_string()).collect()
            };
            (
                true,
                {
                    let found = update_drive::arg_value(&list, &wire_json::arg(request, "flag"));
                    vec![
                        (
                            "found".to_string(),
                            if found.is_some() { "1" } else { "0" }.to_string(),
                        ),
                        ("value".to_string(), found.unwrap_or_default()),
                    ]
                },
            )
        }
        rust_exports::OP_UPDATE_TABLE => {
            let action = wire_json::arg(request, "action");
            let n = |name: &str| wire_json::arg(request, name).parse::<i64>().unwrap_or(0);
            let out = match action.as_str() {
                "wrap" => vec![(
                    "text".to_string(),
                    update_table::wrap_line(&wire_json::arg(request, "s"), n("w")).join("\n"),
                )],
                "fit" => vec![(
                    "text".to_string(),
                    update_table::fit(&wire_json::arg(request, "s"), n("w")),
                )],
                "fit-right" => vec![(
                    "text".to_string(),
                    update_table::fit_right(&wire_json::arg(request, "s"), n("w")),
                )],
                "pad" => vec![(
                    "text".to_string(),
                    update_table::pad(&wire_json::arg(request, "s")),
                )],
                "table" => {
                    let details = wire_json::arg(request, "details");
                    let list: Vec<String> = if details.is_empty() {
                        vec![]
                    } else {
                        details.split('\n').map(|d| d.to_string()).collect()
                    };
                    vec![(
                        "text".to_string(),
                        update_table::table_lines(&list, n("width")).join("\n"),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_ERR_LINE => {
            let arg = |name: &str| wire_json::arg(request, name);
            (
                true,
                vec![(
                    "text".to_string(),
                    render_shared::err_line(
                        &arg("who"),
                        &arg("where"),
                        &arg("kind"),
                        &arg("what"),
                        &arg("todo"),
                    ),
                )],
            )
        }
        rust_exports::OP_BAR_CLOCK_NAMES => (
            true,
            vec![
                ("days".to_string(), bar_clock::DAY_NAMES.join(" ")),
                ("months".to_string(), bar_clock::MONTH_NAMES.join(" ")),
            ],
        ),
        rust_exports::OP_BAR_CLOCK_TWO => {
            let n = wire_json::arg(request, "n")
                .trim()
                .parse::<i64>()
                .unwrap_or(0);
            (true, vec![("text".to_string(), bar_clock::two(n))])
        }
        rust_exports::OP_BAR_CLOCK_TIME => {
            let d = bar_clock::DateParts::from_text(&wire_json::arg(request, "parts"));
            (true, vec![("text".to_string(), bar_clock::clock_time(&d))])
        }
        rust_exports::OP_BAR_CLOCK_DATE => {
            let d = bar_clock::DateParts::from_text(&wire_json::arg(request, "parts"));
            (true, vec![("text".to_string(), bar_clock::clock_date(&d))])
        }
        rust_exports::OP_BAR_CLOCK_STAMP => {
            let d = bar_clock::DateParts::from_text(&wire_json::arg(request, "parts"));
            let room = wire_json::arg(request, "room")
                .trim()
                .parse::<isize>()
                .unwrap_or(0);
            let time = wire_json::arg(request, "time") == "1";
            let date = wire_json::arg(request, "date") == "1";
            (
                true,
                vec![(
                    "text".to_string(),
                    bar_clock::clock_stamp(room, time, date, &d),
                )],
            )
        }
        rust_exports::OP_BAR_CLOCK_RULE_LINE => {
            let d = bar_clock::DateParts::from_text(&wire_json::arg(request, "parts"));
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let time = wire_json::arg(request, "time") == "1";
            let date = wire_json::arg(request, "date") == "1";
            (
                true,
                vec![(
                    "text".to_string(),
                    bar_clock::clock_rule_line(
                        &wire_json::arg(request, "l"),
                        &wire_json::arg(request, "r"),
                        width,
                        time,
                        date,
                        &d,
                    ),
                )],
            )
        }
        rust_exports::OP_SMALL_FILE_NAME_FROM_PATH => (
            true,
            vec![(
                "path".to_string(),
                small::file_name_from_path(&wire_json::arg(request, "p")).unwrap_or_default(),
            )],
        ),
        rust_exports::OP_SMALL_PATH_ONLY => (
            true,
            vec![(
                "path".to_string(),
                small::path_only(&wire_json::arg(request, "p")).unwrap_or_default(),
            )],
        ),
        rust_exports::OP_SMALL_FIND_RELATIVE_PATH => (
            true,
            vec![(
                "path".to_string(),
                small::find_relative_path(
                    &wire_json::arg(request, "root"),
                    &wire_json::arg(request, "file"),
                ),
            )],
        ),
        rust_exports::OP_SMALL_LINES => {
            let bytes = input::from_hex(&wire_json::arg(request, "bytes"));
            let lines = small::lines_of(&bytes);
            (
                true,
                vec![
                    ("count".to_string(), lines.len().to_string()),
                    ("lines".to_string(), lines.join("\n")),
                ],
            )
        }
        rust_exports::OP_SMALL_DECODE_UTF8 => {
            let bytes = input::from_hex(&wire_json::arg(request, "bytes"));
            (
                true,
                vec![("text".to_string(), small::bytes_to_string(&bytes))],
            )
        }
        rust_exports::OP_UNDO_GIT => {
            let dir = wire_json::arg(request, "dir");
            let args = undo_git::texts_from_json(&wire_json::arg(request, "args"));
            match undo_git::git(&dir, &args) {
                Some(out) => (
                    true,
                    vec![
                        ("ok".to_string(), "1".to_string()),
                        ("out".to_string(), out),
                    ],
                ),
                None => (
                    true,
                    vec![
                        ("ok".to_string(), "0".to_string()),
                        ("out".to_string(), String::new()),
                    ],
                ),
            }
        }
        rust_exports::OP_UNDO_TWO => {
            let n = wire_json::arg(request, "n").trim().parse::<i64>().unwrap_or(0);
            (true, vec![("text".to_string(), undo_git::two(n))])
        }
        rust_exports::OP_UNDO_WHEN => {
            let secs = wire_json::arg(request, "secs")
                .trim()
                .parse::<i64>()
                .unwrap_or(0);
            (true, vec![("text".to_string(), undo_git::when_text(secs))])
        }
        rust_exports::OP_UNDO_CUT => {
            let n = wire_json::arg(request, "n").trim().parse::<i64>().unwrap_or(0);
            (
                true,
                vec![(
                    "text".to_string(),
                    undo_git::cut(&wire_json::arg(request, "s"), n),
                )],
            )
        }
        rust_exports::OP_UNDO_FIRST => {
            let n = wire_json::arg(request, "n").trim().parse::<i64>().unwrap_or(0);
            let list = undo_git::values_from_json(&wire_json::arg(request, "list"));
            (
                true,
                vec![(
                    "list".to_string(),
                    undo_git::values_to_json(&undo_git::first(n, &list)),
                )],
            )
        }
        rust_exports::OP_UNDO_INDEX => {
            let id = undo_git::value_from_json(&wire_json::arg(request, "id"));
            let list = undo_git::values_from_json(&wire_json::arg(request, "list"));
            let index = match undo_git::index(&id, &list) {
                Some(at) => at.to_string(),
                None => String::new(),
            };
            (true, vec![("index".to_string(), index)])
        }
        rust_exports::OP_UNDO_BLEN => {
            let s = wire_json::arg(request, "s");
            (true, vec![("n".to_string(), undo_git::blen(&s).to_string())])
        }
        rust_exports::OP_UNDO_TREE_LOAD => {
            let tree = undo_tree::Tree::from_history(
                &wire_json::arg(request, "revs"),
                &wire_json::arg(request, "meta"),
            );
            (
                true,
                vec![
                    ("nodes".to_string(), undo_tree::nodes_to_json(&tree.nodes)),
                    ("kids".to_string(), undo_tree::kids_to_json(&tree.kids)),
                    ("roots".to_string(), undo_tree::order_to_json(&tree.roots)),
                    ("order".to_string(), undo_tree::order_to_json(&tree.order)),
                ],
            )
        }
        rust_exports::OP_UNDO_TREE_PLACE => {
            let mut pos = undo_tree::pos_from_json(&wire_json::arg(request, "pos"));
            let kids = undo_tree::kids_from_json(&wire_json::arg(request, "kids"));
            let col = wire_json::arg(request, "col")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let row = wire_json::arg(request, "row")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let last = undo_tree::place(
                &mut pos,
                &kids,
                &wire_json::arg(request, "id"),
                col,
                row,
            );
            (
                true,
                vec![
                    ("pos".to_string(), undo_tree::pos_to_json(&pos)),
                    ("last".to_string(), last.to_string()),
                ],
            )
        }
        rust_exports::OP_UNDO_TREE_LAYOUT => {
            let kids = undo_tree::kids_from_json(&wire_json::arg(request, "kids"));
            let roots = undo_tree::order_from_json(&wire_json::arg(request, "roots"));
            let (pos, rows, cols) = undo_tree::layout(&kids, &roots);
            (
                true,
                vec![
                    ("pos".to_string(), undo_tree::pos_to_json(&pos)),
                    ("rows".to_string(), rows.to_string()),
                    ("cols".to_string(), cols.to_string()),
                ],
            )
        }
        rust_exports::OP_UNDO_TREE_PARENT => {
            let nodes = undo_tree::nodes_from_json(&wire_json::arg(request, "nodes"));
            (
                true,
                vec![(
                    "id".to_string(),
                    undo_tree::parent_of(&nodes, &wire_json::arg(request, "id"))
                        .unwrap_or_default(),
                )],
            )
        }
        rust_exports::OP_UNDO_TREE_NEXT => {
            let kids = undo_tree::kids_from_json(&wire_json::arg(request, "kids"));
            (
                true,
                vec![(
                    "id".to_string(),
                    undo_tree::next_of(
                        &kids,
                        &wire_json::arg(request, "prefer"),
                        &wire_json::arg(request, "id"),
                    )
                    .unwrap_or_default(),
                )],
            )
        }
        rust_exports::OP_UNDO_TREE_NEWEST => {
            let order = undo_tree::order_from_json(&wire_json::arg(request, "order"));
            (
                true,
                vec![(
                    "id".to_string(),
                    undo_tree::newest(&order).unwrap_or_default(),
                )],
            )
        }
        rust_exports::OP_UNDO_TREE_OLDER => {
            let nodes = undo_tree::nodes_from_json(&wire_json::arg(request, "nodes"));
            let answer = undo_tree::older(
                &wire_json::arg(request, "a"),
                &wire_json::arg(request, "b"),
                &nodes,
            );
            (
                true,
                vec![(
                    "answer".to_string(),
                    if answer { "1" } else { "0" }.to_string(),
                )],
            )
        }
        rust_exports::OP_LAYOUT_BUFFERS => {
            let action = wire_json::arg(request, "action");
            let delta = wire_json::arg(request, "delta")
                .trim()
                .parse::<i64>()
                .unwrap_or(0);
            match layout_buffers::answer(
                &action,
                &wire_json::arg(request, "state"),
                &wire_json::arg(request, "name"),
                &wire_json::arg(request, "layout"),
                delta,
            ) {
                Some((key, value)) => (true, vec![(key.to_string(), value)]),
                None => (
                    false,
                    vec![
                        ("kind".to_string(), "err-unknown-op".to_string()),
                        (
                            "what".to_string(),
                            format!("there is no layout buffers action named {}", action),
                        ),
                        (
                            "what_to_do".to_string(),
                            "ask for new, update-current, add, next, previous, close, rename, names, current-index, tab-ids or move"
                                .to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_PROTOCOL_REQUEST => {
            let op = wire_json::arg(request, "op");
            let args = json_arg(request, "args");
            (
                true,
                vec![(
                    "text".to_string(),
                    protocol_shared::write_request(&op, &args),
                )],
            )
        }
        rust_exports::OP_PROTOCOL_READ_REQUEST => {
            match protocol_shared::read_request(&wire_json::arg(request, "line")) {
                Ok(asked) => (
                    true,
                    vec![
                        ("op".to_string(), asked.op.to_string()),
                        ("args".to_string(), asked.args.to_string()),
                    ],
                ),
                Err(what) => (
                    false,
                    vec![
                        ("kind".to_string(), "protocol-refused".to_string()),
                        ("what".to_string(), what),
                    ],
                ),
            }
        }
        rust_exports::OP_PROTOCOL_RESPONSE => {
            let ok = wire_json::arg(request, "ok") == "1";
            let data = json_arg(request, "data");
            (
                true,
                vec![(
                    "text".to_string(),
                    protocol_shared::write_response(ok, &data),
                )],
            )
        }
        rust_exports::OP_PROTOCOL_READ_RESPONSE => {
            match protocol_shared::read_response(&wire_json::arg(request, "line")) {
                Ok(answer) => (
                    true,
                    vec![
                        (
                            "ok".to_string(),
                            if answer.ok { "1" } else { "0" }.to_string(),
                        ),
                        ("data".to_string(), answer.data.to_string()),
                    ],
                ),
                Err(what) => (
                    false,
                    vec![
                        ("kind".to_string(), "protocol-refused".to_string()),
                        ("what".to_string(), what),
                    ],
                ),
            }
        }
        rust_exports::OP_PROTOCOL_MESSAGE => {
            let value = json_arg(request, "value");
            (
                true,
                vec![(
                    "text".to_string(),
                    protocol_shared::write_message(&value),
                )],
            )
        }
        rust_exports::OP_SCREEN_WIDTH => {
            let ch = wire_json::arg(request, "ch").chars().next().unwrap_or(' ');
            (
                true,
                vec![(
                    "columns".to_string(),
                    screen_width::char_columns(ch).to_string(),
                )],
            )
        }
        _ => (
            false,
            vec![
                ("kind".to_string(), "err-unknown-op".to_string()),
                ("what".to_string(), format!("there is no operation named {}", op)),
                ("what_to_do".to_string(), "ask for one of: open, insert, save, show, journal, replay".to_string()),
            ],
        ),
    }
}

fn index_text(index: Option<usize>) -> String {
    match index {
        Some(at) => at.to_string(),
        None => String::new(),
    }
}

fn json_arg(request: &wire_json::Request, name: &str) -> serde_json::Value {
    serde_json::from_str(&wire_json::arg(request, name))
        .unwrap_or_else(|_| serde_json::Value::Object(Default::default()))
}

fn refused() -> (bool, Vec<(String, String)>) {
    (
        false,
        vec![
            ("kind".to_string(), "err-read-only".to_string()),
            (
                "what".to_string(),
                "a contract block is read only".to_string(),
            ),
            (
                "what_to_do".to_string(),
                "edit outside the contract block".to_string(),
            ),
        ],
    )
}

fn contract_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut open: Option<usize> = None;
    let mut off = 0usize;
    for line in text.split("\n") {
        let t = line.trim();
        if t == "contract start" && open.is_none() {
            open = Some(off);
        }
        if t == "contract end" {
            if let Some(s) = open.take() {
                spans.push((s, off + line.len()));
            }
        }
        off += line.len() + 1;
    }
    spans
}

fn locked(text: &str, at: usize, count: usize, more: &str) -> bool {
    contract_spans(text).iter().any(|&(s, e)| {
        if count == 0 {
            (at > s && at <= e) || (at == s && !more.ends_with("\n"))
        } else {
            at < e + 1 && at + count > s
        }
    })
}

fn current_text(file: &str, journal_path: &str) -> String {
    let saved = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(_) => String::new(),
    };
    let records = journal::records(journal_path);
    journal::replay(&saved, &records)
}

fn write_answer(answer_path: &str, ok: bool, data: &[(String, String)]) {
    let text = wire_json::write_response(ok, data);
    if let Err(why) = fs::write(answer_path, format!("{}\n", text)) {
        eprintln!("the answer file cannot be written: {}", why);
        std::process::exit(2);
    }
}

fn sync_contracts(text: &str, file: &str) -> String {
    let named = std::env::var("RUNFILE_BIN").unwrap_or_default();
    if !file.ends_with(".run") || named.is_empty() {
        return text.to_string();
    }
    let temp = std::env::temp_dir()
        .join(format!("editor-sync-{}.run", std::process::id()));
    if std::fs::write(&temp, text).is_err() {
        return text.to_string();
    }
    let dir = std::path::Path::new(file)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let ran = std::process::Command::new(&named)
        .env("CONSOLE_PAGE_DIR", dir)
        .arg("fill")
        .arg(&temp)
        .output();
    let synced = match ran {
        Ok(out) if out.status.success() => std::fs::read_to_string(&temp),
        _ => Err(std::io::Error::from(std::io::ErrorKind::Other)),
    };
    let _ = std::fs::remove_file(&temp);
    synced.unwrap_or_else(|_| text.to_string())
}

fn runfile_view(text: &str, width: usize, file: &str, read: &str) -> Result<String, String> {
    let named = std::env::var("RUNFILE_BIN").unwrap_or_default();
    let bin = if named.is_empty() {
        std::path::PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../runfile/target/debug/runfile"
        ))
    } else {
        std::path::PathBuf::from(named)
    };
    if !bin.exists() {
        return Err(format!("the runfile view is not built: {} is not there", bin.display()));
    }
    let temp = std::env::temp_dir()
        .join(format!("editor-view-{}.run", std::process::id()));
    std::fs::write(&temp, text)
        .map_err(|e| format!("the page could not be written to draw it: {}", e))?;
    let drawn = std::process::Command::new(&bin)
        .env("CONSOLE_PAGE_DIR", std::path::Path::new(file).parent().map(|p| p.to_path_buf()).unwrap_or_default())
        .arg("view").arg(&temp)
        .arg("--width").arg(width.to_string())
        .arg("--contracts").args(match read {
            "read" => vec!["--read"],
            "read-pins" => vec!["--read", "--keep-pins"],
            _ => vec![],
        })
        .output();
    let _ = std::fs::remove_file(&temp);
    let output = drawn.map_err(|e| format!("the runfile view could not run: {}", e))?;
    if !output.status.success() {
        return Err(format!(
            "the runfile view refused the page: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn notify_server(file: &str, text: &str) {
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let path = match fs::canonicalize(file) {
        Ok(p) => p.to_string_lossy().to_string(),
        Err(_) => return,
    };
    let port = env::var("CONSOLE_SERVER_PORT").unwrap_or_else(|_| String::from("8080"));
    let addr: SocketAddr = match format!("127.0.0.1:{}", port).parse() {
        Ok(a) => a,
        Err(_) => return,
    };
    let body = format!("write {}\n{}", path, text);
    let req = format!(
        "POST /cmd HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
        let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
        let _ = s.write_all(req.as_bytes());
        let _ = s.flush();
    }
}
