//! Docs generation for runtd: the tutorial and the starting point written by
//! `runtd docs`. Translated from update-drive-docs.rkt.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// One row of the docs table: a feature and the result of its test.
struct Row {
    name: String,
    keys: String,
    docs: Vec<String>,
    ai: String,
    seconds: f64,
    passed: bool,
}

/// What `run-test` returns: the run's duration and whether it passed, plus the
/// name and notes it records.
#[allow(dead_code)]
struct TestRun {
    name: String,
    seconds: f64,
    passed: bool,
    notes: Vec<String>,
}

pub fn parts_text() -> String {
    let d = editor_root().join("docs").join("parts");
    if d.is_dir() {
        sorted_files(&d, |q| q.to_string_lossy().ends_with(".md"))
            .iter()
            .map(|p| fs::read_to_string(p).expect("read docs part"))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    }
}

pub fn howto_section() -> String {
    let p = editor_root()
        .join("docs")
        .join("parts")
        .join("how-to-make-tests.md");
    if p.is_file() {
        let text = fs::read_to_string(&p).expect("read how-to-make-tests.md");
        let body = text
            .split('\n')
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "chapter start\ntitle start\nHow to make tests\ntitle end\n\nparagraph start\n{}\nparagraph end\n\nchapter end\n",
            body
        )
    } else {
        String::new()
    }
}

pub fn cli_section() -> String {
    let lines = [
        "runtd FILE opens the file in the editor, and runtd alone says a file is needed.",
        "runtd update runs the compile, the tests at a level and the docs.",
        "runtd test --level N runs the tests in gate/tests at that level.",
        "runtd record NAME KEYS records a test from a real run of the keys.",
        "runtd docs runs the test of every feature and writes this tutorial.",
        "runtd trace is a tool verb, and the key trace is written to the trace log when CONSOLE_TRACE is set.",
    ];
    format!(
        "chapter start\ntitle start\nCommands of runtd\ntitle end\n\nparagraph start\n{}\nparagraph end\n\nchapter end\n",
        lines.join("\n")
    )
}

pub fn do_docs() -> i32 {
    let fdir = editor_root().join("editor").join("features");
    if !fdir.is_dir() {
        emit(
            vec!["RUNTD DOCS".to_string(), "RED".to_string()],
            vec!["the features folder was not found".to_string()],
        );
        return 1;
    }

    let t0 = now_ms();
    let files = sorted_files(&fdir, |p| p.to_string_lossy().ends_with(".feature"));

    let rows: Vec<Row> = files
        .iter()
        .map(|p| {
            let ls = test_lines(p);
            let one =
                |k: &str| line_values(&ls, k).into_iter().next().unwrap_or_default();

            let test = one("test");
            let found = find_files(
                &|q: &Path| q.to_string_lossy().ends_with(&format!("/{}.test", test)),
                &editor_root().join("editor"),
            );
            let tpath = found.into_iter().next().unwrap_or_else(|| {
                editor_root()
                    .join("gate")
                    .join("tests")
                    .join(format!("{}.test", test))
            });
            let r = if tpath.is_file() {
                run_test(&tpath)
            } else {
                TestRun {
                    name: test.clone(),
                    seconds: 0.0,
                    passed: false,
                    notes: vec!["test file missing".to_string()],
                }
            };
            Row {
                name: one("name"),
                keys: one("keys"),
                docs: line_values(&ls, "doc"),
                ai: one("ai"),
                seconds: r.seconds,
                passed: r.passed,
            }
        })
        .collect();

    let good: Vec<&Row> = rows.iter().filter(|r| r.passed).collect();

    let mut run_lines: Vec<String> = [
        "title start",
        "kind: default",
        "tags: docs runtd generated",
        "RUNTD TUTORIAL",
        "title end",
        "",
        "comment start",
        "Written by runtd docs from the feature files whose tests pass. Do not edit by hand.",
        "comment end",
        "",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    for r in &good {
        run_lines.push("chapter start".to_string());
        run_lines.push("title start".to_string());
        run_lines.push(r.name.clone());
        run_lines.push("title end".to_string());
        run_lines.push(String::new());
        for d in &r.docs {
            run_lines.push("paragraph start".to_string());
            run_lines.push(d.clone());
            run_lines.push("paragraph end".to_string());
            run_lines.push(String::new());
        }
        run_lines.push("paragraph start".to_string());
        run_lines.push(format!("Keys: {}", r.keys));
        run_lines.push("paragraph end".to_string());
        run_lines.push(String::new());
        run_lines.push("chapter end".to_string());
        run_lines.push(String::new());
    }
    let run = run_lines.join("\n");

    let mut md_lines: Vec<String> = [
        "# RUNTD starting point (written by runtd docs, do not edit by hand)",
        "",
        "| feature | keys | test notes |",
        "|---|---|---|",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for r in &good {
        md_lines.push(format!("| {} | {} | {} |", r.name, r.keys, r.ai));
    }
    // The Markdown table is built but not written, as in the source.
    let _md = md_lines.join("\n");

    let content = format!(
        "{}\n{}{}\n{}\n",
        run,
        runfile_section(),
        howto_section(),
        cli_section()
    );
    fs::write(editor_root().join("..").join("runtd-tutorial.run"), content)
        .expect("write runtd-tutorial.run");

    let ok = rows.iter().all(|r| r.passed);
    for r in &rows {
        log_step(2, &format!("doc:{}", r.name), r.seconds);
    }
    let lines: Vec<String> = rows
        .iter()
        .map(|r| step_line(&format!("doc:{}", r.name), r.seconds, r.passed))
        .collect();
    emit(
        vec![
            "RUNTD DOCS".to_string(),
            format!(
                "{}  {} of {} features written  {} s",
                if ok { "GREEN" } else { "RED" },
                good.len(),
                rows.len(),
                secs(t0)
            ),
        ],
        lines,
    );
    if ok {
        0
    } else {
        1
    }
}

fn field_of(ls: &[String], key: &str) -> String {
    let pre = format!("{}: ", key);
    for l in ls {
        if let Some(rest) = l.strip_prefix(pre.as_str()) {
            return rest.to_string();
        }
    }
    String::new()
}

fn runfile_root() -> PathBuf {
    editor_root()
        .join("..")
        .join("..")
        .join("FILE")
        .join("runfile")
}

fn blocktype_chapters() -> Vec<String> {
    let d = runfile_root().join("blocktypes");
    let ps = if d.is_dir() {
        sorted_files(&d, |q| q.to_string_lossy().ends_with(".blocktype"))
    } else {
        Vec::new()
    };

    let mut out = Vec::new();
    for p in ps {
        let ls: Vec<String> = fs::read_to_string(&p)
            .expect("read blocktype")
            .lines()
            .map(|l| l.to_string())
            .collect();
        let nm = field_of(&ls, "name");
        out.extend(vec![
            "chapter start".to_string(),
            "title start".to_string(),
            format!("Block: {}", nm),
            "title end".to_string(),
            String::new(),
            "paragraph start".to_string(),
            format!("The {} block is {}.", nm, field_of(&ls, "kind")),
            "paragraph end".to_string(),
            String::new(),
            "paragraph start".to_string(),
            format!("Opaque: {}", field_of(&ls, "opaque")),
            "paragraph end".to_string(),
            String::new(),
            "chapter end".to_string(),
            String::new(),
        ]);
    }
    out
}

fn filetype_names() -> Vec<String> {
    let d = runfile_root().join("filetypes").join("types");
    if d.is_dir() {
        let mut names: Vec<String> = fs::read_dir(&d)
            .expect("read filetypes")
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|s| !s.starts_with('_') && !s.contains("README"))
            .map(|s| s.strip_suffix(".rkt").unwrap_or(&s).to_string())
            .collect();
        names.sort();
        names
    } else {
        Vec::new()
    }
}

fn runfile_section() -> String {
    let mut lines: Vec<String> = [
        "chapter start",
        "title start",
        "What FILE can do",
        "title end",
        "",
        "paragraph start",
        "Read live from the runfile files each time runtd docs runs. A new blocktype file shows here by itself.",
        "paragraph end",
        "",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    lines.extend(blocktype_chapters());

    lines.push("chapter start".to_string());
    lines.push("title start".to_string());
    lines.push("File types".to_string());
    lines.push("title end".to_string());
    lines.push(String::new());
    lines.push("paragraph start".to_string());
    lines.push(format!(
        "Known file types: {}.",
        filetype_names().join(", ")
    ));
    lines.push("paragraph end".to_string());
    lines.push(String::new());
    lines.push("chapter end".to_string());
    lines.push(String::new());
    lines.push("chapter end".to_string());

    format!("{}\n", lines.join("\n"))
}

/// The files in `dir` that `keep` accepts, sorted by their path as text.
fn sorted_files(dir: &Path, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .expect("read directory")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| keep(p))
        .collect();
    paths.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    paths
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

// ---- From the other update-* modules; nearest Rust signatures as stubs. ----

/// The editor's root folder, set at startup. The source's `editor-root`
/// parameter is mutable global state, so it becomes a mutex-protected slot
/// holding an optional path.
static EDITOR_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Sets the editor root. The editor calls this once when it starts.
pub fn set_editor_root(root: PathBuf) {
    let mut slot = EDITOR_ROOT.lock().unwrap_or_else(|e| e.into_inner());
    *slot = Some(root);
}

fn editor_root() -> PathBuf {
    EDITOR_ROOT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| PathBuf::from("."))
}

fn emit(_header: Vec<String>, _lines: Vec<String>) {
    unimplemented!("provided by the rest of the editor")
}

fn test_lines(_p: &Path) -> Vec<String> {
    unimplemented!("provided by the rest of the editor")
}

fn line_values(_ls: &[String], _key: &str) -> Vec<String> {
    unimplemented!("provided by the rest of the editor")
}

fn find_files(_pred: &dyn Fn(&Path) -> bool, _dir: &Path) -> Vec<PathBuf> {
    unimplemented!("provided by the rest of the editor")
}

fn run_test(_p: &Path) -> TestRun {
    unimplemented!("provided by the rest of the editor")
}

fn secs(_t0: f64) -> String {
    unimplemented!("provided by the rest of the editor")
}

fn log_step(_level: u32, _label: &str, _seconds: f64) {
    unimplemented!("provided by the rest of the editor")
}

fn step_line(_label: &str, _seconds: f64, _passed: bool) -> String {
    unimplemented!("provided by the rest of the editor")
}
