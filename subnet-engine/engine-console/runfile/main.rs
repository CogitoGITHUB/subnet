//! One job: the five commands — parse, render, render-rich, roundtrip, todos — one file path each.
//! provisional 2026-07-17
//! alongside the binary target in Cargo.toml.
//!
//! This binary exists for the one by-hand run allowed.
//! Nothing here is automatic, nothing writes outside /tmp unless it is told to,
//! and every failure is named rather than turned into a quiet zero.

use std::time::Instant;

use runfile::buffer::Buffer;
use runfile::parser::{parse, Node};
use runfile::plain::render_plain;
use runfile::rendering::{boxview, contract_files, edition, view};
use runfile::rich::render_rich;
use runfile::rust_exports::parse_document;

/// The columns the rich render draws into when the caller names none. The
/// binary cannot ask the terminal, so it picks a phone's width and says so.
const RICH_DEFAULT_WIDTH: usize = 40;

// usage prints how the binary is called, so a wrong call says what the
// right one is.
/// Say how to call the binary: the five commands and the one file path they take.
fn usage() {
    eprintln!("usage: runfile <parse|render|render-rich|roundtrip|todos> <file>  or  runfile index <folder>");
    eprintln!("       runfile <load|reload|links|backlinks|broken|names|resolve|embed|rules|facts|cards|routines|practice|coverage> [args]  or  runfile new FILE (text on stdin)");
    eprintln!("       runfile bibliography FOLDER  or  runfile cite FOLDER NAME [--title]");
    eprintln!(
        "       runfile progress FILE [--level N] [done|skip|back|pause|resume|level STEP [VALUE]]"
    );
    eprintln!("       runfile due FILE [--level N]  or  runfile alerts FILE [--notify]");
    eprintln!("       runfile walk FILE [--level N] [done|skip|back|pause|resume|level VALUE]");
    eprintln!("       runfile marks FILE  or  runfile overview FILE [--level N]");
    eprintln!("       runfile history FILE  or  runfile week FILE  or  runfile chain FILE");
    eprintln!("       runfile numbers FILE");
    eprintln!("       runfile dashboard FOLDER [--json] [--fill] [--deep] [--watch]");
    eprintln!(
        "       runfile view FILE [--json] [--width N] [--plain] [--contracts] [--read] [--flat]"
    );
    eprintln!("       runfile type FILE  (the file type the page reads as)");
}
// main reads the command and the file, and hands the work to the one
// command that knows it.

/// Read the file, run the one command named, and exit with the code it earns.
/// The file a view command names, wherever it sits among the view's options.
fn view_path(args: &[String]) -> Option<String> {
    let mut i = 2usize;
    while i < args.len() {
        match args[i].as_str() {
            "--plain" | "--contracts" | "--flat" | "--read" | "--keep-pins" | "--json" => i += 1,
            "--width" => i += 2,
            a if a.starts_with("--") => i += 1,
            a => return Some(a.to_string()),
        }
    }
    None
}

fn page_anchor(path: &str) -> std::path::PathBuf {
    match std::env::var("CONSOLE_PAGE_DIR") {
        Ok(d) if !d.is_empty() => std::path::PathBuf::from(d).join("page.run"),
        _ => std::path::PathBuf::from(path),
    }
}

fn ask_server(cmd: &str) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let port = std::env::var("CONSOLE_SERVER_PORT").unwrap_or_else(|_| String::from("8080"));
    let addr: SocketAddr = format!("127.0.0.1:{}", port)
        .parse()
        .map_err(|_| String::from("bad port"))?;
    let mut s =
        TcpStream::connect_timeout(&addr, Duration::from_millis(500)).map_err(|e| e.to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(60)));
    let req = format!(
        "POST /cmd HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        cmd.len(),
        cmd
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut out = String::new();
    s.read_to_string(&mut out).map_err(|e| e.to_string())?;
    match out.split_once("\r\n\r\n") {
        Some((_, body)) => Ok(body.to_string()),
        None => Err(String::from("no answer")),
    }
}

fn write_file(path: &str, text: &str) -> Result<(), String> {
    let p = std::path::Path::new(path);
    let abs = match std::fs::canonicalize(p) {
        Ok(a) => a,
        Err(_) => {
            let dir = match p.parent() {
                Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
                _ => std::path::PathBuf::from("."),
            };
            let d = std::fs::canonicalize(dir).map_err(|e| e.to_string())?;
            match p.file_name() {
                Some(n) => d.join(n),
                None => return Err(String::from("bad path")),
            }
        }
    };
    let cmd = format!("write {}\n{}", abs.to_string_lossy(), text);
    match ask_server(&cmd) {
        Ok(a) if !a.contains("no folder loaded") => Ok(()),
        _ => {
            std::fs::write(path, text).map_err(|e| e.to_string())?;
            eprintln!("runfile: no server used, file written directly");
            Ok(())
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let server_cmds = [
        "load",
        "reload",
        "links",
        "backlinks",
        "broken",
        "names",
        "resolve",
        "embed",
        "rules",
        "facts",
        "cards",
        "routines",
        "practice",
        "coverage",
    ];
    if args.len() >= 2 && server_cmds.contains(&args[1].as_str()) {
        let mut parts: Vec<String> = args[1..].to_vec();
        if args[1] == "load" && parts.len() > 1 {
            if let Ok(p) = std::fs::canonicalize(&parts[1]) {
                parts[1] = p.to_string_lossy().to_string();
            }
        }
        match ask_server(&parts.join(" ")) {
            Ok(a) => {
                println!("{}", a.trim_end());
                return;
            }
            Err(e) => {
                eprintln!(
                    "runfile: no server ({}), start it with: console-entry serve",
                    e
                );
                std::process::exit(1);
            }
        }
    }
    if args.len() >= 2 && args[1] == "mcp" {
        std::process::exit(runfile::entry::mcp::mcp(&args[2..]));
    }
    if args.len() < 3 {
        usage();
        std::process::exit(2);
    }
    if args.len() >= 3 && args[1] == "new" {
        if std::path::Path::new(&args[2]).exists() {
            eprintln!("runfile: {} exists", args[2]);
            std::process::exit(2);
        }
        let mut body = String::new();
        {
            use std::io::Read;
            let _ = std::io::stdin().read_to_string(&mut body);
        }
        if body.trim().is_empty() {
            eprintln!("runfile: no page text on stdin");
            std::process::exit(2);
        }
        match write_file(&args[2], &body) {
            Ok(()) => {
                println!("created {}", args[2]);
                return;
            }
            Err(e) => {
                eprintln!("runfile: {}", e);
                std::process::exit(1);
            }
        }
    }
    if args[1] == "index" {
        match runfile::database_index_folder::index_folder(std::path::Path::new(&args[2])) {
            Ok(summary) => {
                println!("{}", summary);
                return;
            }
            Err(e) => {
                eprintln!("runfile: {}", e);
                std::process::exit(1);
            }
        }
    }
    // The bibliography of an indexed folder, and the citation of one entry.
    if args[1] == "bibliography" || args[1] == "cite" {
        let folder = std::path::Path::new(&args[2]);
        let db = folder.join(".runfile").join("index.db");
        let store = match runfile::database_file_format::load(&db) {
            Ok(store) => store,
            Err(e) => {
                eprintln!("runfile: cannot read {}: {}", db.display(), e);
                std::process::exit(1);
            }
        };
        let entries = runfile::model_references::bibliography(&store);
        if args[1] == "bibliography" {
            if entries.is_empty() {
                println!("no references");
            }
            for entry in entries {
                let title = if entry.caption.is_empty() {
                    entry.target.clone()
                } else {
                    entry.caption.clone()
                };
                println!(
                    "{}. {}  ({}:{})",
                    entry.number, title, entry.source, entry.line
                );
            }
        } else {
            let name = args.get(3).cloned().unwrap_or_default();
            let with_title = args.iter().any(|a| a == "--title");
            match runfile::model_references::cite(&entries, &name, with_title) {
                Some(word) => println!("{}", word),
                None => {
                    eprintln!("runfile: no reference named {}", name);
                    std::process::exit(1);
                }
            }
        }
        return;
    }
    // The dashboard of an indexed folder: one page of counts and problems.
    if args[1] == "dashboard" {
        let folder = std::path::Path::new(&args[2]);
        let as_json = args.iter().any(|a| a == "--json");
        let fill = args.iter().any(|a| a == "--fill");
        let deep = args.iter().any(|a| a == "--deep");
        let gather = || {
            if deep {
                runfile::dashboard::collect_deep(folder)
            } else {
                runfile::dashboard::collect(folder)
            }
        };
        let show = |dashboard: &runfile::dashboard::Dashboard| {
            if fill {
                match runfile::dashboard::fill(folder, dashboard) {
                    Ok(path) => println!("wrote {}", path),
                    Err(e) => {
                        eprintln!("runfile: {}", e);
                        std::process::exit(1);
                    }
                }
            } else if as_json {
                println!("{}", runfile::dashboard::render::json_text(dashboard));
            } else {
                print!("{}", runfile::dashboard::render::text(dashboard));
            }
        };
        if args.iter().any(|a| a == "--watch") {
            let db = folder.join(".runfile").join("index.db");
            let stamp = || std::fs::metadata(&db).and_then(|m| m.modified()).ok();
            let mut last = stamp();
            loop {
                match gather() {
                    Ok(dashboard) => show(&dashboard),
                    Err(e) => eprintln!("runfile: {}", e),
                }
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    let now = stamp();
                    if now != last {
                        last = now;
                        break;
                    }
                }
            }
        }
        match gather() {
            Ok(dashboard) => show(&dashboard),
            Err(e) => {
                eprintln!("runfile: {}", e);
                std::process::exit(1);
            }
        }
        return;
    }
    let command = args[1].clone();
    let path = if command == "view" {
        match view_path(&args) {
            Some(p) => p,
            None => {
                usage();
                std::process::exit(2);
            }
        }
    } else {
        args[2].clone()
    };
    contract_files::set_page(&path);
    if let Some(folder) = runfile::block_registry::load_near(&page_anchor(&path)) {
        eprintln!("runfile: block types from {}", folder);
    }

    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("runfile: cannot read {}: {}", path, e);
            std::process::exit(2);
        }
    };

    match command.as_str() {
        // Print the payload document on stdout, and the parse time on stderr,
        // so the document can be redirected to a file and still be parseable.
        // Print the page formatted for a terminal: numbers, frames, colour.
        "view" => {
            let (mut width, mut plain, mut i) = (56usize, false, 2usize);
            let mut contracts = false;
            let mut flat = false;
            let mut json = false;
            while i < args.len() {
                if args[i] == path {
                    i += 1;
                    continue;
                }
                if args[i] == "--plain" {
                    plain = true;
                } else if args[i] == "--contracts" {
                    contracts = true;
                } else if args[i] == "--flat" {
                    flat = true;
                } else if args[i] == "--json" {
                    json = true;
                } else if args[i] == "--read" {
                    boxview::set_read(true);
                } else if args[i] == "--keep-pins" {
                    boxview::set_keep(true);
                } else if args[i] == "--width" && i + 1 < args.len() {
                    width = args[i + 1].parse().unwrap_or(56);
                    i += 1;
                }
                i += 1;
            }
            if json {
                print!("{}", boxview::render_json(&text, width, plain, contracts));
            } else if flat {
                print!("{}", view::render_view(&text, width, plain, contracts));
            } else {
                print!("{}", boxview::render_boxes(&text, width, plain, contracts));
            }
        }
        "type" => match runfile::filetypes::filetypes::detect_type(&text) {
            Some(name) => println!("{name}"),
            None => println!("default"),
        },
        "contracts" => {
            let text = match boxview::fill_page(&text) {
                Ok((new, _)) => {
                    if new != text {
                        if let Err(e) = write_file(&path, &new) {
                            eprintln!("runfile: cannot write {}: {}", path, e);
                            std::process::exit(2);
                        }
                    }
                    new
                }
                Err(e) => {
                    eprintln!("runfile: {}", e);
                    std::process::exit(2);
                }
            };
            let mut stack: Vec<(String, String)> = Vec::new();
            let mut found: Vec<(String, String, String)> = Vec::new();
            let mut answered: Vec<String> = Vec::new();
            let lines: Vec<&str> = text.lines().collect();
            let mut k = 0;
            while k < lines.len() {
                let l = lines[k].trim();
                if l == "contract start" {
                    let mut id = String::new();
                    let mut q = String::new();
                    k += 1;
                    while k < lines.len() && lines[k].trim() != "contract end" {
                        let t = lines[k].trim();
                        if let Some(v) = t.strip_prefix("id:") {
                            id = v.trim().to_string();
                        }
                        if let Some(v) = t.strip_prefix("question:") {
                            q = v.trim().to_string();
                        }
                        k += 1;
                    }
                    let at = match stack.last() {
                        Some(s) => format!("{} {}", s.0, s.1),
                        None => String::new(),
                    };
                    found.push((id, at, q));
                } else if l == "answer start" {
                    let mut id = String::new();
                    let mut body = false;
                    k += 1;
                    while k < lines.len() && lines[k].trim() != "answer end" {
                        let t = lines[k].trim();
                        if let Some(v) = t.strip_prefix("for:") {
                            id = v.trim().to_string();
                        } else if !t.starts_with("asked:") && !t.is_empty() {
                            body = true;
                        }
                        k += 1;
                    }
                    let at = match stack.last() {
                        Some(s) => format!("{} {}", s.0, s.1),
                        None => String::new(),
                    };
                    if body {
                        answered.push(format!("{}|{}", id, at));
                    }
                } else if let Some(n) = l.strip_suffix(" start") {
                    if !n.contains(" ") {
                        stack.push((n.to_string(), String::new()));
                    }
                } else if let Some(n) = l.strip_suffix(" end") {
                    if !n.contains(" ") {
                        stack.pop();
                    }
                } else if let Some(v) = l.strip_prefix("name:") {
                    if let Some(s) = stack.last_mut() {
                        if s.1.is_empty() {
                            s.1 = v.trim().to_string();
                        }
                    }
                }
                k += 1;
            }
            let all = args.iter().skip(3).any(|a| a == "--all");
            let open: Vec<&(String, String, String)> = found
                .iter()
                .filter(|f| all || !answered.contains(&format!("{}|{}", f.0, f.1)))
                .collect();
            println!("{}: {}", if all { "all" } else { "open" }, open.len());
            for f in open {
                let done = answered.contains(&format!("{}|{}", f.0, f.1));
                println!(
                    "\n{}  {}{}\n{}",
                    f.0,
                    f.1,
                    if done { "  [answered]" } else { "" },
                    f.2
                );
            }
        }
        // Add an empty answer slot under every question that has none; never touches an answer.
        "fill" => match boxview::fill_page(&text) {
            Ok((new, report)) => {
                if new != text {
                    if let Err(e) = write_file(&path, &new) {
                        eprintln!("runfile: cannot write {}: {}", path, e);
                        std::process::exit(2);
                    }
                }
                for l in report {
                    println!("{}", l);
                }
            }
            Err(e) => {
                eprintln!("runfile: {}", e);
                std::process::exit(2);
            }
        },
        "edition" => {
            let mut width = 0usize;
            let mut lines = 0usize;
            let mut margin = 0usize;
            let mut paper = String::new();
            let mut i = 3usize;
            while i + 1 < args.len() {
                if args[i] == "--width" {
                    width = args[i + 1].parse().unwrap_or(0);
                }
                if args[i] == "--lines" {
                    lines = args[i + 1].parse().unwrap_or(0);
                }
                if args[i] == "--margin" {
                    margin = args[i + 1].parse().unwrap_or(0);
                }
                if args[i] == "--paper" {
                    paper = args[i + 1].to_lowercase();
                }
                i += 1;
            }
            let (pw, pl) = match paper.as_str() {
                "" => (56, 40),
                "a6" => (40, 30),
                "a5" => (50, 40),
                "a4" => (66, 52),
                "letter" => (68, 50),
                _ => {
                    eprintln!("unknown paper: {} (a6 a5 a4 letter)", paper);
                    std::process::exit(1);
                }
            };
            if width == 0 {
                width = pw;
            }
            if lines == 0 {
                lines = pl;
            }
            print!("{}", edition::render(&text, &path, width, lines, margin));
        }
        "parse" => {
            let started = Instant::now();
            let document = parse_document(&path, &text);
            let elapsed = started.elapsed();
            print!("{}", document);
            eprintln!("parse-ms: {}", elapsed.as_millis());
        }
        // Print the plain render: the marks are gone, the content is not.
        "render" => {
            print!("{}", render_plain(&text));
        }
        // Print the rich render: the same content, drawn with unicode.
        "render-rich" => {
            print!("{}", render_rich(&text, RICH_DEFAULT_WIDTH));
        }
        // Say whether the tree prints back to the identical bytes.
        "roundtrip" => {
            let buffer = Buffer::from_text(&text);
            let tree = parse(&buffer);
            let printed = tree.print_back(&buffer);
            if tree.round_trips(&buffer) {
                println!("roundtrip: identical ({} bytes)", printed.len());
            } else {
                println!("roundtrip: not identical ({} bytes out)", printed.len());
                std::process::exit(1);
            }
        }
        // List every todo in the page. A todo may sit on any block and inside
        // any comment, so the whole page is read line by line.
        "todos" => {
            let buffer = Buffer::from_text(&text);
            let tree = parse(&buffer);
            let mut opaque: Vec<(usize, usize)> = Vec::new();
            collect_opaque_bodies(&tree.nodes, &buffer, &mut opaque);
            for line in todo_lines(&text, &opaque) {
                println!("{}", line);
            }
        }
        // Append one progress event to the ledger, then print the checklist:
        // a track's steps in their order, with the state the events give.
        // --level N shows the track as a walk at level N sees it.
        "progress" => {
            let ledger = runfile::model_progress::ledger_path(std::path::Path::new(&path));
            let mut level: u32 = 1;
            let mut rest: Vec<String> = Vec::new();
            let mut i = 3usize;
            while i < args.len() {
                if args[i] == "--level" && i + 1 < args.len() {
                    level = args[i + 1].parse().unwrap_or(1);
                    i += 2;
                } else {
                    rest.push(args[i].clone());
                    i += 1;
                }
            }
            if rest.len() >= 2 {
                let event = rest[0].clone();
                let step = rest[1].clone();
                let value = rest.get(2).cloned().unwrap_or_default();
                match runfile::model_progress::append(&ledger, &step, &event, &value, "cli") {
                    Ok(ev) => println!("{} {} at {}", ev.event, ev.step, ev.at),
                    Err(e) => {
                        eprintln!("runfile: {}", e);
                        std::process::exit(2);
                    }
                }
            }
            let events = runfile::model_progress::read_events(&ledger);
            let states = runfile::model_progress::states(&events);
            let refs = match runfile::machine_track_files::expand(
                std::path::Path::new(&path),
                &mut Vec::new(),
            ) {
                Ok(refs) => refs,
                Err(e) => {
                    eprintln!("runfile: {}", e);
                    std::process::exit(2);
                }
            };
            let mut steps = runfile::model_progress::visible_steps(&refs, level);
            for cycle in runfile::model_progress::prerequisite_cycles(&refs) {
                eprintln!("runfile: prerequisite cycle: {}", cycle.join(" -> "));
            }
            for s in &states {
                if !steps.contains(&s.step) {
                    steps.push(s.step.clone());
                }
            }
            if steps.is_empty() {
                println!("no steps: no reference blocks and no events");
            }
            for step in steps {
                match runfile::model_progress::state_of(&states, &step) {
                    Some(s) => println!(
                        "[{}] {}  ({})",
                        if s.state == "done" { "x" } else { " " },
                        step,
                        s.state
                    ),
                    None => println!("[ ] {}  (pending)", step),
                }
            }
        }
        // What is due now: the steps of a walk whose period has passed
        // or that were never done. --level N walks the track at level N.
        "due" => {
            let mut level: u32 = 1;
            let mut i = 3usize;
            while i < args.len() {
                if args[i] == "--level" && i + 1 < args.len() {
                    level = args[i + 1].parse().unwrap_or(1);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            let ledger = runfile::model_progress::ledger_path(std::path::Path::new(&path));
            let events = runfile::model_progress::read_events(&ledger);
            let states = runfile::model_progress::states(&events);
            let refs = match runfile::machine_track_files::expand(
                std::path::Path::new(&path),
                &mut Vec::new(),
            ) {
                Ok(refs) => refs,
                Err(e) => {
                    eprintln!("runfile: {}", e);
                    std::process::exit(2);
                }
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let due = runfile::model_progress::due_steps(&refs, &states, level, now);
            if due.is_empty() {
                println!("nothing due at level {}", level);
            }
            for step in due {
                println!("[ ] {}", step);
            }
        }
        // Every mark in the page, grouped by kind.
        "marks" => {
            let records = runfile::database_index_marks::mark_records(&path, &text);
            if records.is_empty() {
                println!("no marks");
            }
            let mut kinds: Vec<String> = Vec::new();
            for r in &records {
                if let Some(m) = r.field("mark") {
                    if !kinds.iter().any(|k| k == m) {
                        kinds.push(m.to_string());
                    }
                }
            }
            for kind in kinds {
                println!("{}:", kind);
                for r in &records {
                    if r.field("mark") == Some(kind.as_str()) {
                        println!(
                            "  {}  line {}",
                            r.field("name").unwrap_or(""),
                            r.field("line").unwrap_or("")
                        );
                    }
                }
            }
        }
        // The track overview: levels as rows.
        "overview" => {
            let refs = match runfile::machine_track_files::expand(
                std::path::Path::new(&path),
                &mut Vec::new(),
            ) {
                Ok(refs) => refs,
                Err(e) => {
                    eprintln!("runfile: {}", e);
                    std::process::exit(2);
                }
            };
            let mut top = refs.iter().map(|r| r.level).max().unwrap_or(1);
            let mut i = 3usize;
            while i < args.len() {
                if args[i] == "--level" && i + 1 < args.len() {
                    top = args[i + 1].parse().unwrap_or(top);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            for level in 1..=top {
                println!("level {}", level);
                for r in refs.iter().filter(|r| r.level == level) {
                    let extra = if r.minutes > 0 {
                        format!("  {} min", r.minutes)
                    } else {
                        String::new()
                    };
                    println!("  {}{}", r.target, extra);
                }
            }
        }
        // One line per day that has events.
        "history" => {
            let ledger = runfile::model_progress::ledger_path(std::path::Path::new(&path));
            let events = runfile::model_progress::read_events(&ledger);
            let days = runfile::model_progress::history(&events);
            if days.is_empty() {
                println!("no events yet");
            }
            let streak = runfile::model_progress::streak(&events);
            for (day, done, skipped) in days {
                let (y, m, d) = runfile::model_progress::civil(day);
                println!(
                    "{:04}-{:02}-{:02}  done {}  skipped {}  streak {}",
                    y, m, d, done, skipped, streak
                );
            }
        }
        // The last seven days as a grid.
        "week" => {
            let ledger = runfile::model_progress::ledger_path(std::path::Path::new(&path));
            let events = runfile::model_progress::read_events(&ledger);
            println!("{}", runfile::model_progress::week_grid(&events));
        }
        // Walk: show the current step, and take one action on it.
        "walk" => {
            let ledger = runfile::model_progress::ledger_path(std::path::Path::new(&path));
            let mut level: u32 = 1;
            let mut action: Option<String> = None;
            let mut value = String::new();
            let mut i = 3usize;
            while i < args.len() {
                if args[i] == "--level" && i + 1 < args.len() {
                    level = args[i + 1].parse().unwrap_or(1);
                    i += 2;
                } else if args[i].starts_with("--") {
                    i += 1;
                } else if action.is_none() {
                    action = Some(args[i].clone());
                    i += 1;
                } else {
                    value = args[i].clone();
                    i += 1;
                }
            }
            let events = runfile::model_progress::read_events(&ledger);
            let states = runfile::model_progress::states(&events);
            let refs = match runfile::machine_track_files::expand(
                std::path::Path::new(&path),
                &mut Vec::new(),
            ) {
                Ok(refs) => refs,
                Err(e) => {
                    eprintln!("runfile: {}", e);
                    std::process::exit(2);
                }
            };
            let steps = runfile::model_progress::visible_steps(&refs, level);
            if let Some(action) = action {
                match runfile::model_progress::current_step(&steps, &states) {
                    None => println!("the walk is done"),
                    Some(step) => {
                        if let Err(e) =
                            runfile::model_progress::append(&ledger, &step, &action, &value, "walk")
                        {
                            eprintln!("runfile: {}", e);
                            std::process::exit(2);
                        }
                    }
                }
            }
            let events = runfile::model_progress::read_events(&ledger);
            let states = runfile::model_progress::states(&events);
            match runfile::model_progress::current_step(&steps, &states) {
                Some(step) => {
                    let reference = refs.iter().find(|r| r.target == step);
                    println!(
                        "{}",
                        runfile::model_progress::walk_line(
                            reference,
                            runfile::model_progress::state_of(&states, &step)
                        )
                    );
                    println!("actions: done skip back pause resume level");
                }
                None => println!("the walk is done"),
            }
        }
        // The chain of tracks: this one, then its next ones.
        "chain" => match runfile::machine_track_files::chain(std::path::Path::new(&path)) {
            Ok(paths) => {
                for p in &paths {
                    println!("{}", p.display());
                }
                for p in &paths {
                    match runfile::machine_track_files::parallel(p) {
                        Ok(side) => {
                            for s in side {
                                println!("  beside {}: {}", p.display(), s.display());
                            }
                        }
                        Err(e) => eprintln!("runfile: {}", e),
                    }
                }
            }
            Err(e) => {
                eprintln!("runfile: {}", e);
                std::process::exit(2);
            }
        },
        // What is due, as alerts; --notify sends them to the phone.
        "alerts" => {
            let ledger = runfile::model_progress::ledger_path(std::path::Path::new(&path));
            let events = runfile::model_progress::read_events(&ledger);
            let states = runfile::model_progress::states(&events);
            let refs = match runfile::machine_track_files::expand(
                std::path::Path::new(&path),
                &mut Vec::new(),
            ) {
                Ok(refs) => refs,
                Err(e) => {
                    eprintln!("runfile: {}", e);
                    std::process::exit(2);
                }
            };
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let lines = runfile::model_progress::alerts(&refs, &states, 1, now);
            if lines.is_empty() {
                println!("no alerts");
            }
            for line in &lines {
                println!("{}", line);
            }
            if args.iter().any(|a| a == "--notify") {
                for line in &lines {
                    let sent = std::process::Command::new("notify-send")
                        .args(["Track", line])
                        .status()
                        .map(|s| s.success())
                        .unwrap_or(false);
                    if !sent {
                        let _ = std::process::Command::new("omalauncher")
                            .args(["notify", "Track", line])
                            .status();
                    }
                }
            }
        }
        // The running counters: figures, tables and examples.
        "numbers" => {
            let buffer = Buffer::from_text(&text);
            let tree = parse(&buffer);
            let numbers = runfile::numbering::HeadingNumbers::of(&tree);
            if numbers.labels().is_empty() {
                println!("nothing counted");
            }
            for l in numbers.labels() {
                println!("{} {}  line {}  {}", l.kind, l.number, l.line, l.caption);
            }
        }
        other => {
            eprintln!("runfile: no command named {}", other);
            usage();
            std::process::exit(2);
        }
    }
}

// collect_opaque_bodies gathers the line ranges of the bodies of the opaque
// blocks in the tree. A code body is not read as runfile, so a todo written
// there is not a todo of the page.
fn collect_opaque_bodies(nodes: &[Node], buffer: &Buffer, out: &mut Vec<(usize, usize)>) {
    for node in nodes {
        if let Node::Block(block) = node {
            if block.is_opaque() {
                let end_line = buffer.line_at(block.span.end);
                if end_line > block.line + 1 {
                    out.push((block.line + 1, end_line - 1));
                }
            }
            collect_opaque_bodies(&block.children, buffer, out);
        }
    }
}

// todo_lines reads the page line by line and answers every todo it holds. The
// page is read as a whole and not through the tree, because the tree knows a
// declaration only when the line is straight under the start line, and a todo
// must be found wherever it is written.
fn todo_lines(text: &str, opaque: &[(usize, usize)]) -> Vec<String> {
    let mut found = Vec::new();
    for (index, line) in text.split('\n').enumerate() {
        let number = index + 1;
        let hidden = opaque
            .iter()
            .any(|(first, last)| number >= *first && number <= *last);
        if hidden {
            continue;
        }
        let trimmed = line.trim_start();
        if let Some(words) = trimmed.strip_prefix("todo:") {
            found.push(format!("todo line {}: {}", number, words.trim()));
        }
    }
    found
}
