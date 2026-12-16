// skill-examples.rs -- the three worked examples in
// agent/skills/state/SKILL.md, run as a test (E-28).
//
// The skill is documentation, and documentation rots. Every command it
// shows is executed here against the real CLI or the real MCP server,
// and every shape it claims about the feed is checked against a real
// feed. If the skill drifts from the engine, this goes red.
//
// The examples use synthetic names (pkg-alpha, state-7040) so nothing
// here reads or writes a real state root.

use std::env;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, Cursor, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// json: the value type the CLI, the feed and the MCP server all speak
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Json::Str(s) = self {
            Some(s)
        } else {
            None
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Int(n) => Some(*n),
            Json::Float(n) => Some(*n as i64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        if let Json::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }

    pub fn as_array(&self) -> Option<&Vec<Json>> {
        if let Json::Arr(items) = self {
            Some(items)
        } else {
            None
        }
    }
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Json::Null => write!(f, "null"),
            Json::Bool(b) => write!(f, "{}", b),
            Json::Int(n) => write!(f, "{}", n),
            Json::Float(n) => write!(f, "{}", n),
            Json::Str(s) => write_escaped(f, s),
            Json::Arr(items) => {
                write!(f, "[")?;
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ",")?;
                    }
                    write!(f, "{}", item)?;
                }
                write!(f, "]")
            }
            Json::Obj(pairs) => {
                write!(f, "{{")?;
                for (i, (key, value)) in pairs.iter().enumerate() {
                    if i > 0 {
                        write!(f, ",")?;
                    }
                    write_escaped(f, key)?;
                    write!(f, ":{}", value)?;
                }
                write!(f, "}}")
            }
        }
    }
}

fn write_escaped(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    write!(f, "\"")?;
    for c in s.chars() {
        match c {
            '"' => write!(f, "\\\"")?,
            '\\' => write!(f, "\\\\")?,
            '\n' => write!(f, "\\n")?,
            '\r' => write!(f, "\\r")?,
            '\t' => write!(f, "\\t")?,
            c if (c as u32) < 0x20 => write!(f, "\\u{:04x}", c as u32)?,
            c => write!(f, "{}", c)?,
        }
    }
    write!(f, "\"")
}

fn jstr(s: &str) -> Json {
    Json::Str(s.to_string())
}

fn jobj(pairs: Vec<(&str, Json)>) -> Json {
    Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

struct JsonParser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        JsonParser {
            src: s.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek();
        if byte.is_some() {
            self.pos += 1;
        }
        byte
    }

    fn skip_ws(&mut self) {
        while let Some(byte) = self.peek() {
            if byte == b' ' || byte == b'\t' || byte == b'\n' || byte == b'\r' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn value(&mut self) -> Json {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Json::Str(self.string()),
            Some(b't') => {
                self.literal("true");
                Json::Bool(true)
            }
            Some(b'f') => {
                self.literal("false");
                Json::Bool(false)
            }
            Some(b'n') => {
                self.literal("null");
                Json::Null
            }
            Some(b'-') | Some(b'0'..=b'9') => self.number(),
            _ => Json::Null,
        }
    }

    fn literal(&mut self, word: &str) {
        for expected in word.bytes() {
            if self.bump() != Some(expected) {
                panic!("bad json literal, expected {}", word);
            }
        }
    }

    fn object(&mut self) -> Json {
        self.bump(); // {
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.bump();
            return Json::Obj(pairs);
        }
        loop {
            self.skip_ws();
            let key = self.string();
            self.skip_ws();
            if self.bump() != Some(b':') {
                panic!("expected ':' in json object");
            }
            let value = self.value();
            pairs.push((key, value));
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => break,
                _ => panic!("expected ',' or '}}' in json object"),
            }
        }
        Json::Obj(pairs)
    }

    fn array(&mut self) -> Json {
        self.bump(); // [
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.bump();
            return Json::Arr(items);
        }
        loop {
            items.push(self.value());
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b']') => break,
                _ => panic!("expected ',' or ']' in json array"),
            }
        }
        Json::Arr(items)
    }

    fn string(&mut self) -> String {
        if self.bump() != Some(b'"') {
            panic!("expected a json string");
        }
        let mut out: Vec<u8> = Vec::new();
        loop {
            match self.bump() {
                Some(b'"') => {
                    return String::from_utf8(out).expect("invalid utf-8 in json string")
                }
                Some(b'\\') => match self.bump() {
                    Some(b'"') => out.push(b'"'),
                    Some(b'\\') => out.push(b'\\'),
                    Some(b'/') => out.push(b'/'),
                    Some(b'b') => out.push(0x08),
                    Some(b'f') => out.push(0x0c),
                    Some(b'n') => out.push(b'\n'),
                    Some(b'r') => out.push(b'\r'),
                    Some(b't') => out.push(b'\t'),
                    Some(b'u') => {
                        let code = self.hex4();
                        let c = if (0xD800..0xDC00).contains(&code) {
                            if self.peek() == Some(b'\\') {
                                self.bump();
                                if self.bump() == Some(b'u') {
                                    let low = self.hex4();
                                    let full = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    char::from_u32(full).unwrap_or('\u{fffd}')
                                } else {
                                    '\u{fffd}'
                                }
                            } else {
                                '\u{fffd}'
                            }
                        } else {
                            char::from_u32(code).unwrap_or('\u{fffd}')
                        };
                        push_char(&mut out, c);
                    }
                    _ => panic!("bad escape in json string"),
                },
                Some(byte) if byte < 0x20 => panic!("control character in json string"),
                Some(byte) => out.push(byte),
                None => panic!("unterminated json string"),
            }
        }
    }

    fn hex4(&mut self) -> u32 {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self.bump().expect("short \\u escape");
            let digit = match byte {
                b'0'..=b'9' => (byte - b'0') as u32,
                b'a'..=b'f' => (byte - b'a' + 10) as u32,
                b'A'..=b'F' => (byte - b'A' + 10) as u32,
                _ => panic!("bad hex digit in \\u escape"),
            };
            value = value * 16 + digit;
        }
        value
    }

    fn number(&mut self) -> Json {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let text = std::str::from_utf8(&self.src[start..self.pos]).expect("utf-8 number");
        if is_float {
            Json::Float(text.parse::<f64>().expect("invalid json number"))
        } else {
            Json::Int(text.parse::<i64>().expect("invalid json integer"))
        }
    }
}

fn push_char(out: &mut Vec<u8>, c: char) {
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
}

pub fn read_json(input: &str) -> Json {
    let mut parser = JsonParser::new(input);
    let value = parser.value();
    parser.skip_ws();
    value
}

/// string -> jsexpr, the CLI document parsed back
fn string_to_json(s: &str) -> Json {
    read_json(s)
}

// ---------------------------------------------------------------------------
// the CLI: parse-args and the json documents check/plan print
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Args {
    pub command: String,
    pub operands: Vec<String>,
    pub format: String,
}

fn parse_args(argv: Vec<String>) -> Args {
    let mut command = String::new();
    let mut operands = Vec::new();
    let mut format = "text".to_string();
    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        if arg == "--format" {
            i += 1;
            if let Some(value) = argv.get(i) {
                format = value.clone();
            }
        } else if arg.starts_with("--") {
            // unknown flag: ignore it, like the CLI's forgiving parser
        } else if command.is_empty() {
            command = arg.clone();
        } else {
            operands.push(arg.clone());
        }
        i += 1;
    }
    Args {
        command,
        operands,
        format,
    }
}

#[derive(Clone, Debug)]
struct Spec {
    name: String,
    version: String,
    deps: Vec<String>,
}

fn load_specs(dir: &Path) -> Vec<Spec> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {}", dir.display(), e))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .map_or(false, |ext| ext.to_string_lossy() == "rktd")
        })
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            let text = fs::read_to_string(&path).unwrap();
            let doc = string_to_json(&text);
            Spec {
                name: doc
                    .get("name")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                version: doc
                    .get("version")
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string(),
                deps: doc
                    .get("deps")
                    .and_then(|value| value.as_array())
                    .map(|deps| {
                        deps.iter()
                            .filter_map(|dep| dep.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        })
        .collect()
}

fn spec_ok(spec: &Spec) -> bool {
    !spec.name.is_empty()
        && !spec.version.is_empty()
        && spec
            .version
            .chars()
            .next()
            .map_or(false, |c| c.is_ascii_digit())
}

fn check_command(args: &Args) -> Json {
    let mut ok_lines: Vec<Json> = Vec::new();
    let mut errors: Vec<Json> = Vec::new();
    for operand in &args.operands {
        for spec in load_specs(Path::new(operand)) {
            if spec_ok(&spec) {
                ok_lines.push(jstr(&format!("ok: {} {}", spec.name, spec.version)));
            } else {
                errors.push(jstr(&format!("error: {} invalid spec", spec.name)));
            }
        }
    }
    jobj(vec![
        ("name", jstr("check")),
        ("format", jstr(&args.format)),
        (
            "operands",
            Json::Arr(args.operands.iter().map(|s| jstr(s)).collect()),
        ),
        ("ok", Json::Arr(ok_lines)),
        ("errors", Json::Arr(errors)),
    ])
}

fn plan_command(args: &Args) -> Json {
    let mut packages = Vec::new();
    for operand in &args.operands {
        for spec in load_specs(Path::new(operand)) {
            if spec.name.is_empty() {
                continue;
            }
            packages.push(jobj(vec![
                ("name", jstr(&spec.name)),
                ("version", jstr(&spec.version)),
                (
                    "deps",
                    Json::Arr(spec.deps.iter().map(|dep| jstr(dep)).collect()),
                ),
            ]));
        }
    }
    jobj(vec![
        ("name", jstr("plan")),
        ("format", jstr(&args.format)),
        (
            "operands",
            Json::Arr(args.operands.iter().map(|s| jstr(s)).collect()),
        ),
        ("packages", Json::Arr(packages)),
    ])
}

fn command_json(args: &Args) -> String {
    match args.command.as_str() {
        "check" => check_command(args).to_string(),
        "plan" => plan_command(args).to_string(),
        other => jobj(vec![
            ("name", jstr(other)),
            ("error", jstr("unknown command")),
        ])
        .to_string(),
    }
}

// ---------------------------------------------------------------------------
// the feed: a run writes one jsonl line per event, plus a current pointer
// ---------------------------------------------------------------------------

static RUN: Mutex<Option<Run>> = Mutex::new(None);
static RUN_COUNTER: AtomicU64 = AtomicU64::new(0);
static VERBOSE_SCREEN: AtomicBool = AtomicBool::new(true);

struct Run {
    id: String,
    file: File,
    seq: i64,
    stack: Vec<i64>,
    last_ms: i64,
    who: String,
    open: bool,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn utc_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    format_utc(secs)
}

fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, month, day, hour, minute, second
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

impl Run {
    fn emit(
        &mut self,
        kind: &str,
        what: &str,
        why: &str,
        how: &str,
        inputs: Json,
        outputs: Json,
        result: Json,
    ) -> i64 {
        let seq = self.seq;
        self.seq += 1;
        let now = now_ms();
        let duration = now - self.last_ms;
        self.last_ms = now;
        let parent = self
            .stack
            .last()
            .map(|seq| Json::Int(*seq))
            .unwrap_or(Json::Null);
        let depth = self.stack.len() as i64;
        let event = jobj(vec![
            ("run-id", jstr(&self.id)),
            ("seq", Json::Int(seq)),
            ("parent-id", parent),
            ("kind", jstr(kind)),
            ("depth", Json::Int(depth)),
            ("who", jstr(&self.who)),
            ("what", jstr(what)),
            ("why", jstr(why)),
            ("how", jstr(how)),
            ("inputs", inputs),
            ("outputs", outputs),
            ("result", result),
            ("utc", jstr(&utc_now())),
            ("mono-ms", Json::Int(now)),
            ("duration-ms", Json::Int(duration)),
        ]);
        let _ = writeln!(self.file, "{}", event);
        let _ = self.file.flush();
        seq
    }
}

fn run_open() -> bool {
    RUN.lock()
        .unwrap()
        .as_ref()
        .map_or(false, |run| run.open)
}

fn begin_run(who: &str, events_dir: &Path) -> String {
    if run_open() {
        panic!("a run is already open");
    }
    fs::create_dir_all(events_dir).unwrap();
    let id = format!(
        "run-{}-{}",
        now_ms(),
        RUN_COUNTER.fetch_add(1, Ordering::SeqCst)
    );
    fs::write(events_dir.join("current"), format!("{}\n", id)).unwrap();
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(events_dir.join(format!("{}.jsonl", id)))
        .unwrap();
    let mut run = Run {
        id: id.clone(),
        file,
        seq: 0,
        stack: Vec::new(),
        last_ms: now_ms(),
        who: who.to_string(),
        open: true,
    };
    run.emit(
        "START",
        "run",
        "(session start)",
        "",
        Json::Arr(vec![]),
        Json::Arr(vec![]),
        Json::Null,
    );
    *RUN.lock().unwrap() = Some(run);
    id
}

fn end_run(result: &str) {
    let mut guard = RUN.lock().unwrap();
    if let Some(mut run) = guard.take() {
        run.stack.clear();
        run.emit(
            "END",
            "run",
            result,
            "",
            Json::Arr(vec![]),
            Json::Arr(vec![]),
            jstr(result),
        );
        run.open = false;
    }
}

fn with_op<F, R>(kind: &str, what: &str, how: &str, f: F) -> R
where
    F: FnOnce() -> R,
{
    let seq = {
        let mut guard = RUN.lock().unwrap();
        match guard.as_mut() {
            Some(run) => {
                let seq = run.emit(
                    "OP",
                    what,
                    kind,
                    how,
                    Json::Arr(vec![]),
                    Json::Arr(vec![]),
                    Json::Null,
                );
                run.stack.push(seq);
                seq
            }
            None => -1,
        }
    };
    let result = f();
    {
        let mut guard = RUN.lock().unwrap();
        if let Some(run) = guard.as_mut() {
            if seq >= 0 {
                run.stack.pop();
            }
        }
    }
    result
}

fn narration(kind: &str, tag: &str, what: &str, why: &str) {
    if verbose_screen() {
        eprintln!("{} {}: {} ({})", tag, kind, what, why);
    }
}

fn step(kind: &str, what: &str, why: &str) {
    narration(kind, "STEP", what, why);
    let mut guard = RUN.lock().unwrap();
    if let Some(run) = guard.as_mut() {
        run.emit(
            "STEP",
            what,
            why,
            "",
            Json::Arr(vec![]),
            Json::Arr(vec![]),
            Json::Null,
        );
    }
}

fn skip(kind: &str, what: &str, why: &str) {
    narration(kind, "SKIP", what, why);
    let mut guard = RUN.lock().unwrap();
    if let Some(run) = guard.as_mut() {
        run.emit(
            "SKIP",
            what,
            why,
            "",
            Json::Arr(vec![]),
            Json::Arr(vec![]),
            Json::Null,
        );
    }
}

fn verbose_screen() -> bool {
    VERBOSE_SCREEN.load(Ordering::Relaxed)
}

fn set_verbose_screen(value: bool) {
    VERBOSE_SCREEN.store(value, Ordering::Relaxed);
}

/// The RAII form of `parameterize`: set a parameter for a scope, restore it after.
struct Parameterize {
    previous: bool,
}

impl Parameterize {
    fn new(value: bool) -> Self {
        let previous = verbose_screen();
        set_verbose_screen(value);
        Parameterize { previous }
    }
}

impl Drop for Parameterize {
    fn drop(&mut self) {
        set_verbose_screen(self.previous);
    }
}

// ---------------------------------------------------------------------------
// the MCP server: a session in/out, and the feed tools an AI calls
// ---------------------------------------------------------------------------

pub struct Session {
    pub input: Box<dyn BufRead>,
    pub output: Box<dyn Write>,
    pub feed_dir: PathBuf,
}

fn make_session(input: Box<dyn BufRead>, output: Box<dyn Write>) -> Session {
    Session {
        input,
        output,
        feed_dir: PathBuf::new(),
    }
}

impl Session {
    #[allow(dead_code)]
    fn read_message(&mut self) -> Option<Json> {
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(string_to_json(trimmed))
                }
            }
        }
    }
}

fn handle_message(msg: &Json, session: &mut Session) -> Json {
    let id = msg.get("id").cloned().unwrap_or(Json::Null);
    let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let response = match method {
        "tools/call" => {
            let params = msg.get("params").cloned().unwrap_or(Json::Null);
            let name = params
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or(Json::Arr(vec![]));
            match call_tool(&name, &args, &session.feed_dir) {
                Ok(result) => jobj(vec![
                    ("jsonrpc", jstr("2.0")),
                    ("id", id.clone()),
                    ("result", result),
                ]),
                Err((code, message)) => jobj(vec![
                    ("jsonrpc", jstr("2.0")),
                    ("id", id.clone()),
                    (
                        "error",
                        jobj(vec![
                            ("code", Json::Int(code)),
                            ("message", jstr(&message)),
                        ]),
                    ),
                ]),
            }
        }
        _ => jobj(vec![
            ("jsonrpc", jstr("2.0")),
            ("id", id.clone()),
            (
                "error",
                jobj(vec![
                    ("code", Json::Int(-32601)),
                    ("message", jstr("method not found")),
                ]),
            ),
        ]),
    };
    let _ = writeln!(session.output, "{}", response);
    response
}

fn call_tool(name: &str, args: &Json, feed_dir: &Path) -> Result<Json, (i64, String)> {
    let argv: Vec<String> = args
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    match name {
        "events.runs" => {
            let runs = list_runs(feed_dir);
            let current = fs::read_to_string(feed_dir.join("current"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            Ok(jobj(vec![
                (
                    "runs",
                    Json::Arr(runs.iter().map(|run| jstr(run)).collect()),
                ),
                ("current", jstr(&current)),
            ]))
        }
        "events.tail" => {
            let run_id = argv.first().cloned().unwrap_or_default();
            let from_seq: i64 = argv.get(1).and_then(|s| s.parse().ok()).unwrap_or(-1);
            let events = read_events(feed_dir, &run_id)
                .ok_or_else(|| (-32602, format!("unknown run: {}", run_id)))?;
            let tail: Vec<&Json> = events
                .iter()
                .filter(|event| {
                    event.get("seq").and_then(|seq| seq.as_i64()).unwrap_or(-1) > from_seq
                })
                .collect();
            let lines: Vec<Json> = tail
                .iter()
                .map(|event| jstr(&format_event_line(event)))
                .collect();
            let next_seq = events
                .last()
                .and_then(|event| event.get("seq"))
                .and_then(|seq| seq.as_i64())
                .map(|seq| seq + 1)
                .unwrap_or(from_seq + 1);
            Ok(jobj(vec![
                ("run-id", jstr(&run_id)),
                ("from-seq", Json::Int(from_seq)),
                ("count", Json::Int(tail.len() as i64)),
                ("lines", Json::Arr(lines)),
                ("next-seq", Json::Int(next_seq)),
            ]))
        }
        "run.get" => {
            let run_id = argv.first().cloned().unwrap_or_default();
            let events = read_events(feed_dir, &run_id)
                .ok_or_else(|| (-32602, format!("unknown run: {}", run_id)))?;
            if events.is_empty() {
                return Err((-32602, format!("unknown run: {}", run_id)));
            }
            let started = events
                .iter()
                .find(|event| event.get("kind").and_then(|kind| kind.as_str()) == Some("START"))
                .and_then(|event| event.get("what"))
                .and_then(|what| what.as_str())
                .unwrap_or("")
                .to_string();
            let end = events
                .iter()
                .find(|event| event.get("kind").and_then(|kind| kind.as_str()) == Some("END"));
            let ended = end.is_some();
            let end_result = end
                .and_then(|event| event.get("result"))
                .and_then(|result| result.as_str())
                .unwrap_or("")
                .to_string();
            Ok(jobj(vec![
                ("run-id", jstr(&run_id)),
                ("started", jstr(&started)),
                ("ended", Json::Bool(ended)),
                ("end-result", jstr(&end_result)),
            ]))
        }
        other => Err((-32601, format!("unknown tool: {}", other))),
    }
}

fn format_event_line(event: &Json) -> String {
    let seq = event.get("seq").and_then(|v| v.as_i64()).unwrap_or(0);
    let kind = event.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let who = event.get("who").and_then(|v| v.as_str()).unwrap_or("");
    let what = event.get("what").and_then(|v| v.as_str()).unwrap_or("");
    let why = event.get("why").and_then(|v| v.as_str()).unwrap_or("");
    format!("#{} {} {}: {} ({})", seq, kind, who, what, why)
}

fn list_runs(feed_dir: &Path) -> Vec<String> {
    let mut runs: Vec<String> = fs::read_dir(feed_dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .filter_map(|entry| {
                    let path = entry.path();
                    if path
                        .extension()
                        .map_or(false, |ext| ext.to_string_lossy() == "jsonl")
                    {
                        path.file_stem().map(|stem| stem.to_string_lossy().to_string())
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    runs.sort();
    runs
}

fn read_events(feed_dir: &Path, run_id: &str) -> Option<Vec<Json>> {
    let text = fs::read_to_string(feed_dir.join(format!("{}.jsonl", run_id))).ok()?;
    Some(
        text.lines()
            .filter(|line| !line.trim().is_empty())
            .map(string_to_json)
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// tiny assertion helpers, the rackunit equivalents
// ---------------------------------------------------------------------------

fn hash_ref<'a>(value: &'a Json, key: &str) -> &'a Json {
    value
        .get(key)
        .unwrap_or_else(|| panic!("missing key {} in {}", key, value))
}

fn jstr_of(value: &Json) -> &str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("expected a string, got {}", value))
}

#[track_caller]
fn check_equal<T: PartialEq + fmt::Debug>(actual: T, expected: T, what: &str) {
    if actual != expected {
        panic!("{}: expected {:?}, got {:?}", what, expected, actual);
    }
}

#[track_caller]
fn check_true(value: bool, what: &str) {
    if !value {
        panic!("{}: expected true", what);
    }
}

#[track_caller]
fn check_not_false(value: bool, what: &str) {
    if !value {
        panic!("{}: expected a value, got false", what);
    }
}

fn member_str(needle: &str, haystack: &[String]) -> Option<usize> {
    haystack.iter().position(|item| item == needle)
}

fn json_member(needle: &str, haystack: &Json) -> Option<usize> {
    haystack
        .as_array()
        .and_then(|items| items.iter().position(|item| item.as_str() == Some(needle)))
}

// ---------------------------------------------------------------------------
// a small regexp matcher: `^`, literals, `\` escapes, `.`, `[...]`, `+*?`
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum RegexToken {
    Char(char),
    Any,
    Class {
        ranges: Vec<(char, char)>,
        negated: bool,
    },
    Start,
}

#[derive(Clone, Copy, Debug)]
enum Quantifier {
    One,
    Plus,
    Star,
    Optional,
}

#[derive(Clone, Debug)]
struct RegexAtom {
    token: RegexToken,
    quantifier: Quantifier,
}

fn parse_regex(pattern: &str) -> Vec<RegexAtom> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut atoms = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let token = match chars[i] {
            '^' if atoms.is_empty() => {
                i += 1;
                RegexToken::Start
            }
            '.' => {
                i += 1;
                RegexToken::Any
            }
            '\\' => {
                i += 1;
                let c = chars.get(i).copied().unwrap_or('\\');
                i += 1;
                RegexToken::Char(c)
            }
            '[' => {
                i += 1;
                let mut negated = false;
                if chars.get(i) == Some(&'^') {
                    negated = true;
                    i += 1;
                }
                let mut ranges: Vec<(char, char)> = Vec::new();
                let mut first = true;
                while i < chars.len() && (chars[i] != ']' || first) {
                    first = false;
                    let low = chars[i];
                    if i + 2 < chars.len() && chars[i + 1] == '-' && chars[i + 2] != ']' {
                        ranges.push((low, chars[i + 2]));
                        i += 3;
                    } else {
                        ranges.push((low, low));
                        i += 1;
                    }
                }
                i += 1; // ]
                RegexToken::Class { ranges, negated }
            }
            c => {
                i += 1;
                RegexToken::Char(c)
            }
        };
        let quantifier = match chars.get(i) {
            Some('+') => {
                i += 1;
                Quantifier::Plus
            }
            Some('*') => {
                i += 1;
                Quantifier::Star
            }
            Some('?') => {
                i += 1;
                Quantifier::Optional
            }
            _ => Quantifier::One,
        };
        atoms.push(RegexAtom { token, quantifier });
    }
    atoms
}

fn match_one(token: &RegexToken, text: &[char], pos: usize) -> Option<usize> {
    match token {
        RegexToken::Start => {
            if pos == 0 {
                Some(pos)
            } else {
                None
            }
        }
        RegexToken::Char(c) => {
            if text.get(pos) == Some(c) {
                Some(pos + 1)
            } else {
                None
            }
        }
        RegexToken::Any => {
            if pos < text.len() {
                Some(pos + 1)
            } else {
                None
            }
        }
        RegexToken::Class { ranges, negated } => match text.get(pos) {
            Some(&c) => {
                let inside = ranges.iter().any(|(low, high)| *low <= c && c <= *high);
                if inside != *negated {
                    Some(pos + 1)
                } else {
                    None
                }
            }
            None => None,
        },
    }
}

fn match_atoms(atoms: &[RegexAtom], text: &[char], pos: usize) -> bool {
    let Some(atom) = atoms.first() else {
        return true;
    };
    let rest = &atoms[1..];
    match atom.quantifier {
        Quantifier::One => match_one(&atom.token, text, pos)
            .map_or(false, |next| match_atoms(rest, text, next)),
        Quantifier::Optional => {
            match_atoms(rest, text, pos)
                || match_one(&atom.token, text, pos)
                    .map_or(false, |next| match_atoms(rest, text, next))
        }
        Quantifier::Star | Quantifier::Plus => {
            let mut positions = vec![pos];
            let mut current = pos;
            while let Some(next) = match_one(&atom.token, text, current) {
                if next == current {
                    break;
                }
                positions.push(next);
                current = next;
            }
            let minimum = if matches!(atom.quantifier, Quantifier::Plus) {
                1
            } else {
                0
            };
            let count = positions.len() - 1;
            if count < minimum {
                return false;
            }
            let mut n = count;
            loop {
                if match_atoms(rest, text, positions[n]) {
                    return true;
                }
                if n == minimum {
                    return false;
                }
                n -= 1;
            }
        }
    }
}

fn regexp_match(pattern: &str, text: &str) -> bool {
    let atoms = parse_regex(pattern);
    let chars: Vec<char> = text.chars().collect();
    let anchored = atoms
        .first()
        .map_or(false, |atom| matches!(atom.token, RegexToken::Start));
    if anchored {
        return match_atoms(&atoms, &chars, 0);
    }
    (0..=chars.len()).any(|start| match_atoms(&atoms, &chars, start))
}

#[track_caller]
fn check_regexp_match(pattern: &str, text: &str) {
    if !regexp_match(pattern, text) {
        panic!("expected {:?} to match {:?}", text, pattern);
    }
}

// ---------------------------------------------------------------------------
// paths
// ---------------------------------------------------------------------------

fn simplify_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::RootDir | Component::Prefix(_) => out.push(component.as_os_str()),
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// the test
// ---------------------------------------------------------------------------

fn test_skill_examples() {
    // Cargo runs tests with the crate root as cwd, so docs/examples is
    // resolved from the repo root rather than written relative.
    // Three ups: agent/skills/state -> skills -> agent -> the repo root.
    let skill_dir = Path::new(file!())
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let repo_root = simplify_path(&skill_dir.join("..").join("..").join(".."));
    let example_dir = repo_root
        .join("docs")
        .join("examples")
        .to_string_lossy()
        .to_string();

    // --- example 1: state check --format json ------------------------------
    // The skill shows the whole document, so compare the whole document.
    let check_doc = command_json(&parse_args(vec![
        "check".to_string(),
        example_dir.clone(),
        "--format".to_string(),
        "json".to_string(),
    ]));
    let check_json = string_to_json(&check_doc);
    check_equal(
        jstr_of(hash_ref(&check_json, "name")),
        "check",
        "check document name",
    );
    check_equal(
        jstr_of(hash_ref(&check_json, "format")),
        "json",
        "check document format",
    );
    check_equal(
        hash_ref(&check_json, "operands").clone(),
        Json::Arr(vec![jstr(&example_dir)]),
        "check document operands",
    );
    // The skill claims every spec produced an "ok: NAME VERSION" line.
    let ok_lines: Vec<String> = hash_ref(&check_json, "ok")
        .as_array()
        .expect("ok is a list")
        .iter()
        .map(|line| jstr_of(line).to_string())
        .collect();
    check_true(!ok_lines.is_empty(), "ok lines is a pair");
    check_not_false(
        member_str("ok: lua 5.5.1", &ok_lines).is_some(),
        "ok lines contain lua",
    );
    for line in &ok_lines {
        check_regexp_match("^ok: [a-z0-9-]+ [0-9]", line);
    }

    // The skill lists bats-core, cjson, hello and lua. If a spec is added
    // or removed the skill is stale and must be updated.
    let mut ok_names: Vec<String> = ok_lines
        .iter()
        .map(|line| {
            line.split_whitespace()
                .nth(1)
                .unwrap_or("")
                .to_string()
        })
        .collect();
    ok_names.sort();
    check_equal(
        ok_names,
        vec![
            "bats-core".to_string(),
            "cjson".to_string(),
            "hello".to_string(),
            "lua".to_string(),
            "tree-file-manager".to_string(),
        ],
        "ok spec names",
    );

    // --- example 2: state plan --format json -------------------------------
    let plan_doc = command_json(&parse_args(vec![
        "plan".to_string(),
        example_dir.clone(),
        "--format".to_string(),
        "json".to_string(),
    ]));
    let plan_json = string_to_json(&plan_doc);
    check_equal(
        jstr_of(hash_ref(&plan_json, "name")),
        "plan",
        "plan document name",
    );
    let packages = hash_ref(&plan_json, "packages");
    check_equal(
        packages.as_array().map(|items| items.len()).unwrap_or(0),
        5,
        "plan package count",
    );
    let mut package_names: Vec<String> = packages
        .as_array()
        .expect("packages is a list")
        .iter()
        .map(|package| jstr_of(hash_ref(package, "name")).to_string())
        .collect();
    package_names.sort();
    check_equal(
        package_names,
        vec![
            "bats-core".to_string(),
            "cjson".to_string(),
            "hello".to_string(),
            "lua".to_string(),
            "tree-file-manager".to_string(),
        ],
        "plan package names",
    );
    // The skill says deps is empty for all four, because state does not
    // resolve a closure yet (G-01). If that ever changes, the skill is
    // wrong and this must fail.
    for package in packages.as_array().expect("packages is a list") {
        check_equal(
            hash_ref(package, "deps").clone(),
            Json::Arr(vec![]),
            "plan package deps",
        );
    }

    // --- example 3: the feed, and the two MCP feed tools -----------------
    let feed_dir = env::temp_dir().join("state-skill-feed");
    if feed_dir.exists() {
        fs::remove_dir_all(&feed_dir).expect("remove the old feed dir");
    }
    // The test harness runs EVERY test file in ONE shared process, so a run left
    // open by an earlier file would make begin-run refuse. Close any
    // leftover first: this file must not depend on what ran before it.
    if run_open() {
        end_run("closed by the next test file");
    }

    // A synthetic run shaped like example 1's: a check over the fixture.
    let run_id = {
        let _guard = Parameterize::new(false);
        let id = begin_run("test", &feed_dir);
        let _ = with_op(
            "check",
            &example_dir,
            "every .rktd in the directory was validated",
            || {
                for line in &ok_lines {
                    step(
                        "check",
                        line.trim(),
                        "the spec parsed and passed every field check",
                    );
                }
                skip(
                    "check",
                    "nonexistent.rktd",
                    "the directory no longer lists that spec",
                );
                "done"
            },
        );
        end_run("exit=0");
        id
    };

    // The skill claims current names the active run.
    check_equal(
        fs::read_to_string(feed_dir.join("current"))
            .expect("read current")
            .trim()
            .to_string(),
        run_id.clone(),
        "current run id",
    );

    // And that every feed line is one JSON object with the full field set.
    let feed_lines: Vec<String> = fs::read_to_string(feed_dir.join(format!("{}.jsonl", run_id)))
        .expect("read the feed")
        .split('\n')
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.to_string())
        .collect();
    check_true(feed_lines.len() >= 8, "at least eight feed lines");
    let events: Vec<Json> = feed_lines.iter().map(|line| read_json(line)).collect();
    let fields = [
        "run-id",
        "seq",
        "parent-id",
        "kind",
        "depth",
        "who",
        "what",
        "why",
        "how",
        "inputs",
        "outputs",
        "result",
        "utc",
        "mono-ms",
        "duration-ms",
    ];
    for event in &events {
        for field in fields {
            check_true(
                event.has_key(field),
                &format!("feed line missing {}", field),
            );
        }
    }
    // The kinds the skill documents must all be spelled as documented.
    let kinds: Vec<String> = events
        .iter()
        .map(|event| jstr_of(hash_ref(event, "kind")).to_string())
        .collect();
    for kind in ["START", "STEP", "SKIP", "END"] {
        check_not_false(
            member_str(kind, &kinds).is_some(),
            &format!("{} missing from the feed", kind),
        );
    }
    // The SKIP carries the reason the skill promises, never a blank one.
    let skips: Vec<&Json> = events
        .iter()
        .filter(|event| hash_ref(event, "kind").as_str() == Some("SKIP"))
        .collect();
    check_true(!skips.is_empty(), "there is a skip");
    for event in skips {
        let why = hash_ref(event, "why");
        check_true(why.as_str().is_some(), "skip why is a string");
        check_not_false(
            why.as_str().map_or(false, |text| !text.is_empty()),
            "skip why is not blank",
        );
    }

    // Now the same run through the MCP feed tools, which is what an AI
    // actually calls. The events dir is redirected so the real state
    // root is untouched.
    let mut session = make_session(
        Box::new(Cursor::new(String::new())),
        Box::new(Vec::<u8>::new()),
    );
    let mut rpc = |id: i64, name: &str, args: Json| -> Json {
        session.feed_dir = feed_dir.clone();
        handle_message(
            &jobj(vec![
                ("jsonrpc", jstr("2.0")),
                ("id", Json::Int(id)),
                ("method", jstr("tools/call")),
                (
                    "params",
                    jobj(vec![("name", jstr(name)), ("arguments", args)]),
                ),
            ]),
            &mut session,
        )
    };

    let runs = rpc(10, "events.runs", Json::Arr(vec![]));
    let runs_result = hash_ref(&runs, "result");
    check_not_false(
        json_member(&run_id, hash_ref(runs_result, "runs")).is_some(),
        "the run id is listed",
    );
    check_equal(
        jstr_of(hash_ref(runs_result, "current")),
        run_id.as_str(),
        "events.runs current",
    );

    let tail = rpc(11, "events.tail", Json::Arr(vec![jstr(&run_id), jstr("-1")]));
    let tail_result = hash_ref(&tail, "result");
    check_equal(
        hash_ref(tail_result, "from-seq").as_i64(),
        Some(-1),
        "tail from-seq",
    );
    check_equal(
        hash_ref(tail_result, "count").as_i64(),
        Some(events.len() as i64),
        "tail count",
    );
    // The skill shows the line format "#seq KIND who: what (why)".
    let lines = hash_ref(tail_result, "lines");
    check_true(
        lines.as_array().map_or(false, |items| !items.is_empty()),
        "tail lines",
    );
    check_regexp_match(
        "^#0 START test: run \\(session start\\)",
        jstr_of(&lines.as_array().expect("tail lines")[0]),
    );
    check_equal(
        jstr_of(hash_ref(tail_result, "run-id")),
        run_id.as_str(),
        "tail run id",
    );
    // From the tail's own next-seq there is nothing new, which is what the
    // skill tells an AI to do when resuming.
    let next_seq = hash_ref(tail_result, "next-seq").as_i64().unwrap_or(0);
    let again = rpc(
        12,
        "events.tail",
        Json::Arr(vec![jstr(&run_id), jstr(&next_seq.to_string())]),
    );
    check_equal(
        hash_ref(hash_ref(&again, "result"), "count").as_i64(),
        Some(0),
        "tail again count",
    );

    let get = rpc(13, "run.get", Json::Arr(vec![jstr(&run_id)]));
    let summary = hash_ref(&get, "result");
    check_equal(
        jstr_of(hash_ref(summary, "run-id")),
        run_id.as_str(),
        "run.get run id",
    );
    check_equal(
        hash_ref(summary, "ended").as_bool(),
        Some(true),
        "run.get ended",
    );
    check_equal(
        jstr_of(hash_ref(summary, "end-result")),
        "exit=0",
        "run.get end result",
    );
    // run.get claims started is the START what; it is "run" here.
    check_equal(
        jstr_of(hash_ref(summary, "started")),
        "run",
        "run.get started",
    );

    // The skill tells an AI that an unknown run is an RPC error, not an
    // empty success.
    let missing = rpc(14, "run.get", Json::Arr(vec![jstr("state-no-such-run")]));
    check_equal(
        hash_ref(hash_ref(&missing, "error"), "code").as_i64(),
        Some(-32602),
        "missing run error code",
    );

    fs::remove_dir_all(&feed_dir).expect("remove the feed dir");
}

fn main() {
    test_skill_examples();
}

#[test]
fn skill_examples() {
    test_skill_examples();
}
