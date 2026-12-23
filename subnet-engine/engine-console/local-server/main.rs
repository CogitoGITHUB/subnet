mod profiles;
mod terminal;
mod ws;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process;
use std::fs::OpenOptions;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn socket_path() -> PathBuf {
    match env::var("CONSOLE_SERVER_SOCKET") {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => {
            let home = env::var("HOME").unwrap_or_else(|_| String::from("."));
            PathBuf::from(home)
                .join(".local")
                .join("state")
                .join("console")
                .join("server.sock")
        }
    }
}

fn ask(line: &str) -> Result<String, String> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path)
        .map_err(|e| format!("no server at {}: {}", path.display(), e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(b"\n").map_err(|e| e.to_string())?;
    let mut answer = String::new();
    BufReader::new(&stream)
        .read_line(&mut answer)
        .map_err(|e| e.to_string())?;
    Ok(answer.trim_end().to_string())
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

struct DevState {
    running: bool,
    names: String,
    last: String,
}

fn console_bin() -> PathBuf {
    match env::var("CONSOLE_ENTRY_BIN") {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => {
            let data = match env::var("XDG_DATA_HOME") {
                Ok(p) if !p.is_empty() => PathBuf::from(p),
                _ => {
                    let home = env::var("HOME").unwrap_or_else(|_| String::from("."));
                    PathBuf::from(home).join(".local").join("share")
                }
            };
            data.join("pm").join("prefix").join("console").join("current").join("bin").join("console-entry")
        }
    }
}

fn dev_log_path() -> PathBuf {
    match socket_path().parent() {
        Some(p) => p.join("dev.log"),
        None => PathBuf::from("dev.log"),
    }
}

fn start_dev(names: Vec<String>, dev: &Arc<Mutex<DevState>>) -> String {
    let label = if names.is_empty() { String::from("console") } else { names.join(" ") };
    {
        let mut state = dev.lock().unwrap();
        if state.running {
            return format!("busy {}", state.names);
        }
        state.running = true;
        state.names = label.clone();
    }
    let started_label = label.clone();
    let shared = Arc::clone(dev);
    thread::spawn(move || {
        let mut command = Command::new(console_bin());
        command.arg("dev-local").args(&names).stdin(Stdio::null());
        match OpenOptions::new().create(true).append(true).open(dev_log_path()) {
            Ok(log) => {
                match log.try_clone() {
                    Ok(second) => {
                        command.stdout(Stdio::from(log)).stderr(Stdio::from(second));
                    }
                    Err(_) => {
                        command.stdout(Stdio::null()).stderr(Stdio::null());
                    }
                }
            }
            Err(_) => {
                command.stdout(Stdio::null()).stderr(Stdio::null());
            }
        }
        let result = match command.status() {
            Ok(status) => format!("rc {} {}", status.code().unwrap_or(-1), label),
            Err(e) => format!("spawn failed {} {}", e, label),
        };
        let mut state = shared.lock().unwrap();
        state.running = false;
        state.last = result;
    });
    format!("started {}", started_label)
}

fn read_db(db: &Arc<Mutex<Option<runfile::database_store::Store>>>, f: impl FnOnce(&runfile::database_store::Store) -> String) -> String {
    let guard = db.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(store) => f(store),
        None => String::from("error no index, run load FOLDER first"),
    }
}
static ROOT: Mutex<Option<String>> = Mutex::new(None);
pub(crate) fn state_dir() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| String::from("."));
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join("console")
}
fn state_text(name: &str) -> Option<String> {
    let t = fs::read_to_string(state_dir().join(name)).ok()?;
    let t = t.trim().to_string();
    if t.is_empty() { None } else { Some(t) }
}
fn web_interface_dir() -> PathBuf {
    if let Ok(p) = env::var("CONSOLE_WEB_INTERFACE_DIR") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    if let Some(p) = state_text("web-interface-dir") {
        if PathBuf::from(&p).join("index.html").is_file() {
            return PathBuf::from(p);
        }
    }
    if let Some(r) = state_text("root") {
        let d = PathBuf::from(r)
            .join("web-interface");
        if d.join("index.html").is_file() {
            return d;
        }
    }
    PathBuf::from("web-interface")
}
fn git_out(dir: &std::path::Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
fn git_report(file: &str) -> String {
    let mut p = PathBuf::from(file);
    if p.is_relative() {
        let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(r) = root {
            p = PathBuf::from(r).join(p);
        }
    }
    let dir = if p.is_dir() {
        p.clone()
    } else {
        p.parent().map(|x| x.to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
    };
    let repo = match git_out(&dir, &["rev-parse", "--show-toplevel"]) {
        Some(r) => r,
        None => return format!("error no git repo or git missing for {}", file),
    };
    let yn = |b: bool| if b { "yes" } else { "no" };
    let name = git_out(&dir, &["config", "user.name"]).is_some();
    let email = git_out(&dir, &["config", "user.email"]).is_some();
    let target = p.to_string_lossy().to_string();
    let state = match git_out(&dir, &["status", "--porcelain", "--", target.as_str()]) {
        Some(s) if s.is_empty() => "clean",
        Some(_) => "dirty",
        None => "unknown",
    };
    format!("git {} name {} email {} {}", repo, yn(name), yn(email), state)
}
fn handle(words: &[&str], programs: &mut BTreeMap<String, String>, started: u64, dev: &Arc<Mutex<DevState>>, db: &Arc<Mutex<Option<runfile::database_store::Store>>>) -> (String, bool) {
    match words {
        ["ping"] => (String::from("pong"), false),
        ["status"] => (
            format!("up pid {} since {} programs {}", process::id(), started, programs.len()),
            false,
        ),
        ["register", name, mode] => {
            programs.insert(name.to_string(), mode.to_string());
            (String::from("ok"), false)
        }
        ["unregister", name] => {
            programs.remove(*name);
            (String::from("ok"), false)
        }
        ["list"] => {
            let rows: Vec<String> = programs.iter().map(|(k, v)| format!("{} {}", k, v)).collect();
            (format!("programs {}", rows.join(";")), false)
        }
        ["dev", names @ ..] => (start_dev(names.iter().map(|n| n.to_string()).collect(), dev), false),
        ["dev-status"] => {
            let state = dev.lock().unwrap();
            let mode = if state.running { "running" } else { "idle" };
            (format!("dev {} {} last {}", mode, state.names, state.last), false)
        }
        ["links", rest @ ..] if !rest.is_empty() => {
            let file = rest.join(" ");
            (read_db(db, |s| {
                let rows: Vec<String> = s.of_kind("link").iter()
                    .filter(|r| r.source == file)
                    .map(|r| format!("{} {} {} {}", r.field("name").unwrap_or(""), r.field("target").unwrap_or(""), r.field("relation").unwrap_or(""), r.field("mode").unwrap_or("")))
                    .collect();
                format!("links {} {}", rows.len(), rows.join(";"))
            }), false)
        }
        ["rules"] => (read_db(db, |s| {
            let rows: Vec<String> = s.of_kind("mark").iter()
                .filter(|r| r.field("mark") == Some("rule"))
                .map(|r| format!("{}:{} {}", r.source, r.field("line").unwrap_or("0"), r.field("name").unwrap_or("")))
                .collect();
            format!("rules {} {}", rows.len(), rows.join(";"))
        }), false),
        ["facts"] => (read_db(db, |s| {
            let rows: Vec<String> = s.of_kind("mark").iter()
                .filter(|r| r.field("mark") == Some("fact"))
                .map(|r| format!("{}:{} {}", r.source, r.field("line").unwrap_or("0"), r.field("name").unwrap_or("")))
                .collect();
            format!("facts {} {}", rows.len(), rows.join(";"))
        }), false),
        ["cards"] => (read_db(db, |s| {
            let rows: Vec<String> = s.of_kind("mark").iter()
                .filter(|r| r.field("mark") == Some("card"))
                .map(|r| format!("{}:{} {}", r.source, r.field("line").unwrap_or("0"), r.field("name").unwrap_or("")))
                .collect();
            format!("cards {} {}", rows.len(), rows.join(";"))
        }), false),
        ["routines"] => (read_db(db, |s| {
            let rows: Vec<String> = s.of_kind("track-item").iter()
                .filter(|r| !r.field("every").unwrap_or("").is_empty())
                .map(|r| format!("{}:{} {} {}", r.source, r.field("line").unwrap_or("0"), r.field("target").unwrap_or(""), r.field("every").unwrap_or("")))
                .collect();
            format!("routines {} {}", rows.len(), rows.join(";"))
        }), false),
        ["coverage"] => (read_db(db, |s| {
            use std::collections::HashSet;
            let marks = s.of_kind("mark");
            let steps: HashSet<String> = s.of_kind("track-item").iter()
                .filter_map(|r| r.field("target")).map(|t| t.to_string()).collect();
            let cards: HashSet<String> = marks.iter()
                .filter(|r| r.field("mark") == Some("card"))
                .filter_map(|r| r.field("name")).map(|n| n.to_string()).collect();
            let named = |kind: &str| -> Vec<String> {
                marks.iter().filter(|r| r.field("mark") == Some(kind))
                    .map(|r| r.field("name").unwrap_or("").to_string()).collect()
            };
            let uncovered = |all: Vec<String>, covered: &HashSet<String>| -> Vec<String> {
                all.into_iter().filter(|n| !covered.contains(n)).collect()
            };
            let rules = uncovered(named("rule"), &steps);
            let facts = uncovered(named("fact"), &cards);
            let empty_chapters: Vec<String> = s.of_kind("block").iter()
                .filter(|b| b.field("block") == Some("chapter"))
                .filter(|b| {
                    let start = b.field("line").and_then(|l| l.parse::<u32>().ok()).unwrap_or(0);
                    let end = b.field("end-line").and_then(|l| l.parse::<u32>().ok()).unwrap_or(0);
                    !marks.iter().any(|m| {
                        m.source == b.source
                            && m.field("line").and_then(|l| l.parse::<u32>().ok())
                                .map(|l| l >= start && l <= end).unwrap_or(false)
                    })
                })
                .map(|b| format!("{}:{}", b.source, b.field("line").unwrap_or("0")))
                .collect();
            let list = |names: &[String]| if names.is_empty() { String::from("-") } else { names.join(",") };
            format!("coverage rules {} facts {} chapters {} {}",
                    list(&rules), list(&facts), empty_chapters.len(), list(&empty_chapters))
        }), false),
        ["dashboard"] => (read_db(db, |s| {
            let d = runfile::dashboard::from_store(std::path::Path::new(""), s);
            format!("dashboard files {} blocks {} names {} links {} broken {} todos {} references {} layouts {} tracks {} hubs {}",
                d.files, d.blocks, d.names, d.links, d.broken.len(), d.todos,
                d.references, d.layouts, d.tracks.len(),
                d.hubs.iter().map(|h| format!("{}:{}", h.name, h.value)).collect::<Vec<String>>().join(","))
        }), false),
        ["practice"] => (read_db(db, |s| {
            let rows: Vec<String> = s.of_kind("mark").iter()
                .filter(|r| r.field("mark") == Some("card"))
                .map(|r| {
                    let name = r.field("name").unwrap_or("");
                    let last = s.of_kind("progress-event").iter()
                        .filter(|e| e.field("step") == Some(name) && e.field("event") == Some("done"))
                        .filter_map(|e| e.field("at").and_then(|a| a.parse::<u64>().ok()))
                        .max();
                    format!("{}:{} {} {}", r.source, r.field("line").unwrap_or("0"), name,
                            last.map(|a| a.to_string()).unwrap_or_else(|| String::from("never")))
                })
                .collect();
            format!("practice {} {}", rows.len(), rows.join(";"))
        }), false),
        ["resolve", rest @ ..] if !rest.is_empty() => {
            let target = rest.join(" ");
            (read_db(db, |s| {
                match runfile::database_index_links::resolve_target(s, &target) {
                    Some(place) => format!("resolve {} {} {}", place.scope, place.source, place.line),
                    None => String::from("resolve none"),
                }
            }), false)
        }
        ["embed", rest @ ..] if !rest.is_empty() => {
            let target = rest.join(" ");
            (read_db(db, |s| {
                match runfile::database_index_links::embed_span(s, &target) {
                    Some(span) => format!("embed {} {} {} {}", span.source, span.start, span.end, span.block),
                    None => String::from("embed none"),
                }
            }), false)
        }
        ["backlinks", rest @ ..] if !rest.is_empty() => {
            let target = rest.join(" ");
            (read_db(db, |s| {
                let rows: Vec<String> = runfile::database_index_links::backlinks_of(s, &target)
                    .iter().map(|(k, r)| format!("{} {}", k, r)).collect();
                format!("backlinks {} {}", rows.len(), rows.join(";"))
            }), false)
        }
        ["broken"] => (read_db(db, |s| {
            let rows: Vec<String> = runfile::database_index_links::broken_links(s)
                .iter().map(|(p, t)| format!("{} {}", p, if t.is_empty() { "<nothing>" } else { t.as_str() })).collect();
            format!("broken {} {}", rows.len(), rows.join(";"))
        }), false),
        ["names"] => (read_db(db, |s| {
            let rows: Vec<String> = s.of_kind("name").iter()
                .map(|r| format!("{} {}", r.field("name").unwrap_or(""), r.source))
                .collect();
            format!("names {} {}", rows.len(), rows.join(";"))
        }), false),
        ["marks"] => (read_db(db, |s| {
            let rows: Vec<String> = s.of_kind("mark").iter()
                .map(|r| format!("{} {} {} {}", r.field("mark").unwrap_or(""), r.field("name").unwrap_or(""), r.source, r.field("line").unwrap_or("")))
                .collect();
            format!("marks {} {}", rows.len(), rows.join(";"))
        }), false),
        ["tracks"] => (read_db(db, |s| {
            let rows: Vec<String> = s.of_kind("file").iter()
                .filter(|r| r.field("kind") == Some("track"))
                .map(|r| format!("{} {}", r.key, r.field("title").unwrap_or("")))
                .collect();
            format!("tracks {} {}", rows.len(), rows.join(";"))
        }), false),
        ["due", name, rest @ ..] => {
            let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match root {
                None => (String::from("error no folder loaded, run load FOLDER first"), false),
                Some(root) => {
                    let path = if PathBuf::from(name).is_absolute() {
                        PathBuf::from(name)
                    } else {
                        PathBuf::from(&root).join(name)
                    };
                    let level: u32 = rest.first().and_then(|s| s.parse().ok()).unwrap_or(1);
                    match runfile::machine_track_files::compiled(&path) {
                        Err(e) => (format!("error {}", e.replace("\n", " ")), false),
                        Ok(tracks) => match runfile::machine_track_files::expand(&path, &mut Vec::new()) {
                            Err(e) => (format!("error {}", e.replace("\n", " ")), false),
                            Ok(refs) => {
                                let states = runfile::model_progress::compiled_states(&tracks);
                                let now = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_secs())
                                    .unwrap_or(0);
                                let due = runfile::model_progress::due_steps(&refs, &states, level, now);
                                (format!("due {} {}", due.len(), due.join(";")), false)
                            }
                        }
                    }
                }
            }
        }
        [event, name, step, rest @ ..]
            if ["done", "skip", "back", "pause", "resume", "level", "rename"].contains(&event) =>
        {
            let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match root {
                None => (String::from("error no folder loaded, run load FOLDER first"), false),
                Some(root) => {
                    let path = if PathBuf::from(name).is_absolute() {
                        PathBuf::from(name)
                    } else {
                        PathBuf::from(&root).join(name)
                    };
                    let ledger = runfile::model_progress::ledger_path(&path);
                    let value = rest.first().map(|s| s.to_string()).unwrap_or_default();
                    match runfile::model_progress::append(&ledger, step, event, &value, "server") {
                        Ok(ev) => {
                            if let Some(store) = db.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                                let dir = PathBuf::from(&root);
                                let _ = runfile::database_index_tracks::index_progress(store, &dir);
                                let _ = runfile::database_file_format::save(
                                    store,
                                    &dir.join(".runfile").join("index.db"),
                                );
                            }
                            ws::broadcast("changed");
                            (format!("{} {} at {}", ev.event, ev.step, ev.at), false)
                        }
                        Err(e) => (format!("error {}", e.replace("\n", " ")), false),
                    }
                }
            }
        }
        ["git", rest @ ..] if !rest.is_empty() => (git_report(&rest.join(" ")), false),
        ["profiles", rest @ ..] => (profiles::request(rest), false),
        ["reload"] => {
            let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match root {
                Some(r) => handle(&["load", r.as_str()], programs, started, dev, db),
                None => (String::from("error no folder loaded, run load FOLDER first"), false),
            }
        }
        ["load", rest @ ..] if !rest.is_empty() => {
            let root = std::path::PathBuf::from(rest.join(" "));
            match runfile::database_index_folder::index_folder(&root) {
                Err(e) => (format!("error {}", e.replace("\n", " ")), false),
                Ok(_) => {
                    let file = root.join(".runfile").join("index.db");
                    match runfile::database_file_format::load(&file) {
                        Err(e) => (format!("error {}", e.replace("\n", " ")), false),
                        Ok(store) => {
                            let answer = format!(
                                "loaded {} files {} blocks {} records",
                                store.of_kind("file").len(),
                                store.of_kind("block").len(),
                                store.len()
                            );
                            *ROOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(root.to_string_lossy().to_string());
                            let full = fs::canonicalize(&root).unwrap_or(root.clone());
                            let _ = fs::write(state_dir().join("runfile-root"), full.to_string_lossy().to_string());
                            *db.lock().unwrap_or_else(|e| e.into_inner()) = Some(store);
                            ws::broadcast("changed");
                            (answer, false)
                        }
                    }
                }
            }
        }
        ["stop"] => (String::from("stopping"), true),
        _ => (String::from("error unknown request"), false),
    }
}

type Db = Arc<Mutex<Option<runfile::database_store::Store>>>;
type Programs = Arc<Mutex<BTreeMap<String, String>>>;
fn kind(rel: &str) -> String {
    let ext = rel.rsplit(".").next().unwrap_or("");
    let t = match ext {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "wasm" => "application/wasm",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    };
    t.to_string()
}
pub(crate) fn jstr(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c as u32 {
            34 => o.push_str("\\\""),
            92 => o.push_str("\\\\"),
            10 => o.push_str("\\n"),
            13 => {}
            9 => o.push_str("\\t"),
            x if x < 32 => o.push_str(&format!("\\u{:04x}", x)),
            _ => o.push(c),
        }
    }
    o.push_str("\"");
    o
}
fn body_of(b: &runfile::parser::Block, text: &str) -> String {
    let end = b.span.end.min(text.len());
    let seg = match text.get(b.span.start..end) {
        Some(s) => s,
        None => return String::new(),
    };
    let mut skip: Vec<(usize, usize)> = Vec::new();
    for d in &b.declarations {
        skip.push((d.span.start, d.span.end));
    }
    for n in &b.children {
        let s = n.span();
        skip.push((s.start, s.end));
    }
    let mut lines: Vec<String> = Vec::new();
    let mut off = b.span.start;
    let mut first = true;
    for l in seg.split("\n") {
        let at = off;
        off += l.len() + 1;
        if first {
            first = false;
            continue;
        }
        if skip.iter().any(|s| at >= s.0 && at < s.1) {
            continue;
        }
        lines.push(l.trim_end_matches("\r").to_string());
    }
    while lines.last().map_or(false, |l| l.trim().is_empty()) {
        lines.pop();
    }
    let endl = format!("{} end", b.name);
    if lines.last().map_or(false, |l| l.trim() == endl) {
        lines.pop();
    }
    if b.name == "code" {
        return lines.join("\n");
    }
    let mut out = String::new();
    let mut gap = false;
    for l in &lines {
        let t = l.trim();
        if t.is_empty() {
            gap = true;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if gap { "\n\n" } else { " " });
        }
        gap = false;
        out.push_str(t);
    }
    out
}
fn doc_block(b: &runfile::parser::Block, text: &str, nums: &runfile::numbering::HeadingNumbers, out: &mut String) {
    out.push_str("{\"n\":");
    out.push_str(&jstr(&b.name));
    out.push_str(",\"l\":");
    out.push_str(&jstr(nums.number_at(b.line).unwrap_or("")));
    out.push_str(",\"x\":");
    out.push_str(&jstr(&body_of(b, text)));
    out.push_str(",\"d\":[");
    for (i, d) in b.declarations.iter().enumerate() {
        if i > 0 {
            out.push_str(",");
        }
        out.push_str("[");
        out.push_str(&jstr(&d.keyword));
        out.push_str(",");
        out.push_str(&jstr(&d.value));
        out.push_str("]");
    }
    out.push_str("],\"c\":[");
    let mut first = true;
    for n in &b.children {
        if let runfile::parser::Node::Block(c) = n {
            if !first {
                out.push_str(",");
            }
            first = false;
            doc_block(c, text, nums, out);
        }
    }
    out.push_str("]}");
}
fn doc_json(text: &str) -> String {
    let tree = runfile::parser::parse(&runfile::buffer::Buffer::from_text(text));
    let nums = runfile::numbering::HeadingNumbers::of(&tree);
    let mut out = String::from("[");
    let mut first = true;
    for n in &tree.nodes {
        if let runfile::parser::Node::Block(b) = n {
            if !first {
                out.push_str(",");
            }
            first = false;
            doc_block(b, text, &nums, &mut out);
        }
    }
    out.push_str("]");
    out
}
fn theme_hex(v: &str) -> Option<String> {
    if v == "none" {
        return Some(String::from("none"));
    }
    if v.len() == 7 && v.starts_with("#")
        && v[1..].bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Some(v.to_lowercase());
    }
    let h = match v {
        "black" => "#000000",
        "red" => "#dc2828",
        "green" => "#28c828",
        "yellow" => "#dcc828",
        "blue" => "#3c64e6",
        "magenta" => "#c83cc8",
        "cyan" => "#28c8c8",
        "white" => "#ffffff",
        "gray" | "grey" => "#6e6e6e",
        _ => return None,
    };
    Some(String::from(h))
}
fn theme_text() -> String {
    let dir = match env::var("CONSOLE_STYLE_DIR") {
        Ok(d) if PathBuf::from(&d).is_dir() => Some(PathBuf::from(d)),
        _ => {
            let home = env::var("HOME").unwrap_or_default();
            fs::read_to_string(
                PathBuf::from(home).join(".config/run/style-dir"))
                .ok()
                .map(|d| PathBuf::from(d.trim()))
                .filter(|p| p.is_dir())
        }
    };
    let body = dir.and_then(|d| {
        let n = fs::read_to_string(d.join("active")).ok()?;
        let n = n.trim().to_string();
        if n.is_empty()
            || !n.bytes().all(|b| b.is_ascii_alphanumeric() || b == 45 || b == 95)
        {
            return None;
        }
        fs::read_to_string(d.join(format!("{}.style", n))).ok()
    });
    let mut roles: Vec<(String, String)> = vec![
        ("text", "#ffffff"), ("dim", "#6e6e6e"),
        ("error", "#dc2828"), ("bg", "none"),
        ("corner", "round"), ("fill", "none"), ("arrow", "head"), ("grid", "on"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    if let Some(body) = body {
        for l in body.lines() {
            if let Some((k, v)) = l.split_once("=") {
                if let Some(c) = theme_hex(v.trim()).or_else(|| {
                    let t = v.trim();
                    if k.trim() == "corner"
                        && (t == "round" || t == "square")
                    { Some(t.to_string()) } else { None }
                }) {
                    for r in roles.iter_mut() {
                        if r.0 == k.trim() {
                            r.1 = c.clone();
                        }
                    }
                }
            }
        }
    }
    roles.iter().map(|r| format!("{}={}\n", r.0, r.1)).collect::<String>()
}
fn query_key(path: &str, prefix: &str) -> Option<String> {
    let q = path.strip_prefix(prefix)?;
    let q = q.split('&').next().unwrap_or(q);
    let b = q.as_bytes();
    let mut key: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == 37u8 && i + 2 < b.len() {
            let h = std::str::from_utf8(&b[i + 1..i + 3]).ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            if let Some(v) = h {
                key.push(v);
                i += 3;
                continue;
            }
        }
        key.push(b[i]);
        i += 1;
    }
    Some(String::from_utf8_lossy(&key).to_string())
}

fn http_file(path: &str) -> (u16, String, Vec<u8>) {
    let clean = path.split("?").next().unwrap_or("");
    let plain = |code: u16, text: &str| (code, String::from("text/plain; charset=utf-8"), text.as_bytes().to_vec());
    if let Some(key) = query_key(path, "/file?k=") {
        if key.is_empty() || key.contains("..") || key.contains("\0")
            || key.starts_with("/")
        {
            return plain(403, "error forbidden path");
        }
        let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
        return match root {
            None => plain(404, "error no folder loaded"),
            Some(r) => {
                let full = PathBuf::from(r).join(&key);
                match fs::read_to_string(&full) {
                    Ok(t) => (200, String::from("application/json; charset=utf-8"), doc_json(&t).into_bytes()),
                    Err(e) => plain(404, &format!("error {}", e)),
                }
            },
        };
    }
    if let Some(key) = query_key(path, "/raw?k=") {
        if key.is_empty() || key.contains("..") || key.contains("\0")
            || key.starts_with("/")
        {
            return plain(403, "error forbidden path");
        }
        let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
        return match root {
            None => plain(404, "error no folder loaded"),
            Some(r) => match fs::read_to_string(PathBuf::from(r).join(&key)) {
                Ok(t) => (200, String::from("text/plain; charset=utf-8"), t.into_bytes()),
                Err(e) => plain(404, &format!("error {}", e)),
            },
        };
    }
    if clean == "/theme" {
        return (200, String::from("text/plain; charset=utf-8"),
            theme_text().into_bytes());
    }
    if clean == "/index.db" {
        let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
        return match root {
            None => plain(404, "error no index, run load FOLDER first"),
            Some(r) => match fs::read(PathBuf::from(r).join(".runfile").join("index.db")) {
                Ok(bytes) => (200, kind("index.db"), bytes),
                Err(e) => plain(404, &format!("error {}", e)),
            },
        };
    }
    let mut rel = clean.trim_start_matches("/").to_string();
    if rel.is_empty() {
        rel = String::from("index.html");
    }
    if rel.contains("..") || rel.contains("\0") {
        return plain(403, "error forbidden path");
    }
    let dir = web_interface_dir();
    match fs::read(dir.join(&rel)) {
        Ok(bytes) => (200, kind(&rel), bytes),
        Err(_) => plain(404, "error not found"),
    }
}
fn http_conn(stream: TcpStream, programs: &Programs, dev: &Arc<Mutex<DevState>>, db: &Db, started: u64) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(&stream);
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    let mut wskey = String::new();
    let mut upgrade = false;
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h).is_err() {
            return;
        }
        let t = h.trim_end().to_lowercase();
        if t.starts_with("sec-websocket-key:") {
            wskey = h.trim_end()[18..].trim().to_string();
        }
        if t.starts_with("upgrade:") && t.contains("websocket") {
            upgrade = true;
        }
        if t.is_empty() {
            break;
        }
        if let Some(v) = t.strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    let plain = |code: u16, text: &str| (code, String::from("text/plain; charset=utf-8"), text.as_bytes().to_vec());
    let parts: Vec<&str> = first.split_whitespace().collect();
    if upgrade && !wskey.is_empty() && first.starts_with("GET ") {
        if let ["GET", path, ..] = parts.as_slice() {
            if terminal::is_ws(path) {
                terminal::serve_ws(&stream, &wskey, reader, path);
                return;
            }
        }
        ws::serve(&stream, &wskey, reader, programs, dev, db, started);
        return;
    }
    let (code, ctype, data) = if len > 1_000_000 {
        plain(413, "error body too large")
    } else {
        let mut body = vec![0u8; len];
        if len > 0 && std::io::Read::read_exact(&mut reader, &mut body).is_err() {
            return;
        }
        match parts.as_slice() {
            ["POST", "/cmd", ..] => {
                let text = String::from_utf8_lossy(&body).to_string();
                let words: Vec<&str> = text.split_whitespace().collect();
                if words == ["stop"] {
                    plain(403, "error stop only from the socket")
                } else {
                    let mut map = programs.lock().unwrap_or_else(|e| e.into_inner());
                    let (answer, _) = handle_raw(&text, &mut map, started, dev, db);
                    plain(200, &answer)
                }
            }
            [method @ ("GET" | "POST" | "DELETE"), path, ..] => {
                match terminal::http(method, path, &body) {
                    Some(answer) => answer,
                    None => match profiles::http(method, path, &body) {
                        Some(answer) => answer,
                        None if *method == "GET" => http_file(path),
                        None => plain(404, "error not found"),
                    },
                }
            }
            _ => plain(405, "error method not allowed"),
        }
    };
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let head = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", code, reason, ctype, data.len());
    let mut out = &stream;
    let _ = out.write_all(head.as_bytes());
    let _ = out.write_all(&data);
}
fn http_door(programs: Programs, dev: Arc<Mutex<DevState>>, db: Db, started: u64) {
    let port: u16 = match env::var("CONSOLE_SERVER_PORT") {
        Ok(p) => p.parse().unwrap_or(8080),
        Err(_) => 8080,
    };
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            println!("http door off at port {}: {}", port, e);
            return;
        }
    };
    println!("http door at 127.0.0.1:{}", port);
    for conn in listener.incoming() {
        let stream = match conn {
            Ok(s) => s,
            Err(_) => continue,
        };
        let p = Arc::clone(&programs);
        let d = Arc::clone(&dev);
        let b = Arc::clone(&db);
        thread::spawn(move || http_conn(stream, &p, &d, &b, started));
    }
}
fn serve() -> i32 {
    let path = socket_path();
    if ask("ping").is_ok() {
        println!("server already running at {}", path.display());
        return 1;
    }
    if let Some(parent) = path.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            println!("cannot create {}: {}", parent.display(), e);
            return 1;
        }
    }
    let _ = fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            println!("cannot bind {}: {}", path.display(), e);
            return 1;
        }
    };
    let started = now_seconds();
    let programs: Arc<Mutex<BTreeMap<String, String>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let dev = Arc::new(Mutex::new(DevState { running: false, names: String::new(), last: String::from("none") }));
    let db: Arc<Mutex<Option<runfile::database_store::Store>>> = Arc::new(Mutex::new(None));
    println!("server up at {} pid {}", path.display(), process::id());
    if let Ok(w) = env::var("CONSOLE_WEB_INTERFACE_DIR") {
        if !w.is_empty() {
            let _ = fs::write(state_dir().join("web-interface-dir"), w);
        }
    }
    if let Some(r) = state_text("runfile-root") {
        let p = Arc::clone(&programs);
        let d = Arc::clone(&dev);
        let b = Arc::clone(&db);
        thread::spawn(move || {
            let _keep = p;
            let mut map: BTreeMap<String, String> = BTreeMap::new();
            let line = format!("load {}", r);
            let a = handle_raw(&line, &mut map, started, &d, &b).0;
            println!("startup load: {}", a);
        });
    }
    terminal::startup();
    {
        let p = Arc::clone(&programs);
        let d = Arc::clone(&dev);
        let b = Arc::clone(&db);
        thread::spawn(move || http_door(p, d, b, started));
    }
    for conn in listener.incoming() {
        let stream = match conn {
            Ok(s) => s,
            Err(_) => continue,
        };
        let programs = Arc::clone(&programs);
        let dev = Arc::clone(&dev);
        let db = Arc::clone(&db);
        let sock = path.clone();
        thread::spawn(move || {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                return;
            }
            let (answer, stop) = {
                let mut map = programs.lock().unwrap_or_else(|e| e.into_inner());
                handle_raw(&line, &mut map, started, &dev, &db)
            };
            let _ = stream.write_all(answer.as_bytes());
            let _ = stream.write_all(b"\n");
            if stop {
                let _ = fs::remove_file(&sock);
                println!("server stopped");
                process::exit(0);
            }
        });
    }
    let _ = fs::remove_file(&path);
    println!("server stopped");
    0
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(|s| s.as_str()) {
        None => {
            println!("console-server serve | ping | status | stop | register NAME MODE | unregister NAME | list | dev [NAME...] | dev-status");
            0
        }
        Some("serve") => serve(),
        Some(_) => match ask(&args.join(" ")) {
            Ok(answer) => {
                println!("{}", answer);
                0
            }
            Err(e) => {
                println!("{}", e);
                1
            }
        },
    };
    process::exit(code);
}



fn abs_path(p: &str) -> PathBuf {
    let q = PathBuf::from(p);
    if q.is_relative() {
        let root = ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(r) = root {
            return PathBuf::from(r).join(q);
        }
    }
    q
}

fn commit_for(p: &std::path::Path, paths: &[&std::path::Path], msg: &str) -> String {
    let mut d = match p.parent() {
        Some(x) => x,
        None => return String::from("not committed, no parent folder"),
    };
    while !d.is_dir() {
        d = match d.parent() {
            Some(x) => x,
            None => return String::from("not committed, no parent folder"),
        };
    }
    let repo = match git_out(d, &["rev-parse", "--show-toplevel"]) {
        Some(r) => r,
        None => return String::from("not committed, no git repo or git missing"),
    };
    let r = std::path::Path::new(&repo);
    let names: Vec<String> = paths.iter().map(|x| x.to_string_lossy().to_string()).collect();
    let mut add: Vec<&str> = vec!["add", "-A", "--"];
    let mut st: Vec<&str> = vec!["status", "--porcelain", "--"];
    let mut cm: Vec<&str> = vec!["commit", "-q", "-m", msg, "--"];
    for n in &names {
        add.push(n.as_str());
        st.push(n.as_str());
        cm.push(n.as_str());
    }
    if git_out(r, &add).is_none() {
        return String::from("not committed, git add failed");
    }
    match git_out(r, &st) {
        Some(s) if s.is_empty() => return String::from("no change to commit"),
        None => return String::from("not committed, git status failed"),
        _ => {}
    }
    if git_out(r, &cm).is_some() {
        String::from("committed")
    } else {
        String::from("not committed, git commit failed, check user.name and user.email")
    }
}

fn save_first(p: &std::path::Path, why: &str) -> Result<(), String> {
    let s = commit_for(p, &[p], &format!("save {} before {}", p.display(), why));
    if s == "committed" || s == "no change to commit" {
        Ok(())
    } else {
        Err(format!("error {}, nothing changed", s))
    }
}

fn file_write(path: &str, content: Option<&str>) -> String {
    let content = match content {
        Some(c) if !c.is_empty() => c,
        _ => return String::from("error write needs content after a newline, use HTTP or WebSocket"),
    };
    let p = abs_path(path);
    if let Some(d) = p.parent() {
        if let Err(e) = fs::create_dir_all(d) {
            return format!("error {}", e);
        }
    }
    if let Err(e) = fs::write(&p, content) {
        return format!("error {}", e);
    }
    format!("written {} {}", path, commit_for(&p, &[&p], &format!("write {}", path)))
}

fn file_delete(path: &str) -> String {
    let p = abs_path(path);
    if !p.is_file() {
        return format!("error not a file {}", path);
    }
    if let Err(e) = save_first(&p, "delete") {
        return e;
    }
    if let Err(e) = fs::remove_file(&p) {
        return format!("error {}", e);
    }
    format!("deleted {} {}", path, commit_for(&p, &[&p], &format!("delete {}", path)))
}

fn file_move(from: &str, to: Option<&str>) -> String {
    let to = match to.map(|t| t.trim()) {
        Some(t) if !t.is_empty() => t,
        _ => return String::from("error move needs the target on a second line, use HTTP or WebSocket"),
    };
    let a = abs_path(from);
    let b = abs_path(to);
    if !a.is_file() {
        return format!("error not a file {}", from);
    }
    if let Err(e) = save_first(&a, "move") {
        return e;
    }
    if b.is_file() {
        if let Err(e) = save_first(&b, "overwrite") {
            return e;
        }
    }
    if let Some(d) = b.parent() {
        if let Err(e) = fs::create_dir_all(d) {
            return format!("error {}", e);
        }
    }
    if let Err(e) = fs::rename(&a, &b) {
        return format!("error {}", e);
    }
    let msg = format!("move {} to {}", from, to);
    format!("moved {} to {} {}", from, to, commit_for(&a, &[&a, &b], &msg))
}

struct Bk {
    kind: String,
    decls: Vec<(String, String)>,
    bs: usize,
    be: usize,
}

fn body_bounds(b: &runfile::parser::Block, t: &str) -> (usize, usize) {
    let n = t.len();
    let s0 = b.span.start.min(n);
    let mut p = match t[s0..].find("\n") {
        Some(i) => s0 + i + 1,
        None => n,
    };
    for d in &b.declarations {
        let e = d.span.end.min(n);
        let q = if e > 0 && t.as_bytes()[e - 1] == 10u8 {
            e
        } else {
            match t[e..].find("\n") {
                Some(i) => e + i + 1,
                None => n,
            }
        };
        if q > p {
            p = q;
        }
    }
    let e = b.span.end.min(n);
    let head = t[..e].trim_end_matches("\n");
    let last = match head.rfind("\n") {
        Some(i) => i + 1,
        None => 0,
    };
    (p.min(n), last.max(p).min(n))
}

fn walk(nodes: &[runfile::parser::Node], t: &str, out: &mut Vec<Bk>) {
    for n in nodes {
        if let runfile::parser::Node::Block(b) = n {
            let (bs, be) = body_bounds(b, t);
            let decls = b
                .declarations
                .iter()
                .map(|d| (d.keyword.clone(), d.value.trim().to_string()))
                .collect();
            out.push(Bk { kind: b.name.clone(), decls, bs, be });
            walk(&b.children, t, out);
        }
    }
}

fn blocks_of(t: &str) -> Vec<Bk> {
    let buf = runfile::buffer::Buffer::from_text(t);
    let tree = runfile::parser::parse(&buf);
    let mut out: Vec<Bk> = Vec::new();
    walk(&tree.nodes, t, &mut out);
    out
}

fn decl_of(b: &Bk, k: &str) -> String {
    match b.decls.iter().find(|d| d.0 == k) {
        Some(d) => d.1.clone(),
        None => String::new(),
    }
}

fn reindex(db: &Db, path: &std::path::Path) -> String {
    let root = match ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        Some(r) => r,
        None => return String::new(),
    };
    let mut g = db.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_mut() {
        Some(store) => {
            let r = std::path::Path::new(&root);
            match runfile::database_index_folder::index_one(r, path, store) {
                Ok(_) => {
                    ws::broadcast("changed");
                    String::new()
                }
                Err(e) => format!("reindex error {}", e),
            }
        }
        None => String::new(),
    }
}

fn writeback(written: &str, text: &str, db: &Db) -> String {
    let root = match ROOT.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        Some(r) => r,
        None => return String::new(),
    };
    let full_written = abs_path(written);
    let mut notes: Vec<String> = Vec::new();
    for l in blocks_of(text).iter().filter(|b| b.kind == "link") {
        let mode = decl_of(l, "mode");
        if mode != "live" && mode != "copy" {
            continue;
        }
        let target = decl_of(l, "target");
        let found = {
            let g = db.lock().unwrap_or_else(|e| e.into_inner());
            match g.as_ref() {
                Some(s) => s
                    .of_kind("name")
                    .iter()
                    .find(|r| r.field("name") == Some(target.as_str()))
                    .map(|r| r.source.clone()),
                None => None,
            }
        };
        let v = match found {
            Some(v) => v,
            None => {
                notes.push(format!("no target {}", target));
                continue;
            }
        };
        let src = match v.rsplit_once(":") {
            Some((a, n)) if n.chars().all(|c| c.is_ascii_digit()) => a.to_string(),
            _ => v,
        };
        let full = PathBuf::from(&root).join(&src);
        if full == full_written {
            notes.push(format!("skip same file {}", target));
            continue;
        }
        let old = match fs::read_to_string(&full) {
            Ok(t) => t,
            Err(e) => {
                notes.push(format!("error {}", e));
                continue;
            }
        };
        let theirs = blocks_of(&old);
        let t = match theirs.iter().find(|b| decl_of(b, "name") == target) {
            Some(b) => b,
            None => {
                notes.push(format!("target {} not in {}", target, src));
                continue;
            }
        };
        let body = &text[l.bs..l.be];
        if &old[t.bs..t.be] == body {
            continue;
        }
        let new = format!("{}{}{}", &old[..t.bs], body, &old[t.be..]);
        if let Err(e) = fs::write(&full, &new) {
            notes.push(format!("error {}", e));
            continue;
        }
        let ri = reindex(db, &full);
        if !ri.is_empty() {
            notes.push(ri);
        }
        let m = format!("writeback {} from {}", target, written);
        let c = commit_for(&full, &[&full], &m);
        notes.push(format!("writeback {} {}", target, c));
    }
    notes.join("; ")
}

fn handle_raw(text: &str, programs: &mut BTreeMap<String, String>, started: u64, dev: &Arc<Mutex<DevState>>, db: &Db) -> (String, bool) {
    let (first, rest) = match text.split_once("\n") {
        Some((a, b)) => (a.trim_end_matches("\r"), Some(b)),
        None => (text, None),
    };
    let words: Vec<&str> = first.split_whitespace().collect();
    match words.as_slice() {
        ["write", p @ ..] if !p.is_empty() => {
            let path = p.join(" ");
            let mut ans = file_write(&path, rest);
            if ans.starts_with("written") {
                if let Some(c) = rest {
                    let r0 = reindex(db, &abs_path(&path));
                    let n0 = writeback(&path, c, db);
                    let n = [r0, n0].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<String>>().join("; ");
                    if !n.is_empty() {
                        ans = format!("{} {}", ans, n);
                    }
                }
            }
            (ans, false)
        }
        ["delete", p @ ..] if !p.is_empty() => (file_delete(&p.join(" ")), false),
        ["move", p @ ..] if !p.is_empty() => (file_move(&p.join(" "), rest), false),
        _ => handle(&words, programs, started, dev, db),
    }
}
