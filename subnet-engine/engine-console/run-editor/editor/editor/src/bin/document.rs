//! One job: answer the document requests of the meaning side on the file
//! wire. It reads one request line and writes one answer line, the same
//! shape join/hot-path.rs answers: {"op":...,"args":{...}} in and
//! {"ok":...,"data":{...}} out. Every data value is a string, so a list is
//! carried as its JSON text.

#[path = "../../join/wire-json.rs"]
mod wire_json;

#[path = "../../bridge/document-shared.rs"]
mod document_shared;

use document_shared::{fields_of, read_page, Page};
use serde_json::json;
use std::env;
use std::fs;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("the document reader needs the request file and the answer file");
        std::process::exit(2);
    }
    let request_text = match fs::read_to_string(&args[1]) {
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
                &args[2],
                false,
                &[
                    ("kind".to_string(), "err-bad-request".to_string()),
                    (
                        "what".to_string(),
                        "the request line is not a request".to_string(),
                    ),
                    (
                        "what_to_do".to_string(),
                        "ask for one op with string args".to_string(),
                    ),
                ],
            );
            return;
        }
    };

    let (ok, data) = answer_for(&request);
    write_answer(&args[2], ok, &data);
}

fn answer_for(request: &wire_json::Request) -> (bool, Vec<(String, String)>) {
    match request.op.as_str() {
        "fields-of" => {
            let fields = fields_of(&wire_json::arg(request, "line"));
            (
                true,
                vec![("fields".to_string(), json!(fields).to_string())],
            )
        }
        "read-page" => {
            let page = read_page(&wire_json::arg(request, "text"));
            (true, vec![("page".to_string(), page_json(&page))])
        }
        _ => (
            false,
            vec![
                ("kind".to_string(), "err-unknown-op".to_string()),
                (
                    "what".to_string(),
                    format!("there is no operation named {}", request.op),
                ),
                (
                    "what_to_do".to_string(),
                    "ask for fields-of or read-page".to_string(),
                ),
            ],
        ),
    }
}

fn page_json(page: &Page) -> String {
    match page {
        Page::Refused { first_line } => json!({
            "kind": "refused",
            "first-line": first_line,
        })
        .to_string(),
        Page::Read {
            file,
            version,
            blocks,
            faults,
        } => {
            let blocks: Vec<serde_json::Value> = blocks
                .iter()
                .map(|block| {
                    let decls: Vec<serde_json::Value> = block
                        .decls
                        .iter()
                        .map(|decl| json!([decl.keyword, decl.value, decl.line]))
                        .collect();
                    json!([
                        block.name,
                        block.start_line,
                        block.start,
                        block.end_line,
                        block.end,
                        block.depth,
                        decls,
                    ])
                })
                .collect();
            let faults: Vec<serde_json::Value> = faults
                .iter()
                .map(|fault| {
                    json!([
                        fault.kind,
                        fault.line,
                        fault.offset,
                        fault.opener_line,
                        fault.what,
                        fault.what_to_do,
                    ])
                })
                .collect();
            json!({
                "kind": "page",
                "file": file,
                "version": version,
                "blocks": blocks,
                "faults": faults,
            })
            .to_string()
        }
    }
}

fn write_answer(answer_path: &str, ok: bool, data: &[(String, String)]) {
    let text = wire_json::write_response(ok, data);
    if let Err(why) = fs::write(answer_path, format!("{}\n", text)) {
        eprintln!("the answer file cannot be written: {}", why);
        std::process::exit(2);
    }
}
