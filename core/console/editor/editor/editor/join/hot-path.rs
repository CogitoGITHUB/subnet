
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
#[allow(dead_code)]
#[path = "../tui/text/search-ops.rs"]
mod search_ops;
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

#[path = "../tui/keys/key-notes.rs"]
mod key_notes;

#[path = "../tui/split/split-state.rs"]
mod split_state;

#[path = "../drawing/screen-width.rs"]
mod screen_width;

#[allow(dead_code)]
#[path = "../narration/events-shared.rs"]
mod events_shared;

#[path = "../security/redact.rs"]
mod redact;

#[path = "../buffer/selection-shared.rs"]
mod selection_shared;

#[path = "../checkpoint/rollback.rs"]
mod rollback;

#[path = "../audit/audit.rs"]
mod audit;

#[path = "../bridge/host-shared.rs"]
mod host_shared;

#[path = "../commands/multi-boxes-shared.rs"]
mod multi_boxes;

#[path = "../entry/capabilities.rs"]
mod capabilities;

#[path = "../errors/raise-shared.rs"]
mod raise_shared;

#[path = "../machine/directories-shared.rs"]
mod directories_shared;

#[path = "../narration/print-console-shared.rs"]
mod print_console_shared;

#[path = "../routes/keyboard.rs"]
mod keyboard;

#[path = "../tui/bar/bar-menu-shared.rs"]
mod bar_menu;

#[path = "../tui/layout/layout-tree-shared.rs"]
mod layout_tree;

#[path = "../tui/split/split-layout.rs"]
mod split_layout;

#[path = "../tui/tabs/tabs-folders-shared.rs"]
mod tabs_folders;

#[path = "../input/keys.rs"]
mod input_keys;

#[path = "../machine/locks.rs"]
mod locks;

#[path = "../machine/cancel.rs"]
mod cancel;

#[path = "../machine/stop-switch.rs"]
mod stop_switch;

#[path = "../machine/terminal.rs"]
mod terminal;

#[path = "../plugins/manifest.rs"]
mod manifest;

#[path = "../send/adapter.rs"]
mod adapter;

#[path = "../tui/tabs/finder.rs"]
mod finder;

#[path = "../tui/marks/marks.rs"]
mod marks;

#[path = "../tui/marks/marks-keys-shared.rs"]
mod marks_keys;

#[path = "../entry/update/update-build.rs"]
mod update_build;

#[path = "../tui/float/pins.rs"]
mod pins;

#[path = "../tui/bar/bar-commands.rs"]
mod bar_commands;

#[path = "../tui/blocks/blocks-edit.rs"]
mod blocks_edit;

#[path = "../machine/http.rs"]
mod http;

#[path = "../commands/sets/commands-edit-shared.rs"]
mod commands_edit;

#[path = "../commands/sets/commands-page-shared.rs"]
mod commands_page;

#[path = "../send/send.rs"]
mod send;

#[path = "../tui/float/shadow.rs"]
mod shadow;

#[path = "../tui/gutter/gutterview.rs"]
mod gutterview;

#[path = "../tui/undo/undo.rs"]
mod undo;

#[path = "../devloop/bake.rs"]
mod bake;

#[path = "../entry/lean.rs"]
mod lean;

#[path = "../tui/multi/multi-draw.rs"]
mod multi_draw;

#[path = "../tui/tabs/tabs-commands.rs"]
mod tabs_commands;

#[path = "../tui/split/split-commands.rs"]
mod split_commands;

#[path = "../tui/float/float-commands.rs"]
mod float_commands;

#[path = "../send/opencode-adapter.rs"]
mod opencode_adapter;

#[path = "../tui/float/explorer.rs"]
mod explorer;

#[path = "../plugins/state.rs"]
mod plugin_state;

#[path = "../machine/run.rs"]
mod run_machine;

#[path = "../commands/sets/commands-layer-shared.rs"]
mod commands_layer;

#[path = "../tui/bar/bar.rs"]
mod bar;

#[path = "../tui/blocks/blocks-move.rs"]
mod blocks_move;

#[path = "../tui/blocks/blockview.rs"]
mod blockview;

use runfile::block_registry as rf_block_registry;
use runfile::buffer as rf_buffer;
use runfile::comments as rf_comments;
use runfile::database_file_format as rf_file_format;
use runfile::database_index_blocks as rf_index_blocks;
use runfile::database_index_files as rf_index_files;
use runfile::database_index_folder as rf_index_folder;
use runfile::database_index_layouts as rf_index_layouts;
use runfile::database_index_links as rf_index_links;
use runfile::database_index_marks as rf_index_marks;
use runfile::database_index_names as rf_index_names;
use runfile::database_index_references as rf_index_references;
use runfile::database_index_tags as rf_index_tags;
use runfile::database_index_todos as rf_index_todos;
use runfile::database_index_tracks as rf_index_tracks;
use runfile::database_record as rf_record;
use runfile::machine_track_files as rf_track;
use runfile::model_nested_items as rf_nested;
use runfile::model_progress as rf_progress;
use runfile::model_references as rf_references;
use runfile::numbering as rf_numbering;
use runfile::parser as rf_parser;
use runfile::partial as rf_partial;
use runfile::positions as rf_positions;
use runfile::reparse as rf_reparse;
use runfile::rich as rf_rich;
use runfile::strip as rf_strip;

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
        rust_exports::OP_SEARCH => {
            let action = wire_json::arg(request, "action");
            search_ops::run(&action, &request.args)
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
        rust_exports::OP_MARK_KEYS => (
            true,
            vec![
                ("marks".to_string(), marks_keys::mark_keys_text()),
                ("jumps".to_string(), marks_keys::jump_keys_text()),
            ],
        ),
        rust_exports::OP_MARKS => {
            let action = wire_json::arg(request, "action");
            let count = wire_json::arg(request, "count")
                .trim()
                .parse::<usize>()
                .unwrap_or(1);
            let file = wire_json::arg(request, "file");
            let line = wire_json::arg(request, "line")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let column = wire_json::arg(request, "column")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let at = marks::Location::new(file, line, column);
            let out = match action.as_str() {
                "set" => {
                    let mut table = marks::Marks::from_lines(&wire_json::arg(request, "marks"));
                    let name = marks::mark_name(&wire_json::arg(request, "name"));
                    let text = match name {
                        Some(name) => match table.set(name, at) {
                            Ok(()) => format!("mark {} set", name),
                            Err(refusal) => refusal.to_string(),
                        },
                        None => "a mark name is one letter a-z".to_string(),
                    };
                    vec![
                        ("marks".to_string(), table.to_lines()),
                        ("text".to_string(), text),
                    ]
                }
                "get" => {
                    let table = marks::Marks::from_lines(&wire_json::arg(request, "marks"));
                    let name = marks::mark_name(&wire_json::arg(request, "name"));
                    match name.and_then(|name| table.get(name)) {
                        Some(found) => vec![
                            ("found".to_string(), "1".to_string()),
                            ("file".to_string(), found.file.clone()),
                            ("line".to_string(), found.line.to_string()),
                            ("column".to_string(), found.column.to_string()),
                        ],
                        None => vec![("found".to_string(), "0".to_string())],
                    }
                }
                "remove" => {
                    let mut table = marks::Marks::from_lines(&wire_json::arg(request, "marks"));
                    if let Some(name) = marks::mark_name(&wire_json::arg(request, "name")) {
                        table.remove(name);
                    }
                    vec![("marks".to_string(), table.to_lines())]
                }
                "clear" => vec![("marks".to_string(), marks::Marks::new().to_lines())],
                "list" => {
                    let table = marks::Marks::from_lines(&wire_json::arg(request, "marks"));
                    vec![("text".to_string(), table.text())]
                }
                "jump-push" => {
                    let saved = wire_json::arg(request, "jumps");
                    let mut jumps = if saved.trim().is_empty() {
                        marks::Jumps::new(at.clone())
                    } else {
                        marks::Jumps::from_lines(&saved)
                    };
                    jumps.record(at);
                    vec![
                        ("jumps".to_string(), jumps.to_lines()),
                        ("text".to_string(), jumps.list().text(jumps.here())),
                    ]
                }
                "jump-back" | "jump-forward" => {
                    let mut jumps = marks::Jumps::from_lines(&wire_json::arg(request, "jumps"));
                    jumps.move_here(at);
                    let target = if action == "jump-back" {
                        jumps.back(count)
                    } else {
                        jumps.forward(count)
                    };
                    let mut answer = vec![("jumps".to_string(), jumps.to_lines())];
                    match target {
                        Some(target) => {
                            answer.push(("moved".to_string(), "1".to_string()));
                            answer.push(("file".to_string(), target.file));
                            answer.push(("line".to_string(), target.line.to_string()));
                            answer.push(("column".to_string(), target.column.to_string()));
                        }
                        None => answer.push(("moved".to_string(), "0".to_string())),
                    }
                    answer
                }
                "jump-list" => {
                    let jumps = marks::Jumps::from_lines(&wire_json::arg(request, "jumps"));
                    vec![("text".to_string(), jumps.list().text(jumps.here()))]
                }
                "jump-picker" => {
                    let jumps = marks::Jumps::from_lines(&wire_json::arg(request, "jumps"));
                    vec![("text".to_string(), jumps.picker_lines())]
                }
                "picker-script" => {
                    let entries = std::path::PathBuf::from(wire_json::arg(request, "entries"));
                    let text = marks::picker_script(&entries, &finder::preview_path());
                    vec![("text".to_string(), text)]
                }
                "parse-pick" => match marks::parse_picker_line(&wire_json::arg(request, "text")) {
                    Some(picked) => vec![
                        ("found".to_string(), "1".to_string()),
                        ("file".to_string(), picked.file),
                        ("line".to_string(), picked.line.to_string()),
                        ("column".to_string(), picked.column.to_string()),
                    ],
                    None => vec![("found".to_string(), "0".to_string())],
                },
                _ => vec![],
            };
            (true, out)
        }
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
        rust_exports::OP_EVENT_MAKE => {
            let duration_ms = wire_json::arg(request, "duration-ms")
                .trim()
                .parse::<u64>()
                .unwrap_or(0);
            match events_shared::make_event(
                &wire_json::arg(request, "kind"),
                &wire_json::arg(request, "who"),
                &wire_json::arg(request, "why"),
                &wire_json::arg(request, "started"),
                &wire_json::arg(request, "ended"),
                duration_ms,
                &wire_json::arg(request, "data"),
                wire_json::arg(request, "redacted") == "1",
            ) {
                Ok(event) => (
                    true,
                    vec![
                        ("kind".to_string(), event.kind),
                        ("who".to_string(), event.who),
                        ("why".to_string(), event.why),
                        ("started".to_string(), event.started),
                        ("ended".to_string(), event.ended),
                        ("duration-ms".to_string(), event.duration_ms.to_string()),
                        ("data".to_string(), event.data),
                        (
                            "redacted".to_string(),
                            if event.redacted { "1" } else { "0" }.to_string(),
                        ),
                    ],
                ),
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-blank-reason".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "say why the event happened, at intent level".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_KEY_NOTE_NONE => {
            let names = wire_json::arg(request, "names");
            let list: Vec<&str> = if names.is_empty() {
                vec![]
            } else {
                names.split('\n').collect()
            };
            key_notes::key_note_none(&list, &wire_json::arg(request, "label"));
            (true, vec![])
        }
        rust_exports::OP_REDACT_TEXT => (
            true,
            vec![(
                "text".to_string(),
                redact::redact_text(&wire_json::arg(request, "text")),
            )],
        ),
        rust_exports::OP_SELECTION_LINE => {
            let number = |name: &str| {
                wire_json::arg(request, name)
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0)
            };
            let region = selection_shared::region_from(number("anchor"), number("point"));
            (
                true,
                vec![
                    (
                        "text".to_string(),
                        selection_shared::region_line(Some(region)),
                    ),
                    ("from".to_string(), region.anchor().to_string()),
                    ("to".to_string(), region.point().to_string()),
                ],
            )
        }
        rust_exports::OP_ROLLBACK => {
            let dir = wire_json::arg(request, "dir");
            let commit = wire_json::arg(request, "commit");
            match rollback::rollback(std::path::Path::new(&dir), &commit) {
                Ok(name) => (true, vec![("checkpoint".to_string(), name)]),
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-rollback".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "give the directory and a checkpoint that is in it".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_AUDIT => {
            let action = wire_json::arg(request, "action");
            let path_text = wire_json::arg(request, "path");
            let path = std::path::Path::new(&path_text);
            let out = match action.as_str() {
                "path-relative" => vec![("path".to_string(), audit::path_relative(path))],
                "file-hash" => vec![("hash".to_string(), audit::file_hash(path))],
                "file-hash-at" => vec![(
                    "hash".to_string(),
                    audit::file_hash_at(&wire_json::arg(request, "checkpoint"), path),
                )],
                "changed-files" => {
                    let root_text = wire_json::arg(request, "root");
                    let files = audit::changed_files(
                        std::path::Path::new(&root_text),
                        &wire_json::arg(request, "checkpoint"),
                    );
                    vec![("files".to_string(), files.join("\n"))]
                }
                "make-mark" => {
                    let session = wire_json::arg(request, "session");
                    let mark = audit::make_mark(
                        path,
                        &wire_json::arg(request, "who"),
                        if session.is_empty() {
                            None
                        } else {
                            Some(session.as_str())
                        },
                        &wire_json::arg(request, "checkpoint"),
                    );
                    mark_fields(&mark)
                }
                "agent-files" => {
                    let session = wire_json::arg(request, "session");
                    let mut client = audit::SessionClient::new();
                    for file in lines_of(&wire_json::arg(request, "files")) {
                        client.record(
                            session.clone(),
                            audit::Ask::new([std::path::PathBuf::from(file)]),
                        );
                    }
                    let files = audit::agent_reported_files(
                        &client,
                        if session.is_empty() {
                            None
                        } else {
                            Some(session.as_str())
                        },
                    );
                    vec![(
                        "files".to_string(),
                        files
                            .iter()
                            .map(|p| p.to_string_lossy().into_owned())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )]
                }
                "marks" => match audit::audit_marks() {
                    Ok(marks) => {
                        let lines: Vec<String> = marks.iter().map(mark_line).collect();
                        vec![
                            ("count".to_string(), marks.len().to_string()),
                            ("marks".to_string(), lines.join("\n")),
                        ]
                    }
                    Err(why) => {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-no-audit".to_string()),
                                ("what".to_string(), why.to_string()),
                                (
                                    "what_to_do".to_string(),
                                    "check the audit log and its permissions".to_string(),
                                ),
                            ],
                        );
                    }
                },
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_HOST_SHARED => {
            let action = wire_json::arg(request, "action");
            let file = wire_json::arg(request, "file");
            let journal = wire_json::arg(request, "journal");
            let path = std::path::Path::new(&file);
            let journal_path = std::path::Path::new(&journal);
            let out = match action.as_str() {
                "page" => match host_shared::page_of(path, journal_path) {
                    Ok(page) => vec![("text".to_string(), page.text().to_string())],
                    Err(refusal) => {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-page".to_string()),
                                ("what".to_string(), refusal.text().to_string()),
                                (
                                    "what_to_do".to_string(),
                                    "check that the file exists and is readable".to_string(),
                                ),
                            ],
                        );
                    }
                },
                "render" => vec![(
                    "text".to_string(),
                    host_shared::render_of(path, journal_path),
                )],
                "view" => {
                    let width = wire_json::arg(request, "width")
                        .trim()
                        .parse::<u32>()
                        .unwrap_or(0);
                    let mode = wire_json::arg(request, "mode");
                    vec![(
                        "text".to_string(),
                        host_shared::view_of(
                            path,
                            journal_path,
                            width,
                            if mode.is_empty() {
                                None
                            } else {
                                Some(mode.as_str())
                            },
                        ),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_MULTI_BOXES => {
            let action = wire_json::arg(request, "action");
            let file = wire_json::arg(request, "file");
            let path = if file.is_empty() {
                None
            } else {
                Some(std::path::Path::new(&file))
            };
            let out = multi_boxes::MULTI_BOXES.with(|boxes| match action.as_str() {
                "live" => vec![(
                    "answer".to_string(),
                    if boxes.multi_live(path) { "1" } else { "0" }.to_string(),
                )],
                "raw" => vec![(
                    "answer".to_string(),
                    if boxes.multi_raw(path) { "1" } else { "0" }.to_string(),
                )],
                "clear" => {
                    boxes.multi_clear();
                    vec![]
                }
                "drop-selections" => {
                    boxes.multi_drop_selections();
                    vec![]
                }
                "state" => vec![
                    (
                        "cursors".to_string(),
                        boxes.extra_cursors.borrow().len().to_string(),
                    ),
                    (
                        "anchor".to_string(),
                        boxes
                            .main_anchor
                            .get()
                            .map(|at| at.to_string())
                            .unwrap_or_default(),
                    ),
                    (
                        "raw".to_string(),
                        boxes.multi_raw_view.borrow().clone().unwrap_or_default(),
                    ),
                ],
                "set-anchor" => {
                    let anchor = wire_json::arg(request, "anchor");
                    boxes.main_anchor.set(if anchor.is_empty() {
                        None
                    } else {
                        anchor.parse().ok()
                    });
                    vec![]
                }
                _ => vec![],
            });
            (true, out)
        }
        rust_exports::OP_CAPABILITIES => {
            let action = wire_json::arg(request, "action");
            let name = wire_json::arg(request, "name");
            let out = match action.as_str() {
                "names" => vec![(
                    "names".to_string(),
                    capabilities::capability_names().join(" "),
                )],
                "of" => match capabilities::capability_of(&name) {
                    Some(cap) => vec![
                        ("found".to_string(), "1".to_string()),
                        (
                            "mutating".to_string(),
                            if cap.mutating { "1" } else { "0" }.to_string(),
                        ),
                        ("description".to_string(), cap.description.to_string()),
                    ],
                    None => vec![("found".to_string(), "0".to_string())],
                },
                "agrees" => vec![(
                    "answer".to_string(),
                    if capabilities::declaration_agrees(&name) {
                        "1"
                    } else {
                        "0"
                    }
                    .to_string(),
                )],
                "honest" => vec![(
                    "name".to_string(),
                    capabilities::declaration_honest().unwrap_or("").to_string(),
                )],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_RAISE_ERROR => {
            let record = raise_shared::ErrorRecord::new(
                wire_json::arg(request, "kind"),
                wire_json::arg(request, "who"),
                wire_json::arg(request, "where"),
                wire_json::arg(request, "what"),
                wire_json::arg(request, "todo"),
            );
            match raise_shared::raise_error::<String>(record) {
                Ok(text) => (true, vec![("text".to_string(), text)]),
                Err(error) => (
                    false,
                    vec![
                        ("kind".to_string(), error.cause().kind.clone()),
                        ("what".to_string(), error.cause().what.clone()),
                        (
                            "what_to_do".to_string(),
                            error.cause().what_to_do.clone(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_DIRECTORIES => {
            let action = wire_json::arg(request, "action");
            let answer = |result: Result<std::path::PathBuf, directories_shared::EditorError>| {
                match result {
                    Ok(path) => (
                        true,
                        vec![("path".to_string(), path.to_string_lossy().into_owned())],
                    ),
                    Err(error) => (
                        false,
                        vec![
                            ("kind".to_string(), error.code().to_string()),
                            ("what".to_string(), error.to_string()),
                            ("what_to_do".to_string(), error.hint.clone()),
                        ],
                    ),
                }
            };
            match action.as_str() {
                "home" => answer(directories_shared::home_dir()),
                "config" => answer(directories_shared::config_dir()),
                "state" => answer(directories_shared::state_dir()),
                "cache" => answer(directories_shared::cache_dir()),
                "crate" => answer(directories_shared::crate_dir()),
                "target" => answer(directories_shared::target_dir()),
                "git" => answer(directories_shared::git_bin()),
                "racket" => answer(directories_shared::racket_bin()),
                "hot-path" => answer(directories_shared::hot_path_bin()),
                "journal-path" => {
                    let path = wire_json::arg(request, "path");
                    answer(directories_shared::journal_path_for(std::path::Path::new(
                        &path,
                    )))
                }
                "ensure-dir" => {
                    let dir = wire_json::arg(request, "dir");
                    answer(directories_shared::ensure_dir(std::path::Path::new(&dir)))
                }
                _ => (true, vec![]),
            }
        }
        rust_exports::OP_PRINT_CONSOLE => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "format" => vec![(
                    "format".to_string(),
                    match print_console_shared::output_format() {
                        print_console_shared::OutputFormat::Sexp => "sexp".to_string(),
                        print_console_shared::OutputFormat::Json => "json".to_string(),
                    },
                )],
                "set-format" => {
                    let format = match wire_json::arg(request, "format").as_str() {
                        "json" => print_console_shared::OutputFormat::Json,
                        _ => print_console_shared::OutputFormat::Sexp,
                    };
                    print_console_shared::set_output_format(format);
                    vec![]
                }
                "event" => {
                    let text = |name: &str| {
                        print_console_shared::Value::Str(wire_json::arg(request, name))
                    };
                    let ended = wire_json::arg(request, "ended");
                    let duration = wire_json::arg(request, "duration-ms");
                    let event = print_console_shared::Event {
                        kind: wire_json::arg(request, "kind"),
                        who: text("who"),
                        why: text("why"),
                        started: text("started"),
                        ended: if ended.is_empty() {
                            None
                        } else {
                            Some(print_console_shared::Value::Str(ended))
                        },
                        duration_ms: if duration.is_empty() {
                            None
                        } else {
                            Some(print_console_shared::Value::Str(duration))
                        },
                        data: text("data"),
                        redacted: wire_json::arg(request, "redacted") == "1",
                    };
                    let format = match wire_json::arg(request, "format").as_str() {
                        "json" => print_console_shared::OutputFormat::Json,
                        "sexp" => print_console_shared::OutputFormat::Sexp,
                        _ => print_console_shared::output_format(),
                    };
                    vec![(
                        "text".to_string(),
                        print_console_shared::event_to_string(&event, format),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_KEYBOARD => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "hex" => {
                    let bytes = input::from_hex(&wire_json::arg(request, "bytes"));
                    vec![("hex".to_string(), keyboard::bytes_to_hex(&bytes))]
                }
                "unhex" => {
                    let hex = wire_json::arg(request, "hex");
                    let bytes = keyboard::hex_to_bytes(&hex);
                    vec![(
                        "bytes".to_string(),
                        bytes
                            .iter()
                            .map(|byte| match byte {
                                Some(byte) => byte.to_string(),
                                None => String::new(),
                            })
                            .collect::<Vec<_>>()
                            .join(","),
                    )]
                }
                "text-key" => vec![(
                    "answer".to_string(),
                    if keyboard::text_key(&wire_json::arg(request, "key")) {
                        "1"
                    } else {
                        "0"
                    }
                    .to_string(),
                )],
                "route" => {
                    let (layer, binding) = keyboard::route_of_key::<()>(
                        &wire_json::arg(request, "key"),
                        &(),
                        &wire_json::arg(request, "layer"),
                    );
                    vec![
                        ("layer".to_string(), layer),
                        ("binding".to_string(), binding),
                    ]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_BAR_MENU => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "kname" => vec![(
                    "text".to_string(),
                    bar_menu::kname(&wire_json::arg(request, "s")),
                )],
                "kseq" => vec![(
                    "text".to_string(),
                    bar_menu::kseq(&wire_json::arg(request, "s")),
                )],
                "cell-pad" => {
                    let n = wire_json::arg(request, "n")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(0);
                    vec![(
                        "text".to_string(),
                        bar_menu::cell_pad(&wire_json::arg(request, "s"), n),
                    )]
                }
                "layers" => vec![(
                    "names".to_string(),
                    bar_menu::editor_layers().join(" "),
                )],
                "keys-of" => {
                    let layer = wire_json::arg(request, "layer");
                    let bindings: Vec<String> = bar_menu::keys_of(&layer)
                        .iter()
                        .map(|(key, command)| format!("{}\t{}", key, command))
                        .collect();
                    vec![("keys".to_string(), bindings.join("\n"))]
                }
                "mode-label" => vec![(
                    "text".to_string(),
                    bar_menu::mode_label(&wire_json::arg(request, "layer")).to_string(),
                )],
                "enter-key" => vec![(
                    "text".to_string(),
                    bar_menu::enter_key(&wire_json::arg(request, "layer")),
                )],
                "kind-filter" => vec![("text".to_string(), bar_menu::kind_filter().to_string())],
                "set-kind-filter" => {
                    let value: &'static str =
                        Box::leak(wire_json::arg(request, "value").into_boxed_str());
                    bar_menu::set_kind_filter(value);
                    vec![("text".to_string(), bar_menu::kind_filter().to_string())]
                }
                "menu-text" => {
                    let pending = lines_of(&wire_json::arg(request, "pending"));
                    let width = wire_json::arg(request, "width")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(0);
                    vec![(
                        "text".to_string(),
                        bar_menu::menu_text(
                            &wire_json::arg(request, "layer"),
                            &pending,
                            width,
                        ),
                    )]
                }
                "grid" => {
                    let headers = lines_of(&wire_json::arg(request, "headers"));
                    let rows: Vec<Vec<String>> = wire_json::arg(request, "rows")
                        .lines()
                        .map(|line| line.split('\t').map(|cell| cell.to_string()).collect())
                        .collect();
                    vec![(
                        "text".to_string(),
                        bar_menu::grid(
                            &wire_json::arg(request, "title"),
                            &headers,
                            &rows,
                        )
                        .join("\n"),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_LAYOUT_TREE => {
            let action = wire_json::arg(request, "action");
            let ids = lines_of(&wire_json::arg(request, "ids"));
            if ids.is_empty() {
                return (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-ids".to_string()),
                        ("what".to_string(), "a layout needs at least one tab".to_string()),
                        ("what_to_do".to_string(), "give ids, one per line".to_string()),
                    ],
                );
            }
            let direction = layout_direction(&wire_json::arg(request, "direction"));
            let mut state = layout_tree::layout_new(ids[0].clone());
            for id in &ids[1..] {
                state = layout_tree::layout_split(&state, id.clone(), direction);
            }
            let out = match action.as_str() {
                "split" => {
                    let new_id = wire_json::arg(request, "new-id");
                    state = layout_tree::layout_split(&state, new_id, direction);
                    layout_tree_facts(&state)
                }
                "close" => layout_tree_facts(&layout_tree::layout_close(&state)),
                "focus" => layout_tree_facts(&layout_tree::layout_focus(&state, direction)),
                "move" => layout_tree_facts(&layout_tree::layout_move(&state, direction)),
                "cycle-size" => layout_tree_facts(&layout_tree::layout_cycle_size(&state)),
                "focus-id" => {
                    let id = wire_json::arg(request, "id");
                    layout_tree_facts(&layout_tree::layout_focus_id(&state, &id))
                }
                "set-direction" => {
                    layout_tree_facts(&layout_tree::layout_set_direction(&state, direction))
                }
                "ids" => vec![(
                    "ids".to_string(),
                    layout_tree::layout_tab_ids(&state).join(" "),
                )],
                "rects" => layout_tree_rects(
                    &state,
                    &wire_json::arg(request, "width"),
                    &wire_json::arg(request, "height"),
                ),
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_SPLIT_LAYOUT => {
            let action = wire_json::arg(request, "action");
            let ids = lines_of(&wire_json::arg(request, "ids"));
            if ids.is_empty() {
                return (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-ids".to_string()),
                        ("what".to_string(), "a split layout needs at least one pane".to_string()),
                        ("what_to_do".to_string(), "give ids, one per line".to_string()),
                    ],
                );
            }
            let direction = split_direction(&wire_json::arg(request, "direction"));
            let mut tree = split_layout_from_ids(&ids, direction);
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<i32>()
                .unwrap_or(100);
            let height = wire_json::arg(request, "height")
                .trim()
                .parse::<i32>()
                .unwrap_or(30);
            let out = match action.as_str() {
                "ids" => vec![(
                    "ids".to_string(),
                    split_layout::split_layout_ids(&tree).join(" "),
                )],
                "rects" => split_layout_facts(&tree, width, height),
                "split" => {
                    let focus = wire_json::arg(request, "focus");
                    let new_id = wire_json::arg(request, "new-id");
                    tree = split_layout::split_layout_split(tree, &focus, &new_id, direction);
                    split_layout_facts(&tree, width, height)
                }
                "close" => {
                    let id = wire_json::arg(request, "id");
                    match split_layout::split_layout_close(tree, &id) {
                        Some(closed) => split_layout_facts(&closed, width, height),
                        None => {
                            return (
                                false,
                                vec![
                                    ("kind".to_string(), "err-last-pane".to_string()),
                                    (
                                        "what".to_string(),
                                        "the last pane cannot be closed".to_string(),
                                    ),
                                    (
                                        "what_to_do".to_string(),
                                        "keep at least one pane in the layout".to_string(),
                                    ),
                                ],
                            );
                        }
                    }
                }
                "resize" => {
                    let axis = split_axis(&wire_json::arg(request, "axis"));
                    let delta = wire_json::arg(request, "delta")
                        .trim()
                        .parse::<i32>()
                        .unwrap_or(0);
                    tree = split_layout::split_layout_resize(
                        tree,
                        &wire_json::arg(request, "id"),
                        axis,
                        delta,
                    );
                    split_layout_facts(&tree, width, height)
                }
                "swap" => {
                    tree = split_layout::split_layout_swap(
                        tree,
                        &wire_json::arg(request, "a"),
                        &wire_json::arg(request, "b"),
                    );
                    split_layout_facts(&tree, width, height)
                }
                "flip" => {
                    tree = split_layout::split_layout_flip(tree, &wire_json::arg(request, "id"));
                    split_layout_facts(&tree, width, height)
                }
                "turn" => {
                    tree = split_layout::split_layout_turn(tree, &wire_json::arg(request, "id"));
                    split_layout_facts(&tree, width, height)
                }
                "equalise" => split_layout_facts(
                    &split_layout::split_layout_equalise(tree),
                    width,
                    height,
                ),
                "neighbour" => {
                    let found = split_layout::split_layout_neighbour(
                        &tree,
                        &wire_json::arg(request, "id"),
                        direction,
                        width,
                        height,
                    );
                    vec![("id".to_string(), found.unwrap_or_default())]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_TABS_FOLDERS => {
            let action = wire_json::arg(request, "action");
            let file = wire_json::arg(request, "file");
            let root = wire_json::arg(request, "root");
            let path = std::path::Path::new(&file);
            let root_path = std::path::Path::new(&root);
            let out = match action.as_str() {
                "last" => vec![("text".to_string(), tabs_folders::tabs_last(path))],
                "parent" => vec![(
                    "text".to_string(),
                    tabs_folders::tabs_parent(path)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )],
                "labels" => vec![(
                    "labels".to_string(),
                    tabs_folders::tabs_labels(&lines_of(&wire_json::arg(request, "files")))
                        .join("\n"),
                )],
                "root" => vec![(
                    "text".to_string(),
                    tabs_folders::tabs_root(path).to_string_lossy().into_owned(),
                )],
                "project" => vec![(
                    "text".to_string(),
                    tabs_folders::tabs_project(path, root_path),
                )],
                "project-dir" => vec![(
                    "text".to_string(),
                    tabs_folders::tabs_project_dir(path, root_path)
                        .to_string_lossy()
                        .into_owned(),
                )],
                "dirs" => vec![(
                    "names".to_string(),
                    tabs_folders::tabs_dirs(path).join("\n"),
                )],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_INPUT_KEYS => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "decode" => {
                    let bytes = input::from_hex(&wire_json::arg(request, "bytes"));
                    match input_keys::decode(&bytes) {
                        Some(key) => vec![
                            ("name".to_string(), key.name),
                            ("length".to_string(), key.length.to_string()),
                        ],
                        None => vec![
                            ("name".to_string(), String::new()),
                            ("length".to_string(), "0".to_string()),
                        ],
                    }
                }
                "decode-csi" => {
                    match input_keys::decode_csi(&wire_json::arg(request, "body")) {
                        Some(key) => vec![
                            ("name".to_string(), key.name),
                            ("length".to_string(), key.length.to_string()),
                        ],
                        None => vec![],
                    }
                }
                "encode" => {
                    let name = wire_json::arg(request, "name");
                    match input_keys::encode(&name) {
                        Some(bytes) => vec![("bytes".to_string(), input::to_hex(&bytes))],
                        None => {
                            return (
                                false,
                                vec![
                                    ("kind".to_string(), "err-unknown-key".to_string()),
                                    (
                                        "what".to_string(),
                                        format!("there is no key named {}", name),
                                    ),
                                    (
                                        "what_to_do".to_string(),
                                        "ask for a key the encoder knows".to_string(),
                                    ),
                                ],
                            );
                        }
                    }
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_LOCKS => {
            let action = wire_json::arg(request, "action");
            let target = wire_json::arg(request, "target");
            match action.as_str() {
                "path" => (
                    true,
                    vec![(
                        "path".to_string(),
                        locks::lock_path_for(&target).to_string_lossy().into_owned(),
                    )],
                ),
                "with" => match locks::with_lock(&target, || ()) {
                    Ok(()) => (true, vec![("locked".to_string(), "1".to_string())]),
                    Err(error) => (
                        false,
                        vec![
                            ("kind".to_string(), error.kind.to_string()),
                            ("what".to_string(), error.to_string()),
                            ("what_to_do".to_string(), error.suggestion.clone()),
                        ],
                    ),
                },
                _ => (true, vec![]),
            }
        }
        rust_exports::OP_CANCEL => {
            let action = wire_json::arg(request, "action");
            let who = wire_json::arg(request, "who");
            let what = wire_json::arg(request, "what");
            let token = cancel::new_cancel_token();
            let closed = |token: &cancel::CancelToken| {
                vec![(
                    "closed".to_string(),
                    if token.closed() { "1" } else { "0" }.to_string(),
                )]
            };
            let out = match action.as_str() {
                "new" => closed(&token),
                "cancel" => {
                    cancel::cancel(&token);
                    closed(&token)
                }
                "check" => match cancel::check_cancel(&token, &who, &what) {
                    Ok(()) => vec![("answer".to_string(), "1".to_string())],
                    Err(error) => vec![
                        ("answer".to_string(), "0".to_string()),
                        ("text".to_string(), error.to_string()),
                    ],
                },
                "check-cancelled" => {
                    cancel::cancel(&token);
                    match cancel::check_cancel(&token, &who, &what) {
                        Ok(()) => vec![("answer".to_string(), "1".to_string())],
                        Err(error) => vec![
                            ("answer".to_string(), "0".to_string()),
                            ("text".to_string(), error.to_string()),
                            (
                                "kind".to_string(),
                                cancel::CancelError::KIND.to_string(),
                            ),
                        ],
                    }
                }
                "await-cancelled" => {
                    cancel::cancel(&token);
                    cancel::await_cancel(&token);
                    closed(&token)
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_STOP_SWITCH => {
            let action = wire_json::arg(request, "action");
            let dir = wire_json::arg(request, "dir");
            let path = std::path::Path::new(&dir);
            let out = match action.as_str() {
                "stopped" => vec![(
                    "answer".to_string(),
                    if stop_switch::stopped(path) { "1" } else { "0" }.to_string(),
                )],
                "throw" => match stop_switch::throw_switch(path) {
                    Ok(value) => vec![(
                        "answer".to_string(),
                        if value { "1" } else { "0" }.to_string(),
                    )],
                    Err(why) => {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-no-stop".to_string()),
                                ("what".to_string(), why.to_string()),
                                (
                                    "what_to_do".to_string(),
                                    "check the state directory and its permissions".to_string(),
                                ),
                            ],
                        );
                    }
                },
                "clear" => match stop_switch::clear_switch(path) {
                    Ok(value) => vec![(
                        "answer".to_string(),
                        if value { "1" } else { "0" }.to_string(),
                    )],
                    Err(why) => {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-no-stop".to_string()),
                                ("what".to_string(), why.to_string()),
                                (
                                    "what_to_do".to_string(),
                                    "check the state directory and its permissions".to_string(),
                                ),
                            ],
                        );
                    }
                },
                "file" => vec![(
                    "path".to_string(),
                    stop_switch::stop_file(path).to_string_lossy().into_owned(),
                )],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_TERMINAL => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "size" => {
                    let (columns, rows) = terminal::terminal_size();
                    vec![
                        ("columns".to_string(), columns.to_string()),
                        ("rows".to_string(), rows.to_string()),
                    ]
                }
                "forget-size" => {
                    terminal::size_forget();
                    vec![]
                }
                "settings-file" => vec![(
                    "path".to_string(),
                    terminal::settings_file().to_string_lossy().into_owned(),
                )],
                "saved-settings" => vec![(
                    "text".to_string(),
                    terminal::saved_settings().unwrap_or_default(),
                )],
                "current-settings" => {
                    vec![("text".to_string(), terminal::current_settings())]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_PLUGIN_MANIFEST => {
            let action = wire_json::arg(request, "action");
            let text = wire_json::arg(request, "manifest");
            let field = wire_json::arg(request, "field");
            let parsed = manifest::parse_json(&text).ok();
            let object = match &parsed {
                Some(manifest::JsonValue::Object(map)) => Some(map.clone()),
                _ => None,
            };
            let out = match action.as_str() {
                "fields" => vec![(
                    "fields".to_string(),
                    manifest::MANIFEST_FIELDS.join(" "),
                )],
                "path" => vec![(
                    "path".to_string(),
                    manifest::manifest_path(&wire_json::arg(request, "name"))
                        .to_string_lossy()
                        .into_owned(),
                )],
                "names" => vec![("names".to_string(), manifest::plugin_names().join("\n"))],
                "name-of" => vec![(
                    "name".to_string(),
                    manifest::plugin_name_of(std::path::Path::new(&wire_json::arg(
                        request, "path",
                    ))),
                )],
                "parse" => match &parsed {
                    Some(manifest::JsonValue::Object(map)) => {
                        let keys: Vec<String> = map.keys().cloned().collect();
                        vec![
                            ("kind".to_string(), "object".to_string()),
                            ("keys".to_string(), keys.join(" ")),
                        ]
                    }
                    Some(other) => vec![("kind".to_string(), format!("{:?}", other))],
                    None => {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-json".to_string()),
                                (
                                    "what".to_string(),
                                    manifest::parse_json(&text)
                                        .err()
                                        .map(|error| error.to_string())
                                        .unwrap_or_default(),
                                ),
                                ("what_to_do".to_string(), "give one JSON value".to_string()),
                            ],
                        );
                    }
                },
                "missing" => vec![(
                    "fields".to_string(),
                    manifest::manifest_missing(object.as_ref()).join(" "),
                )],
                "field-ok" => {
                    let answer = object
                        .as_ref()
                        .map(|map| manifest::manifest_field_ok(map, &field))
                        .unwrap_or(false);
                    vec![(
                        "answer".to_string(),
                        if answer { "1" } else { "0" }.to_string(),
                    )]
                }
                "read" => {
                    let path = wire_json::arg(request, "path");
                    vec![(
                        "found".to_string(),
                        if manifest::read_manifest_file(&path).is_some() {
                            "1"
                        } else {
                            "0"
                        }
                        .to_string(),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_ADAPTER => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "redact" => vec![(
                    "text".to_string(),
                    adapter::redact_text(&wire_json::arg(request, "text")),
                )],
                "refusal" => {
                    let refusal = adapter::refusal(&wire_json::arg(request, "what"));
                    vec![
                        ("kind".to_string(), refusal.kind.to_string()),
                        ("who".to_string(), refusal.who.to_string()),
                        ("what".to_string(), refusal.what),
                        ("what_to_do".to_string(), refusal.what_to_do.to_string()),
                    ]
                }
                "boundary-version" => vec![(
                    "text".to_string(),
                    adapter::boundary_version().to_string(),
                )],
                "state-dir" => vec![(
                    "path".to_string(),
                    adapter::state_dir().to_string_lossy().into_owned(),
                )],
                "session-file" => vec![(
                    "path".to_string(),
                    adapter::session_file().to_string_lossy().into_owned(),
                )],
                "read-handle" => match adapter::read_handle() {
                    Ok(handle) => vec![(
                        "handle".to_string(),
                        handle.map(|handle| handle.into_inner()).unwrap_or_default(),
                    )],
                    Err(why) => {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-no-handle".to_string()),
                                ("what".to_string(), why.to_string()),
                                (
                                    "what_to_do".to_string(),
                                    "check the state directory and its permissions".to_string(),
                                ),
                            ],
                        );
                    }
                },
                "write-handle" => {
                    let handle = adapter::Handle::new(wire_json::arg(request, "handle"));
                    if let Err(why) = adapter::write_handle(&handle) {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-no-handle".to_string()),
                                ("what".to_string(), why.to_string()),
                                (
                                    "what_to_do".to_string(),
                                    "check the state directory and its permissions".to_string(),
                                ),
                            ],
                        );
                    }
                    vec![]
                }
                "forget-handle" => {
                    if let Err(why) = adapter::forget_handle() {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-no-handle".to_string()),
                                ("what".to_string(), why.to_string()),
                                (
                                    "what_to_do".to_string(),
                                    "check the state directory and its permissions".to_string(),
                                ),
                            ],
                        );
                    }
                    vec![]
                }
                "stopped" => vec![(
                    "answer".to_string(),
                    if adapter::stopped() { "1" } else { "0" }.to_string(),
                )],
                "set-stopped" => {
                    adapter::set_stopped(wire_json::arg(request, "value") == "1");
                    vec![(
                        "answer".to_string(),
                        if adapter::stopped() { "1" } else { "0" }.to_string(),
                    )]
                }
                "decision" => {
                    let decision = if wire_json::arg(request, "answer") == "deny" {
                        adapter::Decision::deny()
                    } else {
                        adapter::Decision::allow()
                    };
                    vec![("text".to_string(), decision.as_str().to_string())]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_FINDER => {
            let action = wire_json::arg(request, "action");
            let file = wire_json::arg(request, "file");
            let root = wire_json::arg(request, "root");
            let out = match action.as_str() {
                "preview-path" => vec![(
                    "path".to_string(),
                    finder::preview_path().to_string_lossy().into_owned(),
                )],
                "script" => vec![(
                    "text".to_string(),
                    finder::finder_script(
                        &wire_json::arg(request, "scope"),
                        &wire_json::arg(request, "kind"),
                    ),
                )],
                "parse-pick" => {
                    let dir = wire_json::arg(request, "dir");
                    let (path, line) = finder::parse_pick(
                        std::path::Path::new(&dir),
                        &wire_json::arg(request, "text"),
                    );
                    vec![
                        ("path".to_string(), path.to_string_lossy().into_owned()),
                        (
                            "line".to_string(),
                            line.map(|line| line.to_string()).unwrap_or_default(),
                        ),
                    ]
                }
                "line-start" => {
                    let n = wire_json::arg(request, "n")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(0);
                    vec![(
                        "at".to_string(),
                        finder::line_start_offset(&wire_json::arg(request, "text"), n)
                            .to_string(),
                    )]
                }
                "scope-dir" => vec![(
                    "path".to_string(),
                    finder::scope_dir(
                        &wire_json::arg(request, "scope"),
                        &file,
                        std::path::Path::new(&root),
                    )
                    .to_string_lossy()
                    .into_owned(),
                )],
                "tabs-root" => vec![(
                    "path".to_string(),
                    finder::tabs_root(&file).to_string_lossy().into_owned(),
                )],
                "project-dir" => vec![(
                    "path".to_string(),
                    finder::tabs_project_dir(&file, std::path::Path::new(&root))
                        .to_string_lossy()
                        .into_owned(),
                )],
                "runfile-bin" => vec![(
                    "path".to_string(),
                    finder::runfile_bin(std::path::Path::new(&root))
                        .to_string_lossy()
                        .into_owned(),
                )],
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_UPDATE_BUILD => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "compile-jobs" => {
                    vec![("text".to_string(), update_build::compile_jobs())]
                }
                "home-dir" => vec![(
                    "path".to_string(),
                    update_build::home_dir().to_string_lossy().into_owned(),
                )],
                "stamp-path" => vec![(
                    "path".to_string(),
                    update_build::stamp_path().to_string_lossy().into_owned(),
                )],
                "real-lines" => vec![(
                    "lines".to_string(),
                    update_build::real_lines(&wire_json::arg(request, "text")).join("\n"),
                )],
                "sources-newer" => {
                    let root = wire_json::arg(request, "root");
                    vec![(
                        "answer".to_string(),
                        if update_build::sources_newer(std::path::Path::new(&root)) {
                            "1"
                        } else {
                            "0"
                        }
                        .to_string(),
                    )]
                }
                "touch-stamp" => {
                    let path = wire_json::arg(request, "path");
                    match update_build::touch_stamp(std::path::Path::new(&path)) {
                        Ok(()) => vec![],
                        Err(why) => {
                            return (
                                false,
                                vec![
                                    ("kind".to_string(), "err-no-stamp".to_string()),
                                    ("what".to_string(), why.to_string()),
                                    (
                                        "what_to_do".to_string(),
                                        "check the path and its permissions".to_string(),
                                    ),
                                ],
                            );
                        }
                    }
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_PINS => {
            let action = wire_json::arg(request, "action");
            let n = wire_json::arg(request, "n")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let out = match action.as_str() {
                "snapshot" => vec![(
                    "pins".to_string(),
                    pins::pins_snapshot()
                        .map(|list| pins_text(&list))
                        .unwrap_or_default(),
                )],
                "now" => vec![("pins".to_string(), pins_text(&pins::pins_now()))],
                "selection" => vec![("n".to_string(), pins::pin_sel().to_string())],
                "set-selection" => {
                    pins::set_pin_sel(n);
                    vec![]
                }
                "cur-start" => vec![("n".to_string(), start_text(pins::cur_start()))],
                "first-start" => vec![("n".to_string(), start_text(pins::first_start()))],
                "set-cur-start" => {
                    pins::set_cur_start(if wire_json::arg(request, "value").is_empty() {
                        None
                    } else {
                        Some(n)
                    });
                    vec![]
                }
                "set-first-start" => {
                    pins::set_first_start(if wire_json::arg(request, "value").is_empty() {
                        None
                    } else {
                        Some(n)
                    });
                    vec![]
                }
                "set" => {
                    let list = pins_from_text(&wire_json::arg(request, "pins"));
                    pins::set_pins(Some(list));
                    vec![]
                }
                "clear" => {
                    pins::set_pins(None);
                    vec![]
                }
                "placement" => {
                    let placement = pin_placement(&wire_json::arg(request, "placement"));
                    vec![("text".to_string(), placement.as_str().to_string())]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_BAR_COMMANDS => {
            let action = wire_json::arg(request, "action");
            let mut table: std::collections::HashMap<&'static str, bar_commands::Command> =
                std::collections::HashMap::new();
            bar_commands::register_commands(&mut table);
            let mut state = bar_commands::BarState {
                place: wire_json::arg(request, "place"),
                saved: wire_json::arg(request, "saved"),
                style: wire_json::arg(request, "style"),
                count: wire_json::arg(request, "count")
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0),
                order: lines_of(&wire_json::arg(request, "order")),
                places: lines_of(&wire_json::arg(request, "places")),
                focus_on: wire_json::arg(request, "focus") == "1",
            };
            let mut session = bar_commands::Session::new();
            session.set_layer(&wire_json::arg(request, "layer"));
            let words = lines_of(&wire_json::arg(request, "words"));
            let word_refs: Vec<&str> = words.iter().map(|word| word.as_str()).collect();
            match table.get(action.as_str()).copied() {
                Some(command) => {
                    let (ok, message) = command(&mut state, &mut session, &word_refs);
                    (
                        true,
                        vec![
                            (
                                "ok".to_string(),
                                if ok { "1" } else { "0" }.to_string(),
                            ),
                            ("message".to_string(), message),
                            ("layer".to_string(), session.layer().to_string()),
                            ("place".to_string(), state.place.clone()),
                            ("saved".to_string(), state.saved.clone()),
                            ("style".to_string(), state.style.clone()),
                            ("count".to_string(), state.count.to_string()),
                            ("order".to_string(), state.order.join(" ")),
                            ("places".to_string(), state.places.join(" ")),
                            (
                                "focus".to_string(),
                                if state.focus_on { "1" } else { "0" }.to_string(),
                            ),
                        ],
                    )
                }
                None => (
                    false,
                    vec![
                        (
                            "kind".to_string(),
                            "err-unknown-command".to_string(),
                        ),
                        (
                            "what".to_string(),
                            format!("there is no bar command named {}", action),
                        ),
                        (
                            "what_to_do".to_string(),
                            "ask for a command register_commands knows".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_BLOCK_EDIT => {
            let raw = wire_json::arg(request, "text");
            let number = |name: &str| {
                wire_json::arg(request, name)
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0)
            };
            let block = blocks_edit::Block {
                name: wire_json::arg(request, "name"),
                start: number("start"),
                end: number("end"),
            };
            let first = blocks_edit::blockview_first_content(&raw, &block);
            match blocks_edit::blockview_content(&raw, &block) {
                Some((lo, hi)) => (
                    true,
                    vec![
                        ("first".to_string(), first.to_string()),
                        ("start".to_string(), lo.to_string()),
                        ("end".to_string(), hi.to_string()),
                    ],
                ),
                None => (
                    true,
                    vec![
                        ("first".to_string(), first.to_string()),
                        ("start".to_string(), String::new()),
                        ("end".to_string(), String::new()),
                    ],
                ),
            }
        }
        rust_exports::OP_HTTP => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "header-value" => {
                    let headers = lines_of(&wire_json::arg(request, "headers"))
                        .iter()
                        .filter_map(|line| line.split_once(':'))
                        .map(|(name, value)| {
                            (name.trim().to_string(), value.trim().to_string())
                        })
                        .collect::<Vec<_>>();
                    vec![(
                        "value".to_string(),
                        http::header_value(&headers, &wire_json::arg(request, "name"))
                            .unwrap_or("")
                            .to_string(),
                    )]
                }
                "byte-reader" => {
                    let text = wire_json::arg(request, "text");
                    let mut reader = http::ByteReader::new(text.as_bytes());
                    let size = wire_json::arg(request, "size")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(0);
                    let mut out = Vec::new();
                    if let Some(line) = reader.line() {
                        out.push(("line".to_string(), line));
                    }
                    if size > 0 {
                        out.push(("bytes".to_string(), reader.bytes(size)));
                    }
                    out.push(("rest".to_string(), reader.rest()));
                    out
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_COMMANDS_EDIT => {
            let action = wire_json::arg(request, "action");
            let host = commands_edit::Host::new(std::io::empty(), Vec::new());
            let mut session =
                commands_edit::Session::new(host).with_text(wire_json::arg(request, "text"));
            session.set_session_file(wire_json::arg(request, "file"));
            session.set_session_journal(wire_json::arg(request, "journal"));
            let point = wire_json::arg(request, "point")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            session.move_to(point);
            let words = lines_of(&wire_json::arg(request, "words"));
            let result = match action.as_str() {
                "insert-words" => {
                    Some(commands_edit::command_insert_words(&mut session, &words))
                }
                "save" => Some(commands_edit::command_save(&mut session, &words)),
                "journal" => Some(commands_edit::command_journal(&mut session, &words)),
                "replay" => Some(commands_edit::command_replay(&session, &words)),
                "move-up" => Some(commands_edit::command_move_up(&mut session, &words)),
                "move-down" => Some(commands_edit::command_move_down(&mut session, &words)),
                "move-left" => Some(commands_edit::command_move_left(&mut session, &words)),
                "move-right" => Some(commands_edit::command_move_right(&mut session, &words)),
                "type" => Some(commands_edit::command_type(&mut session, &words)),
                "delete" => Some(commands_edit::command_delete(&mut session, &words)),
                "select" => Some(commands_edit::command_select(&mut session, &words)),
                _ => None,
            };
            let (ok, message) = result.unwrap_or((true, String::new()));
            let region = session.the_selection();
            (
                true,
                vec![
                    (
                        "ok".to_string(),
                        if ok { "1" } else { "0" }.to_string(),
                    ),
                    ("message".to_string(), message),
                    ("text".to_string(), session.text().to_string()),
                    ("point".to_string(), session.the_point().to_string()),
                    ("layer".to_string(), session.the_layer().to_string()),
                    ("start".to_string(), region.bounds().0.to_string()),
                    ("end".to_string(), region.bounds().1.to_string()),
                ],
            )
        }
        rust_exports::OP_COMMANDS_PAGE => {
            let action = wire_json::arg(request, "action");
            let text = wire_json::arg(request, "text");
            if action == "page" {
                let page = commands_page::Page::parse(&text);
                return (
                    true,
                    vec![
                        ("blocks".to_string(), page.blocks_text()),
                        ("faults".to_string(), page.faults_text()),
                    ],
                );
            }
            let file = wire_json::arg(request, "file");
            let point = wire_json::arg(request, "point")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let mut session =
                commands_page::Session::new(file, commands_page::Journal::new());
            session.move_to(point);
            let words = lines_of(&wire_json::arg(request, "words"));
            let (ok, message) = match action.as_str() {
                "blocks" => commands_page::command_blocks(&session, &words),
                "block" => commands_page::command_block(&session, &words),
                "check" => commands_page::command_check(&session, &words),
                "next-block" => commands_page::command_next_block(&mut session, &words),
                "block-end" => commands_page::command_block_end(&mut session, &words),
                "kind" => commands_page::command_kind(&session, &words),
                _ => (true, String::new()),
            };
            (
                true,
                vec![
                    (
                        "ok".to_string(),
                        if ok { "1" } else { "0" }.to_string(),
                    ),
                    ("message".to_string(), message),
                ],
            )
        }
        rust_exports::OP_SEND_BUNDLE => {
            let range_start = wire_json::arg(request, "range-start");
            let range_end = wire_json::arg(request, "range-end");
            let range = if range_start.is_empty() || range_end.is_empty() {
                None
            } else {
                Some((
                    range_start.trim().parse::<usize>().unwrap_or(0),
                    range_end.trim().parse::<usize>().unwrap_or(0),
                ))
            };
            let point = wire_json::arg(request, "point")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            match send::Bundle::make(
                &wire_json::arg(request, "editor"),
                &wire_json::arg(request, "surface"),
                &wire_json::arg(request, "target"),
                &wire_json::arg(request, "selection"),
                &wire_json::arg(request, "file"),
                point,
                range,
                &wire_json::arg(request, "why"),
            ) {
                Some(bundle) => (
                    true,
                    vec![
                        ("target".to_string(), bundle.target().to_string()),
                        ("why".to_string(), bundle.why().to_string()),
                        ("lines".to_string(), bundle.lines().join("\n")),
                    ],
                ),
                None => (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-why".to_string()),
                        (
                            "what".to_string(),
                            "a send without a reason is pointless".to_string(),
                        ),
                        (
                            "what_to_do".to_string(),
                            "say why the bundle is sent".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_SHADOW => (
            true,
            vec![(
                "text".to_string(),
                shadow::shadow_key(&wire_json::arg(request, "full")),
            )],
        ),
        rust_exports::OP_GUTTERVIEW => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "mark-of" => {
                    let hunks = lines_of(&wire_json::arg(request, "hunks"))
                        .iter()
                        .filter_map(|line| {
                            let mut parts = line.split('\t');
                            let start = parts.next()?.parse::<i64>().ok()?;
                            let end = parts.next()?.parse::<i64>().ok()?;
                            Some(gutterview::Hunk::new(
                                start,
                                end,
                                parts.next().unwrap_or(""),
                            ))
                        })
                        .collect::<Vec<_>>();
                    let lo = wire_json::arg(request, "lo")
                        .trim()
                        .parse::<i64>()
                        .unwrap_or(0);
                    let hi = wire_json::arg(request, "hi")
                        .trim()
                        .parse::<i64>()
                        .unwrap_or(0);
                    vec![(
                        "mark".to_string(),
                        gutterview::mark_of(&hunks, lo, hi).unwrap_or_default(),
                    )]
                }
                "is-leaf" => {
                    let blocks = lines_of(&wire_json::arg(request, "blocks"))
                        .iter()
                        .enumerate()
                        .map(|(index, line)| {
                            let mut parts = line.split('\t');
                            let start = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                            let end = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                            gutterview::Block {
                                name: parts.next().unwrap_or("").to_string(),
                                start,
                                end,
                                start_line: index as i64 + 1,
                                end_line: index as i64 + 1,
                            }
                        })
                        .collect::<Vec<_>>();
                    let index = wire_json::arg(request, "index")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(0);
                    let block = blocks.get(index).cloned().unwrap_or(gutterview::Block {
                        name: String::new(),
                        start: 0,
                        end: 0,
                        start_line: 0,
                        end_line: 0,
                    });
                    vec![(
                        "answer".to_string(),
                        if gutterview::is_leaf(&blocks, &block) {
                            "1"
                        } else {
                            "0"
                        }
                        .to_string(),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_UNDO => {
            let file = wire_json::arg(request, "file");
            let mut undo_state = undo::Undo::default();
            undo::init(&mut undo_state);
            let mut session = undo::Session::new(file);
            session.text = wire_json::arg(request, "text");
            session.point = wire_json::arg(request, "point")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let layer = wire_json::arg(request, "layer");
            if !layer.is_empty() {
                session.layer = layer;
            }
            let words = lines_of(&wire_json::arg(request, "words"));
            let name = wire_json::arg(request, "action");
            let (ok, message) =
                undo::undo_run(&mut undo_state, &mut session, &name, &words);
            (
                true,
                vec![
                    (
                        "ok".to_string(),
                        if ok { "1" } else { "0" }.to_string(),
                    ),
                    ("message".to_string(), message),
                    ("text".to_string(), session.text.clone()),
                    ("point".to_string(), session.point.to_string()),
                    ("layer".to_string(), session.layer.clone()),
                    (
                        "unsaved".to_string(),
                        if session.unsaved { "1" } else { "0" }.to_string(),
                    ),
                    (
                        "active".to_string(),
                        if undo_state.active { "1" } else { "0" }.to_string(),
                    ),
                    ("top".to_string(), undo_state.top.clone().unwrap_or_default()),
                    ("cur".to_string(), undo_state.cur.clone().unwrap_or_default()),
                    ("diff".to_string(), undo_state.diff.join("\n")),
                ],
            )
        }
        rust_exports::OP_BAKE => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "write" => {
                    let path = wire_json::arg(request, "path");
                    match bake::write_baked_module(
                        std::path::Path::new(&path),
                        &wire_json::arg(request, "tables"),
                    ) {
                        Ok(()) => vec![("path".to_string(), path)],
                        Err(why) => {
                            return (
                                false,
                                vec![
                                    ("kind".to_string(), "err-no-bake".to_string()),
                                    ("what".to_string(), why.to_string()),
                                    (
                                        "what_to_do".to_string(),
                                        "check the path and its permissions".to_string(),
                                    ),
                                ],
                            );
                        }
                    }
                }
                "rust" => match bake::bake_rust() {
                    Ok(result) => vec![
                        ("binary".to_string(), result.binary),
                        (
                            "good".to_string(),
                            if result.good { "1" } else { "0" }.to_string(),
                        ),
                        ("ms".to_string(), result.ms.to_string()),
                        ("log".to_string(), result.log),
                    ],
                    Err(why) => {
                        return (
                            false,
                            vec![
                                ("kind".to_string(), "err-no-bake".to_string()),
                                ("what".to_string(), why.to_string()),
                                (
                                    "what_to_do".to_string(),
                                    "check the build directory".to_string(),
                                ),
                            ],
                        );
                    }
                },
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_LEAN => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "here" => vec![(
                    "path".to_string(),
                    lean::here()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )],
                "session" => {
                    let session = lean::Session::new(
                        wire_json::arg(request, "file"),
                        wire_json::arg(request, "journal"),
                    );
                    session.set_words(lines_of(&wire_json::arg(request, "words")));
                    vec![
                        ("words".to_string(), session.words().join(" ")),
                        (
                            "quit".to_string(),
                            if session.should_quit() { "1" } else { "0" }.to_string(),
                        ),
                    ]
                }
                "quit" => {
                    let session = lean::Session::new(
                        wire_json::arg(request, "file"),
                        wire_json::arg(request, "journal"),
                    );
                    session.quit();
                    vec![(
                        "quit".to_string(),
                        if session.should_quit() { "1" } else { "0" }.to_string(),
                    )]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_MULTI_DRAW => {
            let blocks: Vec<multi_draw::Block> =
                lines_of(&wire_json::arg(request, "blocks"))
                    .iter()
                    .filter_map(|line| {
                        let mut parts = line.split('\t');
                        let start = parts.next()?.parse::<usize>().ok()?;
                        let end = parts.next()?.parse::<usize>().ok()?;
                        Some(multi_draw::Block::new(start, end))
                    })
                    .collect();
            let ranges: std::collections::HashMap<usize, String> =
                lines_of(&wire_json::arg(request, "ranges"))
                    .iter()
                    .filter_map(|line| {
                        let (start, value) = line.split_once('\t')?;
                        Some((start.parse::<usize>().ok()?, value.to_string()))
                    })
                    .collect();
            let extras: Vec<multi_draw::Cursor> =
                lines_of(&wire_json::arg(request, "cursors"))
                    .iter()
                    .filter_map(|line| {
                        let mut parts = line.split('\t');
                        let pos = parts.next()?.parse::<usize>().ok()?;
                        let anchor = parts.next().and_then(|v| v.parse::<usize>().ok());
                        Some(multi_draw::Cursor { pos, anchor })
                    })
                    .collect();
            let state = multi_draw::CursorState::new(
                wire_json::arg(request, "anchor")
                    .trim()
                    .parse::<usize>()
                    .ok(),
                extras,
            );
            let point = wire_json::arg(request, "point")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let lit = multi_draw::multi_lit(&blocks, &ranges, point, &state);
            (true, vec![("lit".to_string(), lit.join("\n"))])
        }
        rust_exports::OP_EXPLORER => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "layers" => vec![(
                    "layers".to_string(),
                    explorer::editor_layers().join(" "),
                )],
                "keys-of" => {
                    let layer: &'static str =
                        Box::leak(wire_json::arg(request, "layer").into_boxed_str());
                    let keys: Vec<String> = explorer::keys_of(layer)
                        .iter()
                        .map(|(key, command)| format!("{}\t{}", key, command))
                        .collect();
                    vec![("keys".to_string(), keys.join("\n"))]
                }
                "lines" => vec![(
                    "lines".to_string(),
                    explorer::explorer_lines().join("\n"),
                )],
                "commands" => {
                    let names: Vec<String> = explorer::commands()
                        .keys()
                        .map(|name| name.to_string())
                        .collect();
                    vec![("names".to_string(), names.join(" "))]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_PLUGIN_STATE => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "cli" => vec![(
                    "path".to_string(),
                    plugin_state::state_cli()
                        .map(|path| path.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                )],
                "command" => {
                    let path = wire_json::arg(request, "path");
                    vec![(
                        "words".to_string(),
                        plugin_state::state_command(std::path::Path::new(&path)).join("\n"),
                    )]
                }
                "apply" => {
                    let result = plugin_state::state_apply(
                        &wire_json::arg(request, "spec"),
                        wire_json::arg(request, "confirm") == "1",
                    );
                    vec![
                        (
                            "ok".to_string(),
                            if result.ok { "1" } else { "0" }.to_string(),
                        ),
                        ("code".to_string(), result.code.to_string()),
                        ("out".to_string(), result.out),
                        ("err".to_string(), result.err),
                    ]
                }
                "verify" => {
                    let result = plugin_state::state_verify(
                        &wire_json::arg(request, "vault"),
                        &wire_json::arg(request, "lockfile"),
                        &wire_json::arg(request, "name"),
                    );
                    vec![
                        (
                            "ok".to_string(),
                            if result.ok { "1" } else { "0" }.to_string(),
                        ),
                        ("code".to_string(), result.code.to_string()),
                        ("out".to_string(), result.out),
                        ("err".to_string(), result.err),
                    ]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_RUN_PROGRAM => {
            let action = wire_json::arg(request, "action");
            let out = match action.as_str() {
                "quote" => vec![(
                    "text".to_string(),
                    run_machine::shell_quote(&wire_json::arg(request, "text")),
                )],
                "run" => {
                    let result = run_machine::run_program(
                        &wire_json::arg(request, "command"),
                        wire_json::arg(request, "seconds"),
                    );
                    vec![
                        ("out".to_string(), result.out),
                        ("err".to_string(), result.err),
                        ("code".to_string(), result.code.to_string()),
                        (
                            "broke".to_string(),
                            if result.broke { "1" } else { "0" }.to_string(),
                        ),
                    ]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_BLOCKS_MOVE => {
            let action = wire_json::arg(request, "action");
            let blocks = lines_of(&wire_json::arg(request, "blocks"))
                .iter()
                .filter_map(|line| {
                    let mut parts = line.split('\t');
                    let name = parts.next()?.to_string();
                    let depth = parts.next()?.parse::<usize>().ok()?;
                    let start = parts.next()?.parse::<usize>().ok()?;
                    let end = parts.next()?.parse::<usize>().ok()?;
                    Some(blocks_move::Block {
                        name,
                        depth,
                        start,
                        end,
                    })
                })
                .collect::<Vec<_>>();
            let mut session = MoveSession {
                file: wire_json::arg(request, "file"),
                journal: wire_json::arg(request, "journal"),
                text: wire_json::arg(request, "text"),
                point: wire_json::arg(request, "point")
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0),
                layer: wire_json::arg(request, "layer"),
                blocks,
                asked: Vec::new(),
            };
            let words = lines_of(&wire_json::arg(request, "words"));
            let (ok, message) = match action.as_str() {
                "up" => blocks_move::blockview_move(&mut session, -1),
                "down" => blocks_move::blockview_move(&mut session, 1),
                "command-up" => blocks_move::blockview_command_move_up(&mut session, &words),
                "command-down" => blocks_move::blockview_command_move_down(&mut session, &words),
                "command-mode" => blocks_move::blockview_command_move_mode(&mut session, &words),
                "siblings" => match session.blocks.first().cloned() {
                    Some(target) => {
                        let names: Vec<String> =
                            blocks_move::blockview_siblings(&session, &session.blocks, &target)
                                .iter()
                                .map(|block| block.name.clone())
                                .collect();
                        (true, names.join(" "))
                    }
                    None => (true, String::new()),
                },
                _ => (true, String::new()),
            };
            (
                true,
                vec![
                    (
                        "ok".to_string(),
                        if ok { "1" } else { "0" }.to_string(),
                    ),
                    ("message".to_string(), message),
                    ("text".to_string(), session.text.clone()),
                    ("point".to_string(), session.point.to_string()),
                    ("layer".to_string(), session.layer.clone()),
                    ("asked".to_string(), session.asked.join("\n")),
                ],
            )
        }
        rust_exports::OP_BLOCKVIEW => {
            let action = wire_json::arg(request, "action");
            let file = wire_json::arg(request, "file");
            let raw = wire_json::arg(request, "raw");
            let mut session = blockview::Session::new(file.clone());
            session.journal.raw = raw.clone();
            session.journal.page = blockview_page_of(request);
            session.point = wire_json::arg(request, "point")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            session.view_top = wire_json::arg(request, "view-top")
                .trim()
                .parse::<usize>()
                .unwrap_or(1);
            let layer = wire_json::arg(request, "layer");
            if !layer.is_empty() {
                session.set_layer(layer);
            }
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(80);
            let n = |name: &str| {
                wire_json::arg(request, name)
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0)
            };
            let out = match action.as_str() {
                "view" => vec![(
                    "text".to_string(),
                    blockview::view_of(
                        std::path::Path::new(&file),
                        &session.journal,
                        width,
                        &wire_json::arg(request, "mode"),
                    ),
                )],
                "drawn-lines" => vec![(
                    "lines".to_string(),
                    blockview::drawn_lines(&mut session, &raw, width).join("\n"),
                )],
                "pins-view" => vec![(
                    "text".to_string(),
                    blockview::pins_view(&mut session, &raw, width),
                )],
                "drawn-view" => vec![(
                    "text".to_string(),
                    blockview::drawn_view(&mut session, &raw, width),
                )],
                "ranges" => {
                    let lines = lines_of(&wire_json::arg(request, "lines"));
                    let ranges = blockview::blockview_ranges(&session.journal.page, &lines);
                    vec![("ranges".to_string(), ranges_text(&ranges))]
                }
                "pins-ranges" => {
                    let lines = lines_of(&wire_json::arg(request, "lines"));
                    let ranges = blockview::pins_ranges(&session.journal.page, &lines);
                    vec![("ranges".to_string(), ranges_text(&ranges))]
                }
                "hide-spans" => {
                    let spans = blockview::hide_spans_of(&session, &raw);
                    vec![("spans".to_string(), ranges_text(&spans))]
                }
                "pin-hides" => {
                    let text = raw.clone();
                    let lines: Vec<&str> = text.split('\n').collect();
                    vec![(
                        "answer".to_string(),
                        if blockview::pin_hides(&lines, n("n")) {
                            "1"
                        } else {
                            "0"
                        }
                        .to_string(),
                    )]
                }
                "light" => vec![(
                    "text".to_string(),
                    blockview::blockview_light(&wire_json::arg(request, "line")),
                )],
                "follow" => vec![(
                    "n".to_string(),
                    blockview::blockview_follow(n("from"), n("to"), n("visible")).to_string(),
                )],
                "place" => vec![(
                    "n".to_string(),
                    blockview::blockview_place(n("from"), n("to"), n("visible")).to_string(),
                )],
                "center" => vec![(
                    "n".to_string(),
                    blockview::blockview_center(n("from"), n("to"), n("visible")).to_string(),
                )],
                "style-sgr" => vec![(
                    "text".to_string(),
                    blockview::style_sgr(&wire_json::arg(request, "style")).to_string(),
                )],
                "kind-line" => {
                    let index = n("index");
                    let target = session
                        .journal
                        .page
                        .blocks
                        .get(index)
                        .cloned()
                        .unwrap_or_default();
                    vec![(
                        "text".to_string(),
                        blockview::blockview_kind_line(
                            &session.journal.page,
                            &target,
                            (n("from"), n("to")),
                            n("i"),
                        ),
                    )]
                }
                "todo-state" => {
                    let target = session
                        .journal
                        .page
                        .blocks
                        .get(n("index"))
                        .cloned()
                        .unwrap_or_default();
                    vec![(
                        "text".to_string(),
                        blockview::blockview_todo_state(&target)
                            .unwrap_or("")
                            .to_string(),
                    )]
                }
                "kind-match" => {
                    let target = session
                        .journal
                        .page
                        .blocks
                        .get(n("index"))
                        .cloned()
                        .unwrap_or_default();
                    vec![(
                        "answer".to_string(),
                        if blockview::blockview_kind_match(&target) {
                            "1"
                        } else {
                            "0"
                        }
                        .to_string(),
                    )]
                }
                "parent" => {
                    let blocks = session.journal.page.blocks.clone();
                    let target = blocks.get(n("index")).cloned().unwrap_or_default();
                    vec![(
                        "start".to_string(),
                        blockview::blockview_parent(&blocks, &target)
                            .map(|block| block.start_line.to_string())
                            .unwrap_or_default(),
                    )]
                }
                "multi-live" => vec![(
                    "answer".to_string(),
                    if blockview::multi_live(&session) {
                        "1"
                    } else {
                        "0"
                    }
                    .to_string(),
                )],
                "multi-clear" => {
                    blockview::multi_clear();
                    vec![]
                }
                "multi-drop-selections" => {
                    blockview::multi_drop_selections();
                    vec![]
                }
                "multi-lit" => {
                    let ranges: blockview::Ranges = lines_of(&wire_json::arg(request, "ranges"))
                        .iter()
                        .filter_map(|line| {
                            let (start, end) = line.split_once('\t')?;
                            Some((start.parse().ok()?, end.parse().ok()?))
                        })
                        .collect();
                    let lit = blockview::blockview_multi_lit(
                        &session,
                        &session.journal.page,
                        &ranges,
                    );
                    vec![("lit".to_string(), ranges_text(&lit))]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_COMMANDS_LAYER => {
            let action = wire_json::arg(request, "action");
            let mut session = LayerSession {
                layer: wire_json::arg(request, "layer"),
                level: wire_json::arg(request, "level")
                    .trim()
                    .parse::<i64>()
                    .unwrap_or(0),
                view_top: wire_json::arg(request, "view-top")
                    .trim()
                    .parse::<i64>()
                    .unwrap_or(0),
            };
            let words = lines_of(&wire_json::arg(request, "words"));
            let (ok, message) = match action.as_str() {
                "mode" => commands_layer::command_mode(&mut session, &words),
                "menu-or-visual" => {
                    commands_layer::command_menu_or_visual(&mut session, &words)
                }
                "visual" => commands_layer::command_visual_mode(&mut session, &words),
                "write" => commands_layer::command_write_mode(&mut session, &words),
                "select" => commands_layer::command_select_mode(&mut session, &words),
                "level-up" => commands_layer::command_level_up(&mut session, &words),
                "view-up" => commands_layer::command_view_up(&mut session, &words),
                "view-down" => commands_layer::command_view_down(&mut session, &words),
                _ => (true, String::new()),
            };
            (
                true,
                vec![
                    (
                        "ok".to_string(),
                        if ok { "1" } else { "0" }.to_string(),
                    ),
                    ("message".to_string(), message),
                    ("layer".to_string(), session.layer.clone()),
                    ("level".to_string(), session.level.to_string()),
                    ("view-top".to_string(), session.view_top.to_string()),
                ],
            )
        }
        rust_exports::OP_BAR => {
            let action = wire_json::arg(request, "action");
            let deps = BarFake;
            let state = bar::BarState::default();
            let bar_view = bar::Bar {
                deps: &deps,
                state: &state,
            };
            let out = match action.as_str() {
                "file-edge" => {
                    let width = wire_json::arg(request, "width")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(0);
                    vec![("text".to_string(), bar_view.file_edge(width))]
                }
                "plan" => {
                    let session = BarSession {
                        layer: wire_json::arg(request, "layer"),
                        file: std::path::PathBuf::from(wire_json::arg(request, "file")),
                    };
                    let width = wire_json::arg(request, "width")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(80);
                    let height = wire_json::arg(request, "height")
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(24);
                    let again = wire_json::arg(request, "again") == "1";
                    let plan =
                        bar_view.bar_plan_of(&session, &bar::Pending, width, height, again);
                    vec![
                        ("left".to_string(), plan.left.to_string()),
                        ("right".to_string(), plan.right.to_string()),
                        ("top".to_string(), plan.top.to_string()),
                        ("bottom".to_string(), plan.bottom.to_string()),
                        ("text".to_string(), plan.text),
                        ("overlay".to_string(), plan.overlay),
                        (
                            "line".to_string(),
                            if plan.line { "1" } else { "0" }.to_string(),
                        ),
                    ]
                }
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_TABS_COMMANDS => {
            let action = wire_json::arg(request, "action");
            let mut state = tabs_commands::TabsCommands::new();
            state.tab_current = wire_json::arg(request, "current");
            state.tab_switch = wire_json::arg(request, "switch");
            state.tab_files = lines_of(&wire_json::arg(request, "files"));
            let place = wire_json::arg(request, "place");
            if !place.is_empty() {
                state.tab_place = place;
            }
            let saved = wire_json::arg(request, "saved");
            if !saved.is_empty() {
                state.tab_saved = saved;
            }
            state.tab_joined = wire_json::arg(request, "joined") == "1";
            state.tab_count = wire_json::arg(request, "count")
                .trim()
                .parse::<usize>()
                .unwrap_or(1);
            state.project_order = lines_of(&wire_json::arg(request, "project-order"));
            state.project_hidden = lines_of(&wire_json::arg(request, "project-hidden"));
            state.workspace_order = lines_of(&wire_json::arg(request, "workspace-order"));
            state.workspace_hidden = lines_of(&wire_json::arg(request, "workspace-hidden"));
            let mut session = tabs_commands::Session::new(wire_json::arg(request, "file"));
            let layer = wire_json::arg(request, "layer");
            if !layer.is_empty() {
                session.layer = layer;
            }
            let words = lines_of(&wire_json::arg(request, "words"));
            match state.commands.get(action.as_str()).copied() {
                Some(command) => {
                    let (ok, message) = command(&mut state, &mut session, &words);
                    (
                        true,
                        vec![
                            (
                                "ok".to_string(),
                                if ok { "1" } else { "0" }.to_string(),
                            ),
                            ("message".to_string(), message),
                            ("current".to_string(), state.tab_current.clone()),
                            ("switch".to_string(), state.tab_switch.clone()),
                            ("files".to_string(), state.tab_files.join("\n")),
                            ("place".to_string(), state.tab_place.clone()),
                            ("saved".to_string(), state.tab_saved.clone()),
                            (
                                "joined".to_string(),
                                if state.tab_joined { "1" } else { "0" }.to_string(),
                            ),
                            ("count".to_string(), state.tab_count.to_string()),
                            ("layer".to_string(), session.layer.clone()),
                            (
                                "shown".to_string(),
                                state.tab_shown.clone().unwrap_or_default(),
                            ),
                            (
                                "prompt".to_string(),
                                state
                                    .name_prompt
                                    .as_ref()
                                    .map(|prompt| {
                                        format!(
                                            "{}\t{}\t{}",
                                            prompt.label, prompt.input, prompt.error
                                        )
                                    })
                                    .unwrap_or_default(),
                            ),
                        ],
                    )
                }
                None => (
                    false,
                    vec![
                        ("kind".to_string(), "err-unknown-command".to_string()),
                        (
                            "what".to_string(),
                            format!("there is no tabs command named {}", action),
                        ),
                        (
                            "what_to_do".to_string(),
                            "ask for a command the tabs set knows".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_SPLIT_COMMANDS => {
            let action = wire_json::arg(request, "action");
            let mut session =
                split_commands::Session::new(wire_json::arg(request, "file"));
            let layer = wire_json::arg(request, "layer");
            if !layer.is_empty() {
                session.set_layer(&layer);
            }
            let words = lines_of(&wire_json::arg(request, "words"));
            match split_commands::commands().get(action.as_str()).copied() {
                Some(command) => {
                    let (ok, message) = command(&mut session, &words);
                    (
                        true,
                        vec![
                            (
                                "ok".to_string(),
                                if ok { "1" } else { "0" }.to_string(),
                            ),
                            ("message".to_string(), message),
                            (
                                "layer".to_string(),
                                session.layer().unwrap_or("").to_string(),
                            ),
                        ],
                    )
                }
                None => (
                    false,
                    vec![
                        ("kind".to_string(), "err-unknown-command".to_string()),
                        (
                            "what".to_string(),
                            format!("there is no pane command named {}", action),
                        ),
                        (
                            "what_to_do".to_string(),
                            "ask for a command register_commands knows".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_FLOAT_COMMANDS => {
            let action = wire_json::arg(request, "action");
            let mut session = float_commands::Session::new();
            let layer = wire_json::arg(request, "layer");
            if !layer.is_empty() {
                session.set_layer(&layer);
            }
            let mut state = float_commands::FloatState::new();
            state.visible = wire_json::arg(request, "visible") == "1";
            let active = wire_json::arg(request, "active");
            state.active = if active.is_empty() {
                None
            } else {
                active.trim().parse::<usize>().ok()
            };
            state.share = wire_json::arg(request, "share")
                .trim()
                .parse::<f64>()
                .unwrap_or(float_commands::DEFAULT_FLOAT_SHARE);
            let names = lines_of(&wire_json::arg(request, "names"));
            if !names.is_empty() {
                state.names = names;
            }
            let mut prompt: Option<float_commands::NamePrompt> = None;
            let words = lines_of(&wire_json::arg(request, "words"));
            let table = float_commands::float_commands();
            match table.get(action.as_str()).copied() {
                Some(command) => {
                    let (ok, message) =
                        command(&mut session, &mut state, &mut prompt, &words);
                    (
                        true,
                        vec![
                            (
                                "ok".to_string(),
                                if ok { "1" } else { "0" }.to_string(),
                            ),
                            ("message".to_string(), message),
                            ("layer".to_string(), session.layer.clone()),
                            (
                                "visible".to_string(),
                                if state.visible { "1" } else { "0" }.to_string(),
                            ),
                            (
                                "active".to_string(),
                                state.active.map(|n| n.to_string()).unwrap_or_default(),
                            ),
                            ("share".to_string(), state.share.to_string()),
                            (
                                "prompt".to_string(),
                                prompt
                                    .as_ref()
                                    .map(|prompt| {
                                        format!(
                                            "{}\t{}\t{}",
                                            prompt.kind, prompt.text, prompt.placeholder
                                        )
                                    })
                                    .unwrap_or_default(),
                            ),
                        ],
                    )
                }
                None => (
                    false,
                    vec![
                        ("kind".to_string(), "err-unknown-command".to_string()),
                        (
                            "what".to_string(),
                            format!("there is no float command named {}", action),
                        ),
                        (
                            "what_to_do".to_string(),
                            "ask for a command register_float_commands knows".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_OPENCODE_ADAPTER => {
            let action = wire_json::arg(request, "action");
            let client = opencode_adapter::OpenCodeClient::new(
                wire_json::arg(request, "base-url"),
                wire_json::arg(request, "user"),
                wire_json::arg(request, "password"),
                wire_json::arg(request, "directory"),
            );
            let out = match action.as_str() {
                "url-host" => vec![(
                    "text".to_string(),
                    opencode_adapter::url_host_part(client.base_url()),
                )],
                "authorization" => vec![(
                    "text".to_string(),
                    opencode_adapter::basic_authorization(client.user(), client.password()),
                )],
                "headers" => vec![(
                    "text".to_string(),
                    opencode_adapter::client_headers(&client)
                        .iter()
                        .map(|(name, value)| format!("{}: {}", name, value))
                        .collect::<Vec<_>>()
                        .join("\n"),
                )],
                "name" => vec![(
                    "text".to_string(),
                    opencode_adapter::client_name(&client).to_string(),
                )],
                "session-path" => vec![(
                    "text".to_string(),
                    opencode_adapter::session_path(
                        &wire_json::arg(request, "session"),
                        &wire_json::arg(request, "suffix"),
                    ),
                )],
                "event" => match opencode_adapter::event_of_line(&wire_json::arg(request, "line"))
                {
                    Some(event) => vec![("event".to_string(), json_value_text(&event))],
                    None => vec![("event".to_string(), String::new())],
                },
                "event-of-session" => {
                    let session = wire_json::arg(request, "session");
                    match opencode_adapter::event_of_line(&wire_json::arg(request, "line")) {
                        Some(event) => vec![(
                            "answer".to_string(),
                            if opencode_adapter::event_of_session(&event, &session) {
                                "1"
                            } else {
                                "0"
                            }
                            .to_string(),
                        )],
                        None => vec![("answer".to_string(), "0".to_string())],
                    }
                }
                "ask-files" => {
                    let files = opencode_adapter::event_of_line(&wire_json::arg(request, "line"))
                        .map(|ask| opencode_adapter::ask_files(&ask))
                        .unwrap_or_default();
                    vec![("files".to_string(), files.join("\n"))]
                }
                "refusal" => vec![(
                    "text".to_string(),
                    json_value_text(&opencode_adapter::client_refusal(&wire_json::arg(
                        request, "what",
                    ))),
                )],
                "json" => match opencode_adapter::event_of_line(&wire_json::arg(request, "line"))
                {
                    Some(value) => {
                        let key = wire_json::arg(request, "key");
                        let selected = value.get(&key);
                        vec![
                            (
                                "text".to_string(),
                                selected.map(json_value_text).unwrap_or_default(),
                            ),
                            (
                                "string".to_string(),
                                selected
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                            ),
                            (
                                "array".to_string(),
                                selected
                                    .and_then(|value| value.as_array())
                                    .map(|items| {
                                        items
                                            .iter()
                                            .map(json_value_text)
                                            .collect::<Vec<_>>()
                                            .join(",")
                                    })
                                    .unwrap_or_default(),
                            ),
                            (
                                "object".to_string(),
                                if selected.and_then(|value| value.as_object()).is_some() {
                                    "1"
                                } else {
                                    "0"
                                }
                                .to_string(),
                            ),
                        ]
                    }
                    None => vec![("text".to_string(), String::new())],
                },
                _ => vec![],
            };
            (true, out)
        }
        rust_exports::OP_RUNFILE_BUFFER => {
            let text = current_text(&file, &journal_path);
            let buffer = rf_buffer::Buffer::from_text(&text);
            (
                true,
                vec![
                    ("bytes".to_string(), buffer.len().to_string()),
                    ("lines".to_string(), buffer.line_count().to_string()),
                    ("first".to_string(), buffer.line_text(1).to_string()),
                    (
                        "last".to_string(),
                        buffer.line_text(buffer.line_count()).to_string(),
                    ),
                ],
            )
        }
        rust_exports::OP_RUNFILE_POSITION => {
            let text = current_text(&file, &journal_path);
            let buffer = rf_buffer::Buffer::from_text(&text);
            let offset = wire_json::arg(request, "offset")
                .trim()
                .parse::<usize>()
                .unwrap_or(0);
            let line = wire_json::arg(request, "line")
                .trim()
                .parse::<usize>()
                .unwrap_or(1);
            let column = wire_json::arg(request, "column")
                .trim()
                .parse::<usize>()
                .unwrap_or(1);
            let place = rf_positions::offset_to_line_col(&buffer, offset);
            (
                true,
                vec![
                    ("line".to_string(), place.line.to_string()),
                    ("column".to_string(), place.column.to_string()),
                    (
                        "offset".to_string(),
                        rf_positions::line_col_to_offset(&buffer, line, column).to_string(),
                    ),
                ],
            )
        }
        rust_exports::OP_RUNFILE_COMMENTS => {
            let text = current_text(&file, &journal_path);
            let buffer = rf_buffer::Buffer::from_text(&text);
            let comments = rf_comments::find_comments(&buffer);
            let shown = comments
                .iter()
                .map(|c| format!("{}\t{}\t{}\t{}", c.line, c.start, c.end, c.closed))
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), comments.len().to_string()),
                    ("comments".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_BLOCKS => {
            let folder =
                rf_block_registry::load_near(std::path::Path::new(&file)).unwrap_or_default();
            let name = wire_json::arg(request, "name");
            let mut data = vec![
                ("folder".to_string(), folder),
                (
                    "names".to_string(),
                    rf_block_registry::registered_names().join("\n"),
                ),
                (
                    "marks".to_string(),
                    rf_block_registry::mark_kinds().join("\n"),
                ),
            ];
            if !name.is_empty() {
                data.push((
                    "registered".to_string(),
                    rf_block_registry::is_registered(&name).to_string(),
                ));
                data.push((
                    "opaque".to_string(),
                    rf_block_registry::is_opaque_name(&name).to_string(),
                ));
                data.push((
                    "mark".to_string(),
                    rf_block_registry::is_mark_kind(&name).to_string(),
                ));
                data.push((
                    "centered".to_string(),
                    rf_block_registry::is_centered(&name).to_string(),
                ));
                data.push((
                    "style".to_string(),
                    rf_block_registry::style_codes(&name)
                        .map(|codes| {
                            codes
                                .iter()
                                .map(|c| c.to_string())
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default(),
                ));
            }
            (true, data)
        }
        rust_exports::OP_RUNFILE_TREE => {
            let text = current_text(&file, &journal_path);
            let buffer = rf_buffer::Buffer::from_text(&text);
            let tree = rf_parser::parse(&buffer);
            let errors = tree.errors();
            let shown = errors
                .iter()
                .map(|e| format!("{}\t{}\t{}", e.line, e.kind.name(), e.what))
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("nodes".to_string(), tree.nodes.len().to_string()),
                    ("errors".to_string(), errors.len().to_string()),
                    (
                        "roundtrip".to_string(),
                        tree.round_trips(&buffer).to_string(),
                    ),
                    ("error-lines".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_REPARSE => {
            let text = current_text(&file, &journal_path);
            let buffer = rf_buffer::Buffer::from_text(&text);
            let previous = rf_partial::parse_recovering(&buffer);
            let edit = rf_reparse::Edit {
                start: wire_json::arg(request, "start")
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0),
                end: wire_json::arg(request, "end")
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(0),
                text: wire_json::arg(request, "text").into_bytes(),
            };
            let reparsed = rf_reparse::reparse(&previous, &buffer, &edit);
            (
                true,
                vec![
                    (
                        "bytes-added".to_string(),
                        reparsed.report.bytes_added.to_string(),
                    ),
                    (
                        "rebuilt".to_string(),
                        reparsed.report.rebuilt.len().to_string(),
                    ),
                    ("kept".to_string(), reparsed.report.kept.len().to_string()),
                    ("nodes".to_string(), reparsed.tree.nodes.len().to_string()),
                ],
            )
        }
        rust_exports::OP_RUNFILE_PARTIAL => {
            let text = current_text(&file, &journal_path);
            let buffer = rf_buffer::Buffer::from_text(&text);
            let tree = rf_partial::parse_recovering(&buffer);
            (
                true,
                vec![
                    ("nodes".to_string(), tree.nodes.len().to_string()),
                    ("errors".to_string(), tree.errors().len().to_string()),
                    (
                        "left-open".to_string(),
                        rf_partial::block_left_open(&tree)
                            .map(|n| n.to_string())
                            .unwrap_or_default(),
                    ),
                    (
                        "roundtrip".to_string(),
                        tree.round_trips(&buffer).to_string(),
                    ),
                ],
            )
        }
        rust_exports::OP_RUNFILE_STRIP => {
            let text = current_text(&file, &journal_path);
            (
                true,
                vec![("text".to_string(), rf_strip::strip_marks(&text))],
            )
        }
        rust_exports::OP_RUNFILE_RICH => {
            let text = current_text(&file, &journal_path);
            let width = wire_json::arg(request, "width")
                .trim()
                .parse::<usize>()
                .unwrap_or(56);
            (
                true,
                vec![("text".to_string(), rf_rich::render_rich(&text, width))],
            )
        }
        rust_exports::OP_RUNFILE_NUMBERS => {
            let text = current_text(&file, &journal_path);
            let buffer = rf_buffer::Buffer::from_text(&text);
            let tree = rf_parser::parse(&buffer);
            let numbers = rf_numbering::HeadingNumbers::of(&tree);
            let labels = numbers
                .labels()
                .iter()
                .map(|l| format!("{}\t{}\t{}\t{}", l.kind, l.number, l.line, l.caption))
                .collect::<Vec<_>>()
                .join("\n");
            let entries = numbers
                .entries()
                .iter()
                .map(|h| format!("{}\t{}\t{}", h.number, h.level, h.line))
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("labels".to_string(), labels),
                    ("entries".to_string(), entries),
                ],
            )
        }
        rust_exports::OP_RUNFILE_PROGRESS => {
            let text = current_text(&file, &journal_path);
            let level = wire_json::arg(request, "level")
                .trim()
                .parse::<u32>()
                .unwrap_or(1);
            let now = wire_json::arg(request, "now")
                .trim()
                .parse::<u64>()
                .unwrap_or(0);
            let refs = rf_progress::references(&text);
            let states: Vec<rf_progress::StepState> = Vec::new();
            let cycles = rf_progress::prerequisite_cycles(&refs)
                .iter()
                .map(|cycle| cycle.join(" -> "))
                .collect::<Vec<_>>()
                .join("\n");
            let shown = refs
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}\t{}",
                        r.target, r.level, r.every, r.minutes, r.note
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("references".to_string(), refs.len().to_string()),
                    (
                        "steps".to_string(),
                        rf_progress::visible_steps(&refs, level).join("\n"),
                    ),
                    (
                        "due".to_string(),
                        rf_progress::due_steps(&refs, &states, level, now).join("\n"),
                    ),
                    ("cycles".to_string(), cycles),
                    ("shown".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_NESTED => {
            let text = current_text(&file, &journal_path);
            let numbered = matches!(
                wire_json::arg(request, "numbered").trim(),
                "1" | "true" | "yes"
            );
            let lines: Vec<String> = text.lines().map(String::from).collect();
            let items = rf_nested::nested_items(&lines, numbered);
            let shown = items
                .iter()
                .map(|i| format!("{}\t{}\t{}", i.level, i.mark, i.text))
                .collect::<Vec<_>>()
                .join("\n");
            (true, vec![("items".to_string(), shown)])
        }
        rust_exports::OP_RUNFILE_TRACK => {
            let path = std::path::Path::new(&file);
            let mode = wire_json::arg(request, "mode");
            let answer: Result<Vec<String>, String> = match mode.trim() {
                "chain" => rf_track::chain(path)
                    .map(|paths| paths.iter().map(|p| p.display().to_string()).collect()),
                "parallel" => rf_track::parallel(path)
                    .map(|paths| paths.iter().map(|p| p.display().to_string()).collect()),
                "compiled" => rf_track::compiled(path)
                    .map(|paths| paths.iter().map(|p| p.display().to_string()).collect()),
                _ => rf_track::expand(path, &mut Vec::<std::path::PathBuf>::new()).map(|refs| {
                    refs.iter()
                        .map(|r| format!("{}\t{}\t{}\t{}", r.target, r.level, r.line, r.minutes))
                        .collect()
                }),
            };
            match answer {
                Ok(lines) => (true, vec![("lines".to_string(), lines.join("\n"))]),
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-track".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "name a track file that exists".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_RUNFILE_BIBLIOGRAPHY => {
            match rf_file_format::load(std::path::Path::new(&file)) {
                Ok(store) => {
                    let entries = rf_references::bibliography(&store);
                    let name = wire_json::arg(request, "name");
                    let cited = if name.is_empty() {
                        String::new()
                    } else {
                        rf_references::cite(&entries, &name, true).unwrap_or_default()
                    };
                    let shown = entries
                        .iter()
                        .map(|e| {
                            format!(
                                "{}\t{}\t{}\t{}\t{}",
                                e.number, e.name, e.target, e.source, e.line
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    (
                        true,
                        vec![
                            ("entries".to_string(), shown),
                            ("cite".to_string(), cited),
                        ],
                    )
                }
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-store".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "name an index.db as file".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_RUNFILE_RECORD => {
            let line = wire_json::arg(request, "record");
            let mut parts = line.split('\t');
            let kind = parts.next().unwrap_or("");
            let key = parts.next().unwrap_or("");
            let source = parts.next().unwrap_or("");
            let mut record = rf_record::Record::new(kind, key, source);
            for field in parts {
                if let Some((name, value)) = field.split_once('=') {
                    record = record.with_field(name, value);
                }
            }
            (
                true,
                vec![
                    ("kind".to_string(), record.kind.clone()),
                    ("key".to_string(), record.key.clone()),
                    ("source".to_string(), record.source.clone()),
                    (
                        "fields".to_string(),
                        record
                            .fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" "),
                    ),
                ],
            )
        }
        rust_exports::OP_RUNFILE_STORE => {
            match rf_file_format::load(std::path::Path::new(&file)) {
                Ok(store) => {
                    let records = store
                        .all()
                        .iter()
                        .map(|r| {
                            format!(
                                "{}\t{}\t{}\t{}",
                                r.kind,
                                r.key,
                                r.source,
                                r.fields
                                    .iter()
                                    .map(|(k, v)| format!("{}={}", k, v))
                                    .collect::<Vec<_>>()
                                    .join(" ")
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    (
                        true,
                        vec![
                            ("count".to_string(), store.len().to_string()),
                            ("records".to_string(), records),
                        ],
                    )
                }
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-store".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "name an index.db as file".to_string(),
                        ),
                    ],
                ),
            }
        }
        rust_exports::OP_RUNFILE_INDEX_FILE => {
            let text = current_text(&file, &journal_path);
            let record = rf_index_files::file_record(&file, &text);
            let fields = record
                .fields
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect::<Vec<_>>()
                .join(" ");
            (
                true,
                vec![(
                    "record".to_string(),
                    format!(
                        "{}\t{}\t{}\t{}",
                        record.kind, record.key, record.source, fields
                    ),
                )],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_BLOCKS => {
            let text = current_text(&file, &journal_path);
            let records = rf_index_blocks::block_records(&file, &text);
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_TODOS => {
            let text = current_text(&file, &journal_path);
            let records = rf_index_todos::todo_records(&file, &text);
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_TAGS => {
            let text = current_text(&file, &journal_path);
            let records = rf_index_tags::tag_records(&file, &text);
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_LINKS => {
            let text = current_text(&file, &journal_path);
            let records = rf_index_links::link_records(&file, &text);
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_LAYOUTS => {
            let text = current_text(&file, &journal_path);
            let records = rf_index_layouts::layout_records(&file, &text);
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_MARKS => {
            let text = current_text(&file, &journal_path);
            let records = rf_index_marks::mark_records(&file, &text);
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_TRACKS => {
            let text = current_text(&file, &journal_path);
            let mut records = rf_index_tracks::track_item_records(&file, &text);
            records.extend(rf_index_tracks::track_link_records(&file, &text));
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_REFERENCES => {
            let text = current_text(&file, &journal_path);
            let records = rf_index_references::reference_records(&file, &text);
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_NAMES => {
            let text = current_text(&file, &journal_path);
            let records = rf_index_names::name_records(&file, &text);
            let shown = records
                .iter()
                .map(|r| {
                    format!(
                        "{}\t{}\t{}\t{}",
                        r.kind,
                        r.key,
                        r.source,
                        r.fields
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            (
                true,
                vec![
                    ("count".to_string(), records.len().to_string()),
                    ("records".to_string(), shown),
                ],
            )
        }
        rust_exports::OP_RUNFILE_INDEX_FOLDER => {
            let folder = wire_json::arg(request, "folder");
            let folder = if folder.is_empty() { file.clone() } else { folder };
            match rf_index_folder::index_folder(std::path::Path::new(&folder)) {
                Ok(summary) => (true, vec![("summary".to_string(), summary)]),
                Err(why) => (
                    false,
                    vec![
                        ("kind".to_string(), "err-no-index".to_string()),
                        ("what".to_string(), why),
                        (
                            "what_to_do".to_string(),
                            "name a folder of .run files".to_string(),
                        ),
                    ],
                ),
            }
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

fn lines_of(text: &str) -> Vec<String> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.split('\n').map(|line| line.to_string()).collect()
    }
}

fn mark_fields(mark: &audit::Mark) -> Vec<(String, String)> {
    vec![
        ("path".to_string(), mark.path.clone()),
        ("who".to_string(), mark.who.clone()),
        (
            "session".to_string(),
            mark.session.clone().unwrap_or_default(),
        ),
        ("checkpoint".to_string(), mark.checkpoint.clone()),
        ("utc".to_string(), mark.utc.clone()),
        ("hash-before".to_string(), mark.hash_before.clone()),
        ("hash-after".to_string(), mark.hash_after.clone()),
    ]
}

fn mark_line(mark: &audit::Mark) -> String {
    mark_fields(mark)
        .into_iter()
        .map(|(_, value)| value)
        .collect::<Vec<_>>()
        .join("\t")
}

fn layout_direction(text: &str) -> layout_tree::Direction {
    match text {
        "left" => layout_tree::Direction::Left,
        "up" => layout_tree::Direction::Up,
        "down" => layout_tree::Direction::Down,
        _ => layout_tree::Direction::Right,
    }
}

fn layout_direction_text(direction: layout_tree::Direction) -> &'static str {
    match direction {
        layout_tree::Direction::Left => "left",
        layout_tree::Direction::Right => "right",
        layout_tree::Direction::Up => "up",
        layout_tree::Direction::Down => "down",
    }
}

fn layout_focused(state: &layout_tree::LayoutState<String>) -> String {
    let path = state.focus.as_deref().unwrap_or(&[]);
    let mut node = &state.root;
    for index in path {
        match node {
            layout_tree::LayoutNode::Strip(strip) => node = &strip.items[*index],
            layout_tree::LayoutNode::Tab(_) => return String::new(),
        }
    }
    match node {
        layout_tree::LayoutNode::Tab(tab) => tab.id.clone(),
        layout_tree::LayoutNode::Strip(_) => String::new(),
    }
}

fn layout_tree_facts(state: &layout_tree::LayoutState<String>) -> Vec<(String, String)> {
    vec![
        (
            "ids".to_string(),
            layout_tree::layout_tab_ids(state).join(" "),
        ),
        ("focus".to_string(), layout_focused(state)),
        (
            "direction".to_string(),
            layout_direction_text(state.direction).to_string(),
        ),
    ]
}

fn layout_tree_rects(
    state: &layout_tree::LayoutState<String>,
    width: &str,
    height: &str,
) -> Vec<(String, String)> {
    let width = width.trim().parse::<i32>().unwrap_or(80);
    let height = height.trim().parse::<i32>().unwrap_or(24);
    let rects = layout_tree::layout_rects(state, width, height);
    vec![(
        "rects".to_string(),
        rects
            .iter()
            .map(|rect| {
                format!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    rect.id,
                    rect.x,
                    rect.y,
                    rect.width,
                    rect.height,
                    rect.cut_x,
                    rect.cut_y,
                    rect.full_width,
                    rect.full_height
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )]
}

fn split_direction(text: &str) -> split_layout::Direction {
    match text {
        "left" => split_layout::Direction::Left,
        "up" => split_layout::Direction::Up,
        "down" => split_layout::Direction::Down,
        _ => split_layout::Direction::Right,
    }
}

fn split_axis(text: &str) -> split_layout::Axis {
    match text {
        "height" => split_layout::Axis::Height,
        _ => split_layout::Axis::Width,
    }
}

fn split_layout_from_ids(
    ids: &[String],
    direction: split_layout::Direction,
) -> split_layout::SplitLayout {
    let mut tree = split_layout::split_layout_single(&ids[0]);
    let mut focus = ids[0].clone();
    for id in &ids[1..] {
        tree = split_layout::split_layout_split(tree, &focus, id, direction);
        focus = id.clone();
    }
    tree
}

fn blockview_page_of(request: &wire_json::Request) -> blockview::Page {
    let mut blocks: Vec<blockview::Block> = lines_of(&wire_json::arg(request, "blocks"))
        .iter()
        .map(|line| {
            let mut parts = line.split('\t');
            let name = parts.next().unwrap_or("").to_string();
            let start_line = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let end_line = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            let text = parts
                .next()
                .map(|line| vec![line.to_string()])
                .unwrap_or_default();
            blockview::Block {
                name,
                start_line,
                end_line,
                decls: Vec::new(),
                text,
            }
        })
        .collect();
    for line in lines_of(&wire_json::arg(request, "decls")) {
        let mut parts = line.split('\t');
        let index = parts
            .next()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let keyword = parts.next().unwrap_or("").to_string();
        let value = parts.next().unwrap_or("").to_string();
        if let Some(block) = blocks.get_mut(index) {
            block.decls.push(blockview::Decl { keyword, value });
        }
    }
    blockview::Page { blocks }
}

fn ranges_text(ranges: &[(usize, usize)]) -> String {
    ranges
        .iter()
        .map(|(start, end)| format!("{}\t{}", start, end))
        .collect::<Vec<_>>()
        .join("\n")
}

struct MoveSession {
    file: String,
    journal: String,
    text: String,
    point: usize,
    layer: String,
    blocks: Vec<blocks_move::Block>,
    asked: Vec<String>,
}

impl blocks_move::Session for MoveSession {
    fn run(&self) -> bool {
        true
    }

    fn file(&self) -> &str {
        &self.file
    }

    fn journal(&self) -> Option<&str> {
        if self.journal.is_empty() {
            None
        } else {
            Some(&self.journal)
        }
    }

    fn text(&self) -> &str {
        &self.text
    }

    fn point(&self) -> usize {
        self.point
    }

    fn page_of(&self, _file: &str, _journal: Option<&str>) -> Option<blocks_move::Page> {
        Some(blocks_move::Page {
            blocks: self.blocks.clone(),
        })
    }

    fn drawn(&self, blocks: &[blocks_move::Block]) -> Vec<blocks_move::Block> {
        blocks.to_vec()
    }

    fn inside(
        &self,
        drawn: &[blocks_move::Block],
        point: usize,
    ) -> Option<blocks_move::Block> {
        drawn
            .iter()
            .find(|block| block.start <= point && point <= block.end)
            .cloned()
    }

    fn parent<'a>(
        &self,
        blocks: &'a [blocks_move::Block],
        b: &blocks_move::Block,
    ) -> Option<&'a blocks_move::Block> {
        blocks
            .iter()
            .filter(|block| {
                block.depth + 1 == b.depth && block.start <= b.start && b.end <= block.end
            })
            .min_by_key(|block| block.end - block.start)
    }

    fn ask(&mut self, command: &str, args: &std::collections::HashMap<&str, String>) {
        let mut pairs: Vec<String> = args
            .iter()
            .map(|(key, value)| format!("{}={}", key, value))
            .collect();
        pairs.sort();
        self.asked.push(format!(
            "{}{}{}",
            command,
            if pairs.is_empty() { "" } else { " " },
            pairs.join(" ")
        ));
    }

    fn move_to(&mut self, position: usize) {
        self.point = position;
    }

    fn set_layer(&mut self, layer: &str) {
        self.layer = layer.to_string();
    }
}

struct BarFake;

impl bar::BarDeps for BarFake {
    fn tab_strip(&self, _width: usize) -> String {
        String::new()
    }

    fn rule_line(&self, left: &str, right: &str, width: usize) -> String {
        format!(
            "{}{}{}",
            left,
            "─".repeat(width.saturating_sub(2)),
            right
        )
    }

    fn edge_line(
        &self,
        left: &str,
        right: &str,
        label: &str,
        fill: &str,
        _width: usize,
    ) -> String {
        format!("{}{}{}{}{}", left, fill, label, fill, right)
    }

    fn git_refresh_maybe(&self, _dir: &str, _again: bool) {}

    fn bar_rows(
        &self,
        _layer: &str,
        _short: &str,
        _pending: &bar::Pending,
        _git: &bar::GitInfo,
        _width: usize,
        _names: &[String],
    ) -> Vec<String> {
        Vec::new()
    }

    fn tab_rows(&self, _file: &str, _width: usize, _again: bool) -> Vec<String> {
        Vec::new()
    }

    fn join_edge(&self, line: &str) -> String {
        line.to_string()
    }

    fn strip_lines(
        &self,
        _names: &[String],
        _layer: &str,
        _git: &bar::GitInfo,
        _height: usize,
        _docked: bool,
    ) -> Vec<String> {
        Vec::new()
    }

    fn draw_at(&self, lines: &[String], _row: usize, _col: usize) -> String {
        lines.join("\n")
    }

    fn white(&self, text: &str) -> String {
        text.to_string()
    }
}

struct BarSession {
    layer: String,
    file: std::path::PathBuf,
}

impl bar::Session for BarSession {
    fn layer(&self) -> &str {
        &self.layer
    }

    fn file(&self) -> &std::path::Path {
        &self.file
    }
}

struct LayerSession {
    layer: String,
    level: i64,
    view_top: i64,
}

impl commands_layer::Session for LayerSession {
    fn layer(&self) -> &str {
        &self.layer
    }

    fn set_layer(&mut self, layer: &str) {
        self.layer = layer.to_string();
    }

    fn level(&self) -> i64 {
        self.level
    }

    fn set_level(&mut self, level: i64) -> i64 {
        self.level = level;
        self.level
    }

    fn view_top(&self) -> i64 {
        self.view_top
    }

    fn set_view_top(&mut self, line: i64) -> i64 {
        self.view_top = line;
        self.view_top
    }
}

fn json_value_text(value: &opencode_adapter::JsonValue) -> String {
    use opencode_adapter::JsonValue;
    match value {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(shown) => shown.to_string(),
        JsonValue::Number(number) => number.to_string(),
        JsonValue::String(text) => text.clone(),
        JsonValue::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(json_value_text)
                .collect::<Vec<_>>()
                .join(",")
        ),
        JsonValue::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(key, value)| format!("{}:{}", key, json_value_text(value)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

fn pins_text(list: &[pins::Pin]) -> String {
    list.iter()
        .map(|pin| {
            format!(
                "{}\t{}\t{}\t{}",
                pin.start,
                pin.placement.as_str(),
                if pin.hidden { "1" } else { "0" },
                if pin.keep_in_focus { "1" } else { "0" }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn start_text(start: Option<usize>) -> String {
    start.map(|at| at.to_string()).unwrap_or_default()
}

fn pin_placement(text: &str) -> pins::PinPlacement {
    match text {
        "bottom" => pins::PinPlacement::Bottom,
        _ => pins::PinPlacement::Top,
    }
}

fn pins_from_text(text: &str) -> Vec<pins::Pin> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut parts = line.split('\t');
            let start = parts.next().unwrap_or("0").parse::<usize>().unwrap_or(0);
            let placement = pin_placement(parts.next().unwrap_or("top"));
            let hidden = parts.next() == Some("1");
            let keep = parts.next() == Some("1");
            pins::Pin::new(start, placement, hidden, keep)
        })
        .collect()
}

fn split_layout_facts(
    tree: &split_layout::SplitLayout,
    width: i32,
    height: i32,
) -> Vec<(String, String)> {
    let ids = split_layout::split_layout_ids(tree);
    let rects = split_layout::split_layout_rects(tree, 0, 0, width, height);
    vec![
        ("ids".to_string(), ids.join(" ")),
        (
            "rects".to_string(),
            rects
                .iter()
                .map(|rect| {
                    format!(
                        "{}\t{}\t{}\t{}\t{}",
                        rect.id, rect.left, rect.top, rect.width, rect.height
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        ),
    ]
}
