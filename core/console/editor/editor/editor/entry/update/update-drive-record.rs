//! Translation of `update-drive-record.rkt`.
//!
//! The functions and constant defined in that file are translated here.
//! Helpers that live in other modules (`update-table.rkt`, `update-screen.rkt`,
//! `update-evidence.rkt` and `update-drive-run.rkt`) are declared as stubs at
//! the bottom, because this translation only reads the record file itself.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

// The module that keeps the screen and trace helpers this file calls.
#[allow(dead_code)]
#[path = "update-screen.rs"]
mod update_screen;

/// `rec-why`: the lines explaining the last recorded run, shared like a box.
pub static REC_WHY: Mutex<Vec<String>> = Mutex::new(Vec::new());

// ---------------------------------------------------------------------------
// Small std-only helpers standing in for Racket library functions
// ---------------------------------------------------------------------------

fn path_to_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn find_relative_path(base: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(base).unwrap_or(path).to_path_buf()
}

fn simple_form_path(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn find_executable_path(name: &str) -> Option<PathBuf> {
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .map(|dir| dir.join(name))
            .find(|p| p.is_file())
    })
}

fn file_to_lines(p: &Path) -> io::Result<Vec<String>> {
    Ok(fs::read_to_string(p)?.lines().map(str::to_string).collect())
}

/// `find-files`: walk a directory tree and collect the files matching `pred`.
fn find_files<F>(dir: &Path, pred: F) -> io::Result<Vec<PathBuf>>
where
    F: Fn(&Path) -> bool,
{
    fn walk<F>(dir: &Path, pred: &F, out: &mut Vec<PathBuf>) -> io::Result<()>
    where
        F: Fn(&Path) -> bool,
    {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                walk(&path, pred, out)?;
            } else if pred(&path) {
                out.push(path);
            }
        }
        Ok(())
    }

    let mut out = Vec::new();
    walk(dir, &pred, &mut out)?;
    Ok(out)
}

fn first_n(xs: Vec<String>, n: usize) -> Vec<String> {
    xs.into_iter().take(n).collect()
}

fn has_three_letters(s: &str) -> bool {
    let mut run = 0;
    for c in s.chars() {
        if c.is_ascii_alphabetic() {
            run += 1;
            if run >= 3 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn has_clock_like(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    chars.windows(4).any(|w| {
        w[0].is_ascii_digit() && w[1] == ':' && w[2].is_ascii_digit() && w[3].is_ascii_digit()
    })
}

fn is_printable(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| !c.is_control())
}

// ---------------------------------------------------------------------------
// record-lines
// ---------------------------------------------------------------------------

pub fn record_lines(s0: &str) -> Vec<String> {
    // (regexp-replace* #px"[│╭╮╰╯├┤┬┴┼─]+" s0 " ")
    let mut s = String::with_capacity(s0.len());
    let mut in_rule = false;
    for c in s0.chars() {
        if "│╭╮╰╯├┤┬┴┼─".contains(c) {
            if !in_rule {
                s.push(' ');
                in_rule = true;
            }
        } else {
            s.push(c);
            in_rule = false;
        }
    }

    let mut out: Vec<String> = Vec::new();
    for raw in s.split('\n') {
        let l = raw.trim();
        let len = l.chars().count();
        if len >= 6
            && len <= 78
            && has_three_letters(l)
            && is_printable(l)
            && !has_clock_like(l)
            && !out.iter().any(|x| x == l)
        {
            out.push(l.to_string());
        }
    }
    out
}

// ---------------------------------------------------------------------------
// no-change-why
// ---------------------------------------------------------------------------

fn is_keymap_file(p: &Path) -> bool {
    let s = path_to_string(p);
    ["multi", "undo", "blocks", "bar", "tabs", "finder", "pins"]
        .iter()
        .any(|n| s.ends_with(&format!("/{}-keys.rkt", n)))
}

/// `km`: keymaps.rkt followed by every *-keys.rkt under src, as (place, line).
fn keymap_lines(src: &Path) -> io::Result<Vec<(String, String)>> {
    let mut files = vec![src.join("routes").join("keymaps.rkt")];
    files.extend(find_files(src, is_keymap_file)?);

    let mut out = Vec::new();
    for p in files {
        let rel = find_relative_path(src, &p);
        for (i, line) in file_to_lines(&p)?.into_iter().enumerate() {
            out.push((format!("{} line {}", path_to_string(&rel), i + 1), line));
        }
    }
    Ok(out)
}

/// Split a key string the way the Racket loop does, joining `space` with the
/// key that follows it.
fn key_names(keys: &str) -> Vec<String> {
    let t: Vec<&str> = keys.split_whitespace().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.len() {
        if t[i] == "space" && i + 1 < t.len() {
            out.push(format!("space {}", t[i + 1]));
            i += 2;
        } else {
            out.push(t[i].to_string());
            i += 1;
        }
    }
    out
}

/// Match `[(](?:list )?"k" "([^"]+)"[)]` and return the captured command.
fn match_key_binding(line: &str, k: &str) -> Option<String> {
    let needles = [format!("(\"{}\" \"", k), format!("(list \"{}\" \"", k)];
    let mut starts: Vec<(usize, usize)> = Vec::new();
    for n in &needles {
        let mut from = 0;
        while let Some(i) = line[from..].find(n) {
            let pos = from + i;
            starts.push((pos, n.len()));
            from = pos + 1;
        }
    }
    starts.sort();

    for (pos, len) in starts {
        let rest = &line[pos + len..];
        if let Some(end) = rest.find('"') {
            if end > 0 && rest[end + 1..].starts_with(')') {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

fn where_key(k: &str, km: &[(String, String)], rkts: &[PathBuf], src_text: &str) -> Vec<String> {
    let hit = km
        .iter()
        .find_map(|(loc, line)| match_key_binding(line, k).map(|command| (loc.clone(), command)));

    match hit {
        None => vec![format!("    key {}: NOT BOUND in routes/keymaps.rkt", k)],
        Some((loc, command)) => {
            let crx = format!("(hash-set! commands \"{}\"", command);
            let mut def = None;
            'search: for p in rkts {
                let ls = file_to_lines(p).unwrap_or_default();
                for (i, l) in ls.iter().enumerate() {
                    if l.contains(&crx) {
                        let full = path_to_string(p);
                        let rel = full.strip_prefix(src_text).unwrap_or(&full);
                        def = Some(format!("{} line {}", rel, i + 1));
                        break 'search;
                    }
                }
            }
            vec![format!(
                "    key {}: {} runs {}, defined in {}",
                k,
                loc,
                command,
                def.unwrap_or_else(|| "NOWHERE, no hash-set! commands found".to_string())
            )]
        }
    }
}

pub fn no_change_why(keys: &str, ksl: &[String], bsl: &[String]) -> Vec<String> {
    let src = editor_root().join("editor");
    let src_text = path_to_string(&src);
    // with-handlers turns a failure into the empty list.
    let km = keymap_lines(&src).unwrap_or_default();
    let rkts = find_files(&src, |p| path_to_string(p).ends_with(".rkt")).unwrap_or_default();

    let mut out = vec![format!(
        "    screen lines identical to baseline: {}",
        if ksl == bsl { "yes" } else { "no" }
    )];
    for k in key_names(keys) {
        out.extend(where_key(&k, &km, &rkts, &src_text));
    }
    out.extend(trace_since(trace_size().saturating_sub(6000)));
    out
}

// ---------------------------------------------------------------------------
// do-record
// ---------------------------------------------------------------------------

/// Extract the text between `title start\n` and `title end` (the `.` in the
/// Racket regexp does not cross a newline).
fn title_text(s: &str) -> String {
    let open = "title start\n";
    let mut from = 0;
    while let Some(i) = s[from..].find(open) {
        let start = from + i + open.len();
        let rest = &s[start..];
        if let Some(j) = rest.find("title end") {
            let candidate = &rest[..j];
            if !candidate.contains('\n') {
                return candidate.to_string();
            }
        }
        from = start;
    }
    String::new()
}

pub fn do_record(words: &[String]) -> i32 {
    let name = words.first().expect("record needs a name").clone();
    let keys = words.get(1..).unwrap_or(&[]).join(" ");
    let tdir = editor_root().join("editor").join("tests");

    let found_test = |n: &str| -> PathBuf {
        let suffix = format!("/{}.test", n);
        let found = find_files(&editor_root().join("editor"), |q| {
            path_to_string(q).ends_with(&suffix)
        })
        .expect("find test files");
        if found.is_empty() {
            tdir.join(format!("{}.test", n))
        } else {
            found[0].clone()
        }
    };

    let tpath = found_test(&name);
    let old_test = fs::read_to_string(&tpath).ok();

    let pg = line_values(&test_lines(&found_test("move")), "file")
        .into_iter()
        .next()
        .unwrap_or_else(|| "test.run".to_string());

    let base_path = PathBuf::from("/tmp/runtd-base.test");
    // find-system-path 'home-dir: $HOME on this platform.
    let home = env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let grab = |n: &str| fs::read_to_string(home.join(n)).unwrap_or_default();

    fs::write(
        &base_path,
        format!(
            "test {}-base\nlevel 2\nfile {}\nrecord\n\nexpect seconds-under 60\n",
            name, pg
        ),
    )
    .expect("write base test");

    fs::write(
        &tpath,
        format!(
            "test {}\nlevel 2\nfile {}\nrecord\nkeys {}\nexpect seconds-under 30\n",
            name, pg, keys
        ),
    )
    .expect("write test");

    run_test(&base_path);
    let bs = grab(".run-record-screen.txt");
    let bf = grab(".run-record-file.txt");
    let braw = grab(".run-record-raw.txt");

    run_test(&tpath);
    let ks = grab(".run-record-screen.txt");
    let kf = grab(".run-record-file.txt");
    let kraw = grab(".run-record-raw.txt");

    let bsl = record_lines(&bs);
    let ksl = record_lines(&ks);
    let bfl = record_lines(&bf);
    let kfl = record_lines(&kf);

    let titletext = fs::read_to_string(Path::new(pg.as_str()))
        .map(|s| title_text(&s))
        .unwrap_or_default();

    let mut expects: Vec<String> = Vec::new();

    let screen_contains: Vec<String> = ksl.iter().filter(|x| !bsl.contains(*x)).cloned().collect();
    for l in first_n(screen_contains, 3) {
        expects.push(format!("expect screen contains {}", l));
    }

    let screen_lacks: Vec<String> = bsl
        .iter()
        .filter(|x| {
            x.contains(' ')
                && !titletext.contains(x.as_str())
                && !ksl.iter().any(|k| k.contains(x.as_str()))
        })
        .cloned()
        .collect();
    for l in first_n(screen_lacks, 3) {
        expects.push(format!("expect screen lacks {}", l));
    }

    let file_contains: Vec<String> = kfl.iter().filter(|x| !bfl.contains(*x)).cloned().collect();
    for l in first_n(file_contains, 2) {
        expects.push(format!("expect file contains {}", l));
    }

    let file_lacks: Vec<String> = bfl
        .iter()
        .filter(|x| !kfl.iter().any(|k| k.contains(x.as_str())))
        .cloned()
        .collect();
    for l in first_n(file_lacks, 2) {
        expects.push(format!("expect file lacks {}", l));
    }

    for c in ["grey", "white"] {
        let rx = colour_rx(c);
        if regexp_match(&rx, &kraw) && !regexp_match(&rx, &braw) {
            expects.push(format!("expect colour {}", c));
        }
    }

    let mut ok = false;
    if !expects.is_empty() {
        fs::write(
            &tpath,
            format!(
                "test {}\nlevel 2\nfile {}\nkeys {}\n{}\nexpect seconds-under 30\n",
                name,
                pg,
                keys,
                expects.join("\n")
            ),
        )
        .expect("write recorded test");

        let (passed, why) = run_test(&tpath);
        *REC_WHY.lock().unwrap() = why;
        ok = passed;
    }

    if ok {
        fs::write(
            editor_root()
                .join("editor")
                .join("features")
                .join(format!("{}.feature", name)),
            format!(
                "name {}\ntest {}\nkeys {}\ndoc Recorded from a real run of the keys {}.\nai {}, recorded by runtd record from the observed screen and file changes.\n",
                name, name, keys, keys, tpath.display()
            ),
        )
        .expect("write feature");
    } else if let Some(old) = &old_test {
        fs::write(&tpath, old).expect("restore old test");
    } else if tpath.exists() {
        fs::remove_file(&tpath).expect("remove test");
    }

    let rec_why = REC_WHY.lock().unwrap().clone();
    let details: Vec<String> = if ok {
        expects.clone()
    } else if !expects.is_empty() {
        rec_why
    } else {
        let mut d = vec!["nothing changed on screen or in the file, nothing written".to_string()];
        d.extend(no_change_why(&keys, &ksl, &bsl));
        d.extend(last_evidence());
        d.extend(rec_why);
        d
    };
    emit(
        &[
            "RUNTD RECORD".to_string(),
            format!("{}  {}", if ok { "GREEN" } else { "RED" }, name),
        ],
        &details,
    );

    if ok {
        let g = find_executable_path("git");
        let t = path_to_string(&find_relative_path(
            &simple_form_path(&editor_root()),
            &simple_form_path(&tpath),
        ));
        let f = format!("editor/features/{}.feature", name);
        if let Some(g) = g {
            let (c1, o1) = capture(&editor_root(), &g, &["add", "--", &t, &f]);
            let _ = (c1, o1);
            let (c2, o2) = capture(
                &editor_root(),
                &g,
                &[
                    "commit",
                    "-q",
                    "-m",
                    &format!("test: {} recorded", name),
                    "--",
                    &t,
                    &f,
                ],
            );
            let _ = (c2, o2);
        }
    }

    if ok {
        0
    } else {
        1
    }
}

// ---------------------------------------------------------------------------
// Items that live in the other update modules
// ---------------------------------------------------------------------------

// from update-table.rkt
fn editor_root() -> PathBuf {
    std::env::var_os("EDITOR_ROOT")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

// from update-table.rkt
fn line_values(lines: &[String], key: &str) -> Vec<String> {
    update_screen::line_values(lines, key)
}

// from update-screen.rkt
fn test_lines(path: &Path) -> Vec<String> {
    update_screen::test_lines(path).unwrap_or_default()
}

/// `emit`: write the record report to the terminal.
fn emit(lines: &[String], details: &[String]) {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in lines {
        let _ = writeln!(out, "{}", line);
    }
    for detail in details {
        let _ = writeln!(out, "{}", detail);
    }
    let _ = out.flush();
}

/// Nearest Rust type for a Racket regexp: the text fragments it can match.
/// std has no regular-expression engine, so matching is a substring search.
struct Regexp {
    needles: Vec<String>,
}

/// `colour-rx`: the ANSI foreground escape sequences that paint a colour.
fn colour_rx(colour: &str) -> Regexp {
    // The basic code, the 256-colour form and the true-colour form.
    let codes: &[&str] = match colour {
        "grey" => &["90", "38;5;8", "38;5;240"],
        "white" => &["37", "97", "38;5;15", "38;5;231"],
        _ => &[],
    };
    Regexp {
        needles: codes.iter().map(|c| format!("\x1b[{}m", c)).collect(),
    }
}

/// `regexp-match?` for the patterns above: does the text contain one of them?
fn regexp_match(rx: &Regexp, text: &str) -> bool {
    rx.needles.iter().any(|n| text.contains(n))
}

// from update-evidence.rkt
fn trace_size() -> usize {
    update_screen::trace_size() as usize
}

// from update-evidence.rkt
fn trace_since(start: usize) -> Vec<String> {
    update_screen::trace_since(start as u64)
}

/// `last-evidence`: the evidence lines of the last run, shared like a box.
static LAST_EVIDENCE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn last_evidence() -> Vec<String> {
    LAST_EVIDENCE
        .lock()
        .map(|lines| lines.clone())
        .unwrap_or_default()
}

/// `run-test`: run one test file and return whether it passed and why.
///
/// The Racket version returns a list whose third and fourth elements are the
/// verdict and the explanation; the tuple keeps just those two.
fn run_test(path: &Path) -> (bool, Vec<String>) {
    let runner = env::var_os("RUNTD_RUNNER")
        .map(PathBuf::from)
        .or_else(|| find_executable_path("runt"))
        .unwrap_or_else(|| PathBuf::from("runt"));
    let test = path_to_string(path);
    let (code, output) = capture(&editor_root(), &runner, &[test.as_str()]);
    let why = output.lines().map(str::to_string).collect();
    (code == 0, why)
}

/// `capture`: run a subprocess in `dir` and return its exit code and output.
fn capture(dir: &Path, exe: &Path, args: &[&str]) -> (i32, String) {
    match Command::new(exe).args(args).current_dir(dir).output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            (out.status.code().unwrap_or(-1), text)
        }
        Err(e) => (-1, e.to_string()),
    }
}
