// console-entry: the command line front end for the console tree.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// output, with optional capture (the Rust stand-in for parameterize on
// current-output-port)
// ---------------------------------------------------------------------------

thread_local! {
    static CAPTURE: RefCell<Option<String>> = RefCell::new(None);
}

fn emit(s: &str) {
    let captured = CAPTURE.with(|c| {
        let mut slot = c.borrow_mut();
        match slot.as_mut() {
            Some(buf) => {
                buf.push_str(s);
                true
            }
            None => false,
        }
    });
    if !captured {
        print!("{}", s);
        let _ = io::stdout().flush();
    }
}

fn print_text(s: &str) {
    emit(s);
}

fn println_text(s: &str) {
    emit(s);
    emit("\n");
}

fn flush_output() {
    let _ = io::stdout().flush();
}

fn with_captured<T>(f: impl FnOnce() -> T) -> (T, String) {
    CAPTURE.with(|c| *c.borrow_mut() = Some(String::new()));
    let value = f();
    let text = CAPTURE.with(|c| c.borrow_mut().take().unwrap_or_default());
    (value, text)
}

fn capturing() -> bool {
    CAPTURE.with(|c| c.borrow().is_some())
}

// ---------------------------------------------------------------------------
// small path and file helpers
// ---------------------------------------------------------------------------

fn path_to_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn env_nonempty(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(v) if !v.is_empty() => Some(v),
        _ => None,
    }
}

fn set_env(name: &str, value: &str) {
    // SAFETY: the command line tool is single threaded at these points.
    unsafe { std::env::set_var(name, value) }
}

fn simplify_path(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::Prefix(_) | Component::RootDir => out.push(c.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if out.parent().is_some() {
                    out.pop();
                }
            }
            Component::Normal(n) => out.push(n),
        }
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

fn complete_path(p: &Path) -> PathBuf {
    let p = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(p)
    };
    simplify_path(&p)
}

fn trim_slash(p: &Path) -> String {
    let s = path_to_string(p);
    if s.ends_with('/') {
        s[..s.len() - 1].to_string()
    } else {
        s
    }
}

fn link_exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

fn resolve_path(p: &Path) -> Option<PathBuf> {
    fs::canonicalize(p).ok()
}

fn directory_list(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            out.push(e.path());
        }
    }
    out
}

fn file_size(p: &Path) -> u64 {
    fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn mtime_secs(p: &Path) -> u64 {
    fs::metadata(p)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn file_mode(p: &Path) -> u32 {
    fs::metadata(p)
        .map(|m| m.permissions().mode() & 0o777)
        .unwrap_or(0)
}

fn set_mode(p: &Path, mode: u32) {
    let _ = fs::set_permissions(p, fs::Permissions::from_mode(mode));
}

fn is_executable(p: &Path) -> bool {
    p.is_file() && file_mode(p) & 0o111 != 0
}

fn find_executable_path(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.components().count() > 1 {
        return if is_executable(p) {
            Some(p.to_path_buf())
        } else {
            None
        };
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in path.to_string_lossy().split(':') {
        let candidate = Path::new(dir).join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn write_file(text: &str, path: &Path, truncate: bool) -> bool {
    let mut opts = OpenOptions::new();
    opts.write(true).create(true);
    if truncate {
        opts.truncate(true);
    } else {
        opts.append(true);
    }
    match opts.open(path) {
        Ok(mut f) => f.write_all(text.as_bytes()).is_ok(),
        Err(_) => false,
    }
}

fn read_file(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

fn delete_directory_files(p: &Path) {
    if p.is_dir() && !link_exists(p) {
        let _ = fs::remove_dir_all(p);
    } else {
        let _ = fs::remove_file(p);
    }
}

fn rename_replace(from: &Path, to: &Path) {
    if fs::rename(from, to).is_ok() {
        return;
    }
    match fs::symlink_metadata(to) {
        Ok(m) if m.file_type().is_dir() => {
            let _ = fs::remove_dir_all(to);
        }
        Ok(_) => {
            let _ = fs::remove_file(to);
        }
        Err(_) => {}
    }
    let _ = fs::rename(from, to);
}

fn make_directory_star(p: &Path) {
    let _ = fs::create_dir_all(p);
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn make_temporary_file(prefix: &str, directory: bool) -> PathBuf {
    let base = std::env::temp_dir();
    loop {
        let n = TMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let p = base.join(format!("{}{}-{}", prefix, std::process::id(), n));
        let created = if directory {
            fs::create_dir(&p).is_ok()
        } else {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&p)
                .is_ok()
        };
        if created {
            return p;
        }
    }
}

// ---------------------------------------------------------------------------
// external commands
// ---------------------------------------------------------------------------

fn system_exit_code(exe: &str, args: &[String]) -> i32 {
    if capturing() {
        match Command::new(exe).args(args).output() {
            Ok(o) => {
                emit(&String::from_utf8_lossy(&o.stdout));
                emit(&String::from_utf8_lossy(&o.stderr));
                o.status.code().unwrap_or(1)
            }
            Err(_) => 1,
        }
    } else {
        match Command::new(exe).args(args).status() {
            Ok(s) => s.code().unwrap_or(1),
            Err(_) => 1,
        }
    }
}

fn run_quiet(seconds: u64, exe: &str, args: &[String]) -> i32 {
    let child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(_) => return 1,
    };
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code().unwrap_or(1),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return 124;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return 1,
        }
    }
}

fn run_capture_trim(exe: &Path, args: &[&str]) -> (i32, String) {
    match Command::new(exe).args(args).output() {
        Ok(o) => {
            let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.code().unwrap_or(1), text.trim().to_string())
        }
        Err(_) => (1, String::new()),
    }
}

fn spawn_with_files(cmd: &mut Command, log: &Path) {
    if let Some(parent) = log.parent() {
        make_directory_star(parent);
    }
    let out = match OpenOptions::new().append(true).create(true).open(log) {
        Ok(f) => f,
        Err(_) => return,
    };
    let err = match out.try_clone() {
        Ok(f) => f,
        Err(_) => return,
    };
    let input = match File::open("/dev/null") {
        Ok(f) => f,
        Err(_) => return,
    };
    cmd.stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .stdin(Stdio::from(input));
    let _ = cmd.spawn();
}

// ---------------------------------------------------------------------------
// sha1 (file/sha1 has no std counterpart)
// ---------------------------------------------------------------------------

fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    h.iter().map(|x| format!("{:08x}", x)).collect()
}

// ---------------------------------------------------------------------------
// spec files: a small s-expression reader
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Sexp {
    Atom(String),
    List(Vec<Sexp>),
}

struct Reader {
    chars: Vec<char>,
    pos: usize,
}

impl Reader {
    fn skip_space(&mut self) {
        loop {
            while let Some(&c) = self.chars.get(self.pos) {
                if c.is_whitespace() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.chars.get(self.pos) == Some(&';') {
                while let Some(&c) = self.chars.get(self.pos) {
                    self.pos += 1;
                    if c == '\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    fn parse(&mut self) -> Option<Sexp> {
        self.skip_space();
        let c = *self.chars.get(self.pos)?;
        match c {
            '(' | '[' => {
                self.pos += 1;
                let close = if c == '(' { ')' } else { ']' };
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    match self.chars.get(self.pos) {
                        Some(&x) if x == close => {
                            self.pos += 1;
                            break;
                        }
                        Some(_) => items.push(self.parse()?),
                        None => return None,
                    }
                }
                Some(Sexp::List(items))
            }
            ')' | ']' => {
                self.pos += 1;
                None
            }
            '"' => {
                self.pos += 1;
                let mut s = String::new();
                while let Some(&c) = self.chars.get(self.pos) {
                    self.pos += 1;
                    match c {
                        '"' => break,
                        '\\' => {
                            let e = *self.chars.get(self.pos)?;
                            self.pos += 1;
                            s.push(match e {
                                'n' => '\n',
                                't' => '\t',
                                'r' => '\r',
                                other => other,
                            });
                        }
                        _ => s.push(c),
                    }
                }
                Some(Sexp::Atom(s))
            }
            '\'' => {
                self.pos += 1;
                let datum = self.parse()?;
                Some(Sexp::List(vec![Sexp::Atom("quote".to_string()), datum]))
            }
            _ => {
                let start = self.pos;
                while let Some(&c) = self.chars.get(self.pos) {
                    if c.is_whitespace() || "()[]\"';".contains(c) {
                        break;
                    }
                    self.pos += 1;
                }
                Some(Sexp::Atom(self.chars[start..self.pos].iter().collect()))
            }
        }
    }
}

fn parse_sexp(text: &str) -> Option<Sexp> {
    let mut r = Reader {
        chars: text.chars().collect(),
        pos: 0,
    };
    r.parse()
}

fn call_with_spec(path: &Path) -> Option<Sexp> {
    parse_sexp(&read_file(path)?)
}

fn spec_file_name(p: &Path) -> bool {
    matches!(
        p.extension().and_then(|e| e.to_str()),
        Some("rktd") | Some("run")
    )
}

fn strip_spec_ext(s: &str) -> String {
    if let Some(x) = s.strip_suffix(".rktd") {
        x.to_string()
    } else if let Some(x) = s.strip_suffix(".run") {
        x.to_string()
    } else {
        s.to_string()
    }
}

fn sexp_atom(s: &Sexp) -> Option<&str> {
    match s {
        Sexp::Atom(a) => Some(a),
        _ => None,
    }
}

fn sexp_list(s: &Sexp) -> Option<&[Sexp]> {
    match s {
        Sexp::List(l) => Some(l),
        _ => None,
    }
}

fn sexp_second(s: &Sexp) -> Option<&Sexp> {
    sexp_list(s).and_then(|l| l.get(1))
}

fn sexp_third(s: &Sexp) -> Option<&Sexp> {
    sexp_list(s).and_then(|l| l.get(2))
}

fn sexp_to_string(s: &Sexp) -> String {
    match s {
        Sexp::Atom(a) => a.clone(),
        Sexp::List(l) => {
            let mut out = String::from("(");
            for (i, x) in l.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push_str(&sexp_to_string(x));
            }
            out.push(')');
            out
        }
    }
}

fn spec_tail(spec: &Sexp) -> &[Sexp] {
    match spec {
        Sexp::List(l) if !l.is_empty() => &l[1..],
        _ => &[],
    }
}

fn assq<'a>(key: &str, items: &'a [Sexp]) -> Option<&'a Sexp> {
    items
        .iter()
        .find(|it| matches!(it, Sexp::List(l) if l.first().and_then(sexp_atom) == Some(key)))
}

fn spec_source_entry(spec: &Sexp) -> Option<&Sexp> {
    assq("source", spec_tail(spec))
}

fn spec_source_inner(spec: &Sexp) -> Option<&Sexp> {
    spec_source_entry(spec).and_then(sexp_second)
}

fn spec_source_path(spec: &Sexp) -> Option<PathBuf> {
    spec_source_inner(spec)
        .and_then(sexp_second)
        .and_then(sexp_atom)
        .map(PathBuf::from)
}

fn spec_steps(spec: &Sexp) -> Vec<Sexp> {
    assq("build", spec_tail(spec))
        .and_then(sexp_second)
        .and_then(sexp_list)
        .map(|l| {
            if l.is_empty() {
                Vec::new()
            } else {
                l[1..].to_vec()
            }
        })
        .unwrap_or_default()
}

fn spec_installs(spec: &Sexp) -> Vec<Sexp> {
    assq("install", spec_tail(spec))
        .and_then(sexp_second)
        .and_then(sexp_list)
        .map(|l| {
            if l.is_empty() {
                Vec::new()
            } else {
                l[1..].to_vec()
            }
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// roots and directories
// ---------------------------------------------------------------------------

fn find_root() -> Option<PathBuf> {
    if let Some(named) = env_nonempty("CONSOLE_SOURCE_ROOT") {
        return Some(complete_path(Path::new(&named)));
    }
    let mut at = simplify_path(&std::env::current_dir().ok()?);
    loop {
        let up = simplify_path(&at.join(".."));
        if at.join("state").join("manifests").is_dir() {
            return Some(at);
        }
        if at == up {
            return saved_root();
        }
        at = up;
    }
}

fn saved_root() -> Option<PathBuf> {
    let f = home_dir().join(".local/state/console/root");
    let s = if f.is_file() {
        read_file(&f).map(|t| t.trim().to_string())
    } else {
        None
    };
    match s {
        Some(s) if !s.is_empty() && Path::new(&s).is_dir() => Some(PathBuf::from(s)),
        _ => None,
    }
}

fn data_home() -> PathBuf {
    match env_nonempty("XDG_DATA_HOME") {
        Some(named) => complete_path(Path::new(&named)),
        None => home_dir().join(".local/share"),
    }
}

fn prefix_dir() -> PathBuf {
    data_home().join("state").join("prefix")
}

fn racket_bin() -> String {
    match env_nonempty("CONSOLE_RACKET_BIN") {
        Some(named) => named,
        None => path_to_string(&home_dir().join("opt/racket-full/bin/racket")),
    }
}

fn state_cli(root: &Path) -> PathBuf {
    match env_nonempty("CONSOLE_PM_CLI") {
        Some(named) => complete_path(Path::new(&named)),
        None => root.join("state/package-manager/src/entry/cli.rkt"),
    }
}

fn spec_path(root: &Path, name: &str) -> PathBuf {
    let at = |ext: &str| {
        root.join("state/manifests")
            .join(format!("{}{}", name, ext))
    };
    if at(".run").is_file() {
        at(".run")
    } else {
        at(".rktd")
    }
}

fn src_root(root: &Path, leaf: &Path) -> PathBuf {
    let s = path_to_string(leaf);
    if s == "runpm.run" || s == "console-entry.run" {
        simplify_path(&root.join(".."))
    } else {
        root.to_path_buf()
    }
}

fn manifest_names(root: &Path) -> Vec<String> {
    let dir = root.join("state/manifests");
    let mut names: Vec<String> = directory_list(&dir)
        .into_iter()
        .filter(|f| spec_file_name(f))
        .map(|f| {
            strip_spec_ext(&path_to_string(Path::new(
                f.file_name().unwrap_or_default(),
            )))
        })
        .collect();
    names.sort();
    names
}

fn package_state(name: &str) -> String {
    let cur = prefix_dir().join(name).join("current");
    if link_exists(&cur) {
        match resolve_path(&cur)
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        {
            Some(leaf) => leaf,
            None => "installed".to_string(),
        }
    } else if cur.is_dir() {
        "installed".to_string()
    } else {
        "not installed".to_string()
    }
}

// ---------------------------------------------------------------------------
// spec copying
// ---------------------------------------------------------------------------

fn replace_local_dot(text: &str, src: &str) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let (body, nl) = match line.strip_suffix('\n') {
            Some(b) => (b, "\n"),
            None => (line, ""),
        };
        let ind_len = body.len() - body.trim_start_matches([' ', '\t']).len();
        let ind = &body[..ind_len];
        let rest = &body[ind_len..];
        if rest.trim_end_matches([' ', '\t']) == "local ." {
            out.push_str(ind);
            out.push_str("local ");
            out.push_str(src);
            out.push_str(nl);
        } else {
            out.push_str(line);
        }
    }
    out
}

fn replace_local_string(text: &str, replacement: &str) -> String {
    let needle = "(local \"";
    if let Some(i) = text.find(needle) {
        let rest = &text[i + needle.len()..];
        if let Some(j) = rest.find('"') {
            let end = i + needle.len() + j + 1;
            let mut out = String::with_capacity(text.len());
            out.push_str(&text[..i]);
            out.push_str(replacement);
            out.push_str(&text[end..]);
            return out;
        }
    }
    text.to_string()
}

fn copy_spec(root: &Path, file: &Path, tmp: &Path) {
    copy_spec_text(root, file, tmp);
    let name = file.file_name().unwrap_or_default();
    let out = tmp.join(name);
    let src = trim_slash(&src_root(root, Path::new(name)));
    let text = read_file(&out).unwrap_or_default();
    let replaced = replace_local_dot(&text, &src);
    write_file(&replaced, &out, true);
}

fn copy_spec_text(root: &Path, file: &Path, tmp: &Path) {
    let name = file.file_name().unwrap_or_default();
    let src = format!(
        "(local \"{}\"",
        trim_slash(&src_root(root, Path::new(name)))
    );
    let text = read_file(file).unwrap_or_default();
    let replaced = replace_local_string(&text, &src);
    write_file(&replaced, &tmp.join(name), true);
}

// ---------------------------------------------------------------------------
// status and the plain apply
// ---------------------------------------------------------------------------

fn do_status(root: &Path) -> i32 {
    for n in manifest_names(root) {
        println_text(&format!("{}  {}", n, package_state(&n)));
    }
    0
}

fn do_apply_all(root: &Path) -> i32 {
    let cli = state_cli(root);
    if !cli.is_file() {
        println_text("package manager not found: set CONSOLE_PM_CLI");
        1
    } else {
        system_exit_code(
            &racket_bin(),
            &[
                path_to_string(&cli),
                "apply".to_string(),
                path_to_string(&root.join("state/manifests")),
                "--confirm".to_string(),
            ],
        )
    }
}

// ---------------------------------------------------------------------------
// embedded tools (editor, screen, state)
// ---------------------------------------------------------------------------

fn run_console(verb: &str, args: &[String]) -> i32 {
    let bin = prefix_dir().join("console/current/bin/console");
    match Command::new(&bin).arg(verb).args(args).status() {
        Ok(s) => s.code().unwrap_or(1),
        Err(_) => 1,
    }
}

fn quick_show(file: Option<&str>) {
    let args: Vec<String> = file.map(|f| vec![f.to_string()]).unwrap_or_default();
    run_console("quick-show", &args);
}

fn lean_edit(args: &[String]) -> i32 {
    run_console("lean-edit", args)
}

fn full_main(args: &[String]) {
    run_console("editor", args);
}

fn update_run(args: &[String]) -> i32 {
    run_console("update", args)
}

fn run_multiplexer() {
    run_console("screen", &[]);
}

fn run_cli(args: &[String]) -> i32 {
    run_console("state", args)
}

fn run_editor(args: &[String]) -> i32 {
    let edit = args.first().map(|s| s == "edit").unwrap_or(false);
    let tool = args
        .first()
        .map(|s| {
            ["update", "test", "docs", "trace", "record", "record-module"].contains(&s.as_str())
        })
        .unwrap_or(false);
    if env_nonempty("RUNFILE_BIN").is_none() {
        let runfile_bin = prefix_dir().join("runfile/current/bin/runfile");
        if runfile_bin.is_file() {
            set_env("RUNFILE_BIN", &path_to_string(&runfile_bin));
        }
    }
    if edit {
        quick_show(args.get(1).map(|s| s.as_str()));
    }
    if tool {
        update_run(args)
    } else if edit && io::stdin().is_terminal() {
        lean_edit(&args[1..]);
        0
    } else {
        full_main(args);
        0
    }
}

fn run_embedded(args: &[String]) -> i32 {
    let verb = &args[0];
    let rest = &args[1..];
    match verb.as_str() {
        "edit" => run_editor(args),
        "editor" => run_editor(rest),
        "screen" => {
            run_multiplexer();
            0
        }
        _ => run_cli(rest),
    }
}

fn run_settings() -> i32 {
    let path = console_settings::settings::settings_path();
    if !path.is_file() {
        eprintln!("run from the console folder, settings file not found");
        return 1;
    }
    match console_settings::run_tui(console_settings::StartTab::Settings) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

// ---------------------------------------------------------------------------
// links and packages
// ---------------------------------------------------------------------------

fn link_target(name: &str) -> Option<PathBuf> {
    let cur = prefix_dir().join(name).join("current");
    if link_exists(&cur) {
        resolve_path(&cur)
    } else {
        None
    }
}

fn flip_link(name: &str, target: &Path) {
    let base = prefix_dir().join(name);
    let cur = base.join("current");
    let tmp = base.join("current-dev-tmp");
    if link_exists(&tmp) {
        let _ = fs::remove_file(&tmp);
    }
    let _ = symlink(target, &tmp);
    rename_replace(&tmp, &cur);
}

fn package_healthy(name: &str) -> bool {
    let bin = prefix_dir().join(name).join("current/bin");
    let files = if bin.is_dir() {
        directory_list(&bin)
    } else {
        Vec::new()
    };
    if files.is_empty() || !files.iter().all(|f| is_executable(f)) {
        return false;
    }
    name != "console"
        || run_quiet(
            60,
            &path_to_string(&bin.join("console")),
            &["--version".to_string()],
        ) == 0
}

fn do_dev(root: &Path, names: &[String]) -> i32 {
    let wanted: Vec<String> = if names.is_empty() {
        vec!["console".to_string()]
    } else {
        names.to_vec()
    };
    let known = manifest_names(root);
    if !wanted.iter().all(|n| known.contains(n)) {
        println_text("dev: unknown package name; console-entry status lists the names");
        return 1;
    }
    let before: Vec<(String, Option<PathBuf>)> =
        wanted.iter().map(|n| (n.clone(), link_target(n))).collect();
    let tmp = make_temporary_file("console-dev-", true);
    for n in &wanted {
        copy_spec(root, &spec_path(root, n), &tmp);
    }
    println_text(&format!(
        "dev: building {}, this can take minutes",
        wanted.join(" ")
    ));
    let nice = find_executable_path("nice");
    let rc = if let Some(nice) = nice {
        system_exit_code(
            &path_to_string(&nice),
            &[
                "-n".to_string(),
                "0".to_string(),
                racket_bin(),
                path_to_string(&state_cli(root)),
                "apply".to_string(),
                path_to_string(&tmp),
                "--confirm".to_string(),
            ],
        )
    } else {
        system_exit_code(
            &racket_bin(),
            &[
                path_to_string(&state_cli(root)),
                "apply".to_string(),
                path_to_string(&tmp),
                "--confirm".to_string(),
            ],
        )
    };
    delete_directory_files(&tmp);
    let bad: Vec<String> = if rc == 0 {
        wanted
            .iter()
            .filter(|n| !package_healthy(n))
            .cloned()
            .collect()
    } else {
        wanted.clone()
    };
    if bad.is_empty() {
        for n in &wanted {
            println_text(&format!("dev: {} is good: {}", n, package_state(n)));
        }
        0
    } else {
        println_text(&format!(
            "dev: FAILED for {} (state exit {})",
            bad.join(" "),
            rc
        ));
        for (n, target) in &before {
            if !bad.contains(n) {
                continue;
            }
            match target {
                None => println_text(&format!(
                    "dev: {} had no earlier version, nothing to return to",
                    n
                )),
                Some(t) if t.is_dir() => {
                    flip_link(n, t);
                    println_text(&format!(
                        "dev: {} returned to the last good version {}",
                        n,
                        package_state(n)
                    ));
                }
                Some(t) => println_text(&format!(
                    "dev: {} last good version is gone from the store: {}",
                    n,
                    path_to_string(t)
                )),
            }
        }
        1
    }
}

// ---------------------------------------------------------------------------
// live builds
// ---------------------------------------------------------------------------

fn clear_link(link: &Path) {
    if let Some(base) = link.parent() {
        make_directory_star(base);
    }
    if link_exists(link) || link.exists() {
        let _ = fs::remove_file(link);
    }
}

fn do_live_one(root: &Path, name: &str) -> i32 {
    let spec_file = spec_path(root, name);
    if !spec_file.is_file() {
        println_text(&format!("live: unknown package name {}", name));
        return 1;
    }
    if git_commit(root, name).is_some() {
        println_text(&format!("live: {} is a git package, use i", name));
        return 1;
    }
    let spec = match call_with_spec(&spec_file) {
        Some(s) => s,
        None => return 1,
    };
    let src = spec_source_path(&spec).unwrap_or_default();
    let steps = spec_steps(&spec);
    let cargo_step = steps
        .iter()
        .find(|s| {
            let l = match sexp_list(s) {
                Some(l) => l,
                None => return false,
            };
            l.len() >= 3
                && sexp_atom(&l[0]) == Some("run")
                && sexp_list(&l[2])
                    .map(|a| a.iter().any(|x| sexp_atom(x) == Some("cargo")))
                    .unwrap_or(false)
        })
        .cloned();
    if cargo_step.is_none() {
        return do_live_racket(&spec, name, &src);
    }
    let argv: Vec<String> = cargo_step
        .as_ref()
        .and_then(sexp_list)
        .and_then(|l| l.get(2))
        .and_then(sexp_list)
        .map(|l| l.iter().map(sexp_to_string).collect())
        .unwrap_or_default();
    let td_pos = argv.iter().position(|x| x == "--target-dir");
    let td_name = match td_pos.and_then(|i| argv.get(i + 1)) {
        Some(t) => t.clone(),
        None => {
            println_text(&format!(
                "live: {} has no cargo build with --target-dir, use console-entry dev {}",
                name, name
            ));
            return 1;
        }
    };
    let target = home_dir()
        .join(".local/share/state/cache")
        .join(name)
        .join(&td_name);
    make_directory_star(&target);
    let mut live_argv: Vec<String> = Vec::new();
    let mut i = 0;
    while i < argv.len() {
        if argv[i] == "--target-dir" && i + 1 < argv.len() {
            live_argv.push("--target-dir".to_string());
            live_argv.push(path_to_string(&target));
            i += 2;
        } else {
            live_argv.push(argv[i].clone());
            i += 1;
        }
    }
    set_env("RUSTC_WRAPPER", "");
    println_text(&format!(
        "live: building {} in its source folder, target {}",
        name,
        path_to_string(&target)
    ));
    let old_path = std::env::var("PATH").unwrap_or_default();
    set_env(
        "PATH",
        &format!("{}/.cargo/bin:{}", path_to_string(&home_dir()), old_path),
    );
    let exe = live_argv.first().and_then(|x| find_executable_path(x));
    let rc = match exe {
        Some(exe) => {
            let old = std::env::current_dir().ok();
            let _ = std::env::set_current_dir(&src);
            let rc = system_exit_code(&path_to_string(&exe), &live_argv[1..]);
            if let Some(old) = old {
                let _ = std::env::set_current_dir(old);
            }
            rc
        }
        None => 127,
    };
    let installs = spec_installs(&spec);
    let mut pairs: Vec<(PathBuf, String)> = Vec::new();
    for b in &installs {
        let l = match sexp_list(b) {
            Some(l) if l.first().and_then(sexp_atom) == Some("bin") => l,
            _ => continue,
        };
        if l.len() < 3 {
            continue;
        }
        let from_name = sexp_to_string(&l[1]);
        let to_name = sexp_to_string(&l[2]);
        let from = if td_name.len() < from_name.len() && from_name.starts_with(&td_name) {
            target.join(&from_name[td_name.len() + 1..])
        } else {
            src.join(&from_name)
        };
        pairs.push((from, to_name));
    }
    if rc != 0 {
        println_text(&format!(
            "live: build failed for {} (exit {}), the installed version is untouched",
            name, rc
        ));
        return 1;
    }
    if !pairs.iter().any(|(p, _)| p.is_file()) {
        println_text(
            "live: build finished but a binary is missing, the installed version is untouched",
        );
        return 1;
    }
    let live = prefix_dir().join(name).join("live");
    for (from, to) in &pairs {
        if !from.is_file() {
            continue;
        }
        let link = live.join(to);
        if let Some(base) = link.parent() {
            make_directory_star(base);
        }
        if link_exists(&link) {
            let _ = fs::remove_file(&link);
        }
        let _ = symlink(from, &link);
    }
    for b in &installs {
        let l = match sexp_list(b) {
            Some(l) if l.first().and_then(sexp_atom) == Some("copy-tree") => l,
            _ => continue,
        };
        if l.len() < 3 {
            continue;
        }
        let tl = live.join(sexp_to_string(&l[2]));
        if link_exists(&tl) || tl.is_file() {
            let _ = fs::remove_file(&tl);
        }
        let _ = symlink(src.join(sexp_to_string(&l[1])), &tl);
    }
    flip_link(name, &live);
    println_text(&format!(
        "live: {} runs from the live build; console-entry dev {} on exit makes the full build",
        name, name
    ));
    0
}

fn do_live_racket(spec: &Sexp, name: &str, src: &Path) -> i32 {
    let installs = spec_installs(spec);
    let steps = spec_steps(spec);
    let exe_step = steps
        .iter()
        .find(|s| {
            let l = match sexp_list(s) {
                Some(l) => l,
                None => return false,
            };
            l.len() >= 3
                && sexp_atom(&l[0]) == Some("run")
                && sexp_list(&l[2])
                    .map(|a| a.iter().any(|x| sexp_atom(x) == Some("exe")))
                    .unwrap_or(false)
        })
        .cloned();
    let entry: Option<String> = exe_step
        .as_ref()
        .and_then(sexp_list)
        .and_then(|l| l.get(2))
        .and_then(sexp_list)
        .and_then(|l| l.last())
        .map(|x| path_to_string(&src.join(sexp_to_string(x))));
    let live = prefix_dir().join(name).join("live");
    make_directory_star(&live);
    let mut n = 0;
    for b in &installs {
        let l = match sexp_list(b) {
            Some(l) => l,
            None => continue,
        };
        if l.first().and_then(sexp_atom) == Some("copy-tree") && l.len() >= 3 {
            let link = live.join(sexp_to_string(&l[2]));
            clear_link(&link);
            let _ = symlink(src.join(sexp_to_string(&l[1])), &link);
            n += 1;
        } else if l.first().and_then(sexp_atom) == Some("bin") {
            if let Some(entry) = &entry {
                if l.len() >= 3 {
                    let link = live.join(sexp_to_string(&l[2]));
                    clear_link(&link);
                    let script = format!(
                        "#!/bin/sh\nexport LANG=C.UTF-8 LC_ALL=C.UTF-8 PLTCOMPILEDROOTS=\"$HOME/run-compiled\"\nexec \"{}\" -y \"{}\" \"$@\"\n",
                        racket_bin(),
                        entry
                    );
                    write_file(&script, &link, true);
                    set_mode(&link, 0o755);
                    n += 1;
                }
            }
        }
    }
    if n == 0 {
        println_text(&format!("live: {} has nothing to link", name));
        1
    } else {
        flip_link(name, &live);
        println_text(&format!(
            "live: {} runs from its source folder, edits load after a restart, no build",
            name
        ));
        0
    }
}

fn do_live_racket_old(spec: &Sexp, name: &str, src: &Path) -> i32 {
    let installs = spec_installs(spec);
    let live = prefix_dir().join(name).join("live");
    make_directory_star(&live);
    let mut n = 0;
    for b in &installs {
        let l = match sexp_list(b) {
            Some(l) if l.first().and_then(sexp_atom) == Some("copy-tree") && l.len() >= 3 => l,
            _ => continue,
        };
        let from = src.join(sexp_to_string(&l[1]));
        let link = live.join(sexp_to_string(&l[2]));
        clear_link(&link);
        let _ = symlink(&from, &link);
        n += 1;
    }
    if n == 0 {
        println_text(&format!("live: {} has nothing to link", name));
        1
    } else {
        flip_link(name, &live);
        println_text(&format!(
            "live: {} runs from its source folder, edits load without a build",
            name
        ));
        0
    }
}

fn do_live(root: &Path, names: &[String]) -> i32 {
    if names.is_empty() {
        println_text("live: name a package, for example console-entry live console");
        1
    } else {
        let mut rc = 0;
        for n in names {
            rc = rc.max(do_live_one(root, n));
        }
        rc
    }
}

// ---------------------------------------------------------------------------
// the shared server
// ---------------------------------------------------------------------------

fn server_bin() -> PathBuf {
    match env_nonempty("CONSOLE_SERVER_BIN") {
        Some(named) => complete_path(Path::new(&named)),
        None => prefix_dir().join("console-server/current/bin/console-server"),
    }
}

fn server_log_path() -> PathBuf {
    home_dir().join(".local/state/console/server.log")
}

fn server_up(bin: &Path) -> bool {
    run_quiet(5, &path_to_string(bin), &["ping".to_string()]) == 0
}

fn do_serve() -> i32 {
    let bin = server_bin();
    if !bin.is_file() {
        println_text("server not installed: console-entry dev console-server");
        return 1;
    }
    if server_up(&bin) {
        println_text("server already running");
        return 0;
    }
    let log = server_log_path();
    if let Some(parent) = log.parent() {
        make_directory_star(parent);
    }
    let setsid = find_executable_path("setsid");
    let mut cmd = match &setsid {
        Some(setsid) => {
            let mut c = Command::new(setsid);
            c.arg(&bin).arg("serve");
            c
        }
        None => {
            let mut c = Command::new(&bin);
            c.arg("serve");
            c
        }
    };
    spawn_with_files(&mut cmd, &log);
    println_text("server starting in the background");
    0
}

fn do_stop() -> i32 {
    let bin = server_bin();
    if !bin.is_file() {
        println_text("server not installed: console-entry dev console-server");
        1
    } else {
        system_exit_code(&path_to_string(&bin), &["stop".to_string()])
    }
}

fn server_ask(bin: &Path, words: &[String]) -> String {
    match Command::new(bin).args(words).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        Err(_) => String::new(),
    }
}

fn parse_last_rc(s: &str) -> Option<String> {
    let marker = " last rc ";
    let i = s.find(marker)?;
    let rest = &s[i + marker.len()..];
    let bytes = rest.as_bytes();
    let mut end = 0;
    if end < bytes.len() && bytes[end] == b'-' {
        end += 1;
    }
    let digits = end;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == digits || end >= bytes.len() || bytes[end] != b' ' {
        return None;
    }
    Some(rest[..end].to_string())
}

fn do_dev_forward(root: &Path, names: &[String]) -> i32 {
    let bin = server_bin();
    if bin.is_file() && server_up(&bin) {
        println_text("dev: the server runs it");
        let mut words = vec!["dev".to_string()];
        words.extend(names.iter().cloned());
        let started = server_ask(&bin, &words);
        println_text(&format!("dev: {}", started));
        if started.starts_with("busy") {
            return 1;
        }
        loop {
            let s = server_ask(&bin, &["dev-status".to_string()]);
            if s.starts_with("dev running") {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            println_text(&s);
            return match parse_last_rc(&s) {
                Some(code) if code == "0" => 0,
                _ => 1,
            };
        }
    }
    do_dev(root, names)
}

// ---------------------------------------------------------------------------
// fingerprints
// ---------------------------------------------------------------------------

fn fingerprint_dir() -> PathBuf {
    home_dir().join(".local/state/console/fingerprints")
}

fn fingerprint_file(name: &str) -> PathBuf {
    fingerprint_dir().join(name)
}

fn spec_folder(root: &Path, name: &str) -> Option<PathBuf> {
    let form = call_with_spec(&spec_path(root, name))?;
    spec_source_path(&form)
}

fn fp_skipped(n: &str) -> bool {
    ["compiled", "target", ".git", "node_modules"].contains(&n) || n.starts_with("target")
}

fn fp_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = directory_list(dir)
        .into_iter()
        .map(|p| path_to_string(Path::new(p.file_name().unwrap_or_default())))
        .collect();
    names.sort();
    names
}

fn fp_entries(dir: &Path, rel: &str) -> Vec<String> {
    let mut out = Vec::new();
    for n in fp_names(dir) {
        if fp_skipped(&n) {
            continue;
        }
        let p = dir.join(&n);
        let r = format!("{}/{}", rel, n);
        if link_exists(&p) {
            out.push(format!("{} l", r));
        } else if p.is_dir() {
            out.extend(fp_entries(&p, &r));
        } else if p.is_file() {
            out.push(format!("{} {} {}", r, file_size(&p), mtime_secs(&p)));
        }
    }
    out
}

fn fp_newest(dir: &Path) -> u64 {
    let mut t = 0;
    for n in fp_names(dir) {
        if fp_skipped(&n) {
            continue;
        }
        let p = dir.join(&n);
        if link_exists(&p) {
            continue;
        }
        if p.is_dir() {
            t = t.max(fp_newest(&p));
        } else if p.is_file() {
            t = t.max(mtime_secs(&p));
        }
    }
    t
}

fn git_commit(root: &Path, name: &str) -> Option<String> {
    let form = call_with_spec(&spec_path(root, name))?;
    let src = spec_source_inner(&form)?;
    let l = sexp_list(src)?;
    if l.first().and_then(sexp_atom) == Some("git") && l.len() >= 3 {
        l.get(2).and_then(sexp_atom).map(|s| s.to_string())
    } else {
        None
    }
}

fn source_newer(root: &Path, name: &str) -> bool {
    let cur = prefix_dir().join(name).join("current");
    let result = (|| -> Option<bool> {
        if git_commit(root, name).is_some() {
            return Some(false);
        }
        if !(link_exists(&cur) || cur.is_dir()) {
            return Some(false);
        }
        let folder = spec_folder(root, name)?;
        Some(fp_newest(&folder) > mtime_secs(&cur))
    })();
    result.unwrap_or(false)
}

fn current_fingerprint(root: &Path, name: &str) -> String {
    match git_commit(root, name) {
        Some(c) => format!("git-{}", c),
        None => current_fingerprint_local(root, name),
    }
}

fn current_fingerprint_local(root: &Path, name: &str) -> String {
    let folder = spec_folder(root, name).unwrap_or_default();
    let joined = fp_entries(&folder, "").join("\n");
    format!("m1-{}", sha1_hex(joined.as_bytes()))
}

fn stored_fingerprint(name: &str) -> Option<String> {
    let p = fingerprint_file(name);
    if !p.is_file() {
        return None;
    }
    let t = read_file(&p)?.trim().to_string();
    if t.starts_with("m1-") || t.starts_with("git-") {
        Some(t)
    } else {
        None
    }
}

fn record_fingerprints(marks: &[(String, String)]) {
    make_directory_star(&fingerprint_dir());
    for m in marks {
        write_file(&m.1, &fingerprint_file(&m.0), true);
    }
}

fn do_dev_marked(root: &Path, names: &[String]) -> i32 {
    let wanted: Vec<String> = if names.is_empty() {
        vec!["console".to_string()]
    } else {
        names.to_vec()
    };
    let known = manifest_names(root);
    let marks: Vec<(String, String)> = if wanted.iter().all(|n| known.contains(n)) {
        wanted
            .iter()
            .map(|n| (n.clone(), current_fingerprint(root, n)))
            .collect()
    } else {
        Vec::new()
    };
    let rc = do_dev_forward(root, names);
    if rc == 0 && !marks.is_empty() {
        record_fingerprints(&marks);
    }
    rc
}

fn is_installed(m: &(String, String)) -> bool {
    package_state(&m.0) != "not installed"
}

fn do_update(root: &Path, dry: bool) -> i32 {
    let marks: Vec<(String, String)> = manifest_names(root)
        .iter()
        .map(|n| (n.clone(), current_fingerprint(root, n)))
        .collect();
    let baseline: Vec<(String, String)> = marks
        .iter()
        .filter(|m| is_installed(m) && stored_fingerprint(&m.0).is_none())
        .cloned()
        .collect();
    let changed: Vec<(String, String)> = marks
        .iter()
        .filter(|m| {
            is_installed(m)
                && !baseline.contains(m)
                && stored_fingerprint(&m.0) != Some(m.1.clone())
        })
        .cloned()
        .collect();
    for m in &marks {
        let state = if !is_installed(m) {
            "not installed: skipped, console-entry dev NAME installs it".to_string()
        } else if baseline.contains(m) {
            "installed, no earlier fingerprint: baseline".to_string()
        } else if changed.contains(m) {
            "changed: will rebuild".to_string()
        } else {
            "unchanged".to_string()
        };
        println_text(&format!("update: {} {}", m.0, state));
    }
    if dry {
        return 0;
    }
    record_fingerprints(&baseline);
    if changed.is_empty() {
        println_text("update: nothing changed");
        0
    } else {
        let names: Vec<String> = changed.iter().map(|m| m.0.clone()).collect();
        let rc = do_dev_forward(root, &names);
        if rc == 0 {
            record_fingerprints(&changed);
        }
        rc
    }
}

// ---------------------------------------------------------------------------
// devwatch
// ---------------------------------------------------------------------------

fn changed_files(folder: &Path, stamp: &Path) -> String {
    let find = find_executable_path("find")
        .map(|p| path_to_string(&p))
        .unwrap_or_else(|| "find".to_string());
    let out = Command::new(find)
        .arg(folder)
        .arg("-newer")
        .arg(path_to_string(stamp))
        .args([
            "-type",
            "f",
            "-not",
            "-path",
            "*/.git/*",
            "-not",
            "-path",
            "*/target*/*",
            "-not",
            "-path",
            "*/compiled/*",
            "-print",
            "-quit",
        ])
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Err(_) => String::new(),
    }
}

fn start_devwatch() {
    let exe = prefix_dir().join("console-entry/current/bin/console-entry");
    let log = devmode_dir().join("devwatch.log");
    if !exe.is_file() {
        return;
    }
    let setsid = find_executable_path("setsid");
    let mut cmd = match &setsid {
        Some(setsid) => {
            let mut c = Command::new(setsid);
            c.arg(&exe).arg("devwatch");
            c
        }
        None => {
            let mut c = Command::new(&exe);
            c.arg("devwatch");
            c
        }
    };
    spawn_with_files(&mut cmd, &log);
}

fn do_devwatch(root: Option<&Path>) -> i32 {
    let rootfile = devmode_dir().join("root");
    let known: Option<String> = match root {
        Some(r) => Some(path_to_string(r)),
        None => {
            if rootfile.is_file() {
                read_file(&rootfile).map(|t| t.trim().to_string())
            } else {
                None
            }
        }
    };
    let flag = devmode_dir().join("dev-mode");
    let running = devmode_dir().join("devwatch-running");
    make_directory_star(&devmode_dir());
    make_directory_star(&fingerprint_dir());
    let known = match known {
        Some(k) => k,
        None => {
            println_text("devwatch: console root unknown");
            return 1;
        }
    };
    if running.is_file() && now_secs().saturating_sub(mtime_secs(&running)) < 15 {
        println_text("devwatch: already running");
        return 0;
    }
    loop {
        if !flag.exists() {
            break;
        }
        write_file("x", &running, true);
        for n in manifest_names(Path::new(&known)) {
            if package_state(&n) == "not installed" {
                continue;
            }
            let stamp = fingerprint_dir().join(format!("live-{}", n));
            let folder = spec_folder(Path::new(&known), &n);
            let folder = match folder {
                Some(f) => f,
                None => continue,
            };
            if !stamp.is_file() {
                write_file("x", &stamp, true);
            } else if !changed_files(&folder, &stamp).is_empty() {
                write_file("x", &stamp, true);
                println_text(&format!("devwatch: {} changed, live build", n));
                flush_output();
                let (rc, text) = with_captured(|| do_live(Path::new(&known), &[n.clone()]));
                print_text(&text);
                if rc == 0 {
                    clear_error(&n);
                } else {
                    record_error(&n, &text);
                }
                flush_output();
            }
        }
        std::thread::sleep(Duration::from_secs(4));
    }
    if running.is_file() {
        let _ = fs::remove_file(&running);
    }
    0
}

// ---------------------------------------------------------------------------
// dev mode errors
// ---------------------------------------------------------------------------

fn errors_dir() -> PathBuf {
    devmode_dir().join("dev-errors")
}

fn error_file(name: &str) -> PathBuf {
    errors_dir().join(format!("{}.log", name))
}

fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let take = if lines.len() > n {
        &lines[lines.len() - n..]
    } else {
        &lines[..]
    };
    take.join("\n")
}

fn record_error(name: &str, text: &str) {
    make_directory_star(&errors_dir());
    write_file(
        &format!("{}\n", last_lines(text, 150)),
        &error_file(name),
        true,
    );
}

fn clear_error(name: &str) {
    let f = error_file(name);
    if f.is_file() {
        let _ = fs::remove_file(f);
    }
}

fn error_count() -> usize {
    if errors_dir().is_dir() {
        directory_list(&errors_dir()).len()
    } else {
        0
    }
}

fn do_deverrors(args: &[String]) -> i32 {
    if args.first().map(|a| a == "clear").unwrap_or(false) {
        if errors_dir().is_dir() {
            for f in directory_list(&errors_dir()) {
                let _ = fs::remove_file(f);
            }
        }
        println_text("dev errors cleared");
        0
    } else if error_count() == 0 {
        println_text("no dev errors");
        0
    } else {
        for f in directory_list(&errors_dir()) {
            println_text(&format!(
                "===== {}",
                path_to_string(Path::new(f.file_name().unwrap_or_default()))
            ));
            print_text(&read_file(&f).unwrap_or_default());
        }
        1
    }
}

fn update_recorded(root: &Path, dry: bool) -> i32 {
    let (rc, text) = with_captured(|| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| do_update(root, dry)))
            .unwrap_or_else(|e| {
                let msg = if let Some(s) = e.downcast_ref::<String>() {
                    s.clone()
                } else if let Some(s) = e.downcast_ref::<&str>() {
                    s.to_string()
                } else {
                    "unknown error".to_string()
                };
                println_text(&format!("update failed: {}", msg));
                1
            })
    });
    print_text(&text);
    let devlog = match env_nonempty("CONSOLE_SERVER_SOCKET") {
        Some(s) => {
            let complete = complete_path(Path::new(&s));
            complete
                .parent()
                .map(|p| p.join("dev.log"))
                .unwrap_or_else(|| devmode_dir().join("dev.log"))
        }
        None => devmode_dir().join("dev.log"),
    };
    let extra = if devlog.is_file() {
        format!(
            "\n----- server build log, last lines\n{}",
            last_lines(&read_file(&devlog).unwrap_or_default(), 150)
        )
    } else {
        String::new()
    };
    if !dry {
        if rc == 0 {
            clear_error("update");
        } else {
            record_error("update", &format!("{}{}", text, extra));
        }
    }
    rc
}

fn devmode_dir() -> PathBuf {
    home_dir().join(".local/state/console")
}

fn do_devmode(root: Option<&Path>, args: &[String]) -> i32 {
    let verb = args
        .first()
        .cloned()
        .unwrap_or_else(|| "toggle".to_string());
    let flag = devmode_dir().join("dev-mode");
    let rootfile = devmode_dir().join("root");
    let on = flag.is_file();
    let from_file = if rootfile.is_file() {
        read_file(&rootfile).map(|t| t.trim().to_string())
    } else {
        None
    };
    let known: Option<String> = match root {
        Some(r) => Some(path_to_string(r)),
        None => match from_file {
            Some(f) if !f.is_empty() && Path::new(&f).is_dir() => Some(f),
            _ => None,
        },
    };
    make_directory_star(&devmode_dir());
    if let Some(k) = &known {
        write_file(k, &rootfile, true);
    }
    match verb.as_str() {
        "status" => {
            println_text(if on { "dev mode on" } else { "dev mode off" });
            0
        }
        _ if known.is_none() => {
            println_text(
                "devmode: console root unknown, run console-entry devmode status once inside it",
            );
            1
        }
        "on" => {
            write_file("on\n", &flag, true);
            start_devwatch();
            println_text("dev mode on");
            0
        }
        "toggle" if !on => {
            write_file("on\n", &flag, true);
            start_devwatch();
            println_text("dev mode on");
            0
        }
        "off" | "toggle" => {
            if on {
                let _ = fs::remove_file(&flag);
            }
            println_text("dev mode off: building everything changed");
            update_recorded(Path::new(known.as_deref().unwrap_or("")), false)
        }
        _ => {
            println_text("console-entry devmode [on|off|toggle|status]");
            1
        }
    }
}

// ---------------------------------------------------------------------------
// usage and install
// ---------------------------------------------------------------------------

fn usage() {
    for line in [
        "console-entry status   what is installed",
        "console-entry update [--dry]  rebuild only changed packages (fingerprints)",
        "console-entry apply    apply the whole manifest",
        "console-entry serve    start the shared server in the background",
        "console-entry dev [NAME]  build through state, health check, roll back on failure",
        "console-entry stop      stop the shared server",
        "console-entry devmode [on|off|toggle|status]  dev mode, off builds everything changed",
        "console-entry edit      the editor: edit FILE",
        "console-entry editor    the editor verbs",
        "console-entry screen the screen",
        "console-entry devwatch  live builds of changed packages while dev mode is on",
        "console-entry deverrors [clear]  print the build errors of dev mode",
        "console-entry settings   the settings interface",
        "console-entry state        the package manager",
    ] {
        println_text(line);
    }
}

fn home_bin(parts: &[&str]) -> PathBuf {
    let mut p = home_dir();
    for part in parts {
        p.push(part);
    }
    p
}

#[allow(non_upper_case_globals)]
const fetch_list: [&str; 6] = [
    "console/Cargo.toml",
    "editor/editor/editor/Cargo.toml",
    "runfile/Cargo.toml",
    "brochure/Cargo.toml",
    "server/Cargo.toml",
    "web-interface/Cargo.toml",
];

fn write_specs(root: &Path, tmp: &Path) {
    let dir = root.join("state/manifests");
    for f in directory_list(&dir) {
        if spec_file_name(&f) {
            copy_spec(root, &f, tmp);
        }
    }
}

fn add_profile_path() {
    let prof = home_bin(&[".profile"]);
    let mark = "# console";
    let already = prof.is_file() && read_file(&prof).map(|t| t.contains(mark)).unwrap_or(false);
    if already {
        return;
    }
    let text = format!(
        "{}\nexport PATH=\"$HOME/.cargo/bin:$HOME/opt/racket-full/bin:$PATH\"\nfor d in \"{}\"/*/current/bin; do [ -d \"$d\" ] && PATH=\"$d:$PATH\"; done\nexport PATH\n",
        mark,
        path_to_string(&prefix_dir())
    );
    write_file(&text, &prof, false);
    println_text("PATH lines added to ~/.profile");
}

fn set_login_shell() {
    let sh = prefix_dir().join("console/current/bin/console");
    let s = path_to_string(&sh);
    if !(sh.is_file() && system_exit_code(&s, &["--version".to_string()]) == 0) {
        println_text("console not installed: login shell unchanged");
        return;
    }
    if let Ok(text) = fs::read_to_string("/etc/shells") {
        if !text.lines().any(|l| l == s) {
            write_file(&format!("{}\n", s), Path::new("/etc/shells"), false);
        }
    }
    let chsh = find_executable_path("chsh");
    if let Some(chsh) = chsh {
        if system_exit_code(&path_to_string(&chsh), &["-s".to_string(), s.clone()]) == 0 {
            println_text("login shell set");
            return;
        }
    }
    println_text(&format!("set the login shell by hand: {}", s));
}

fn do_install(root: &Path) -> i32 {
    let rk = racket_bin();
    let cli = state_cli(root);
    let cargo = if home_bin(&[".cargo", "bin", "cargo"]).is_file() {
        home_bin(&[".cargo", "bin", "cargo"])
    } else if let Some(p) = find_executable_path("cargo") {
        p
    } else if let Some(prefix) = std::env::var_os("PREFIX") {
        PathBuf::from(prefix).join("bin/cargo")
    } else {
        PathBuf::from("/usr/bin/cargo")
    };
    set_env(
        "PATH",
        &format!(
            "{}:{}:{}",
            path_to_string(&home_bin(&[".cargo", "bin"])),
            Path::new(&rk)
                .parent()
                .map(path_to_string)
                .unwrap_or_default(),
            std::env::var("PATH").unwrap_or_default()
        ),
    );
    if !cargo.is_file() {
        println_text("cargo not found: run install.sh");
        return 1;
    }
    if !cli.is_file() {
        println_text("package manager not found");
        return 1;
    }
    let mut bad: Option<&str> = None;
    for rel in fetch_list.iter() {
        let rel: &str = rel;
        println_text(&format!("== cargo fetch {}", rel));
        let ok = system_exit_code(
            &path_to_string(&cargo),
            &[
                "fetch".to_string(),
                "--manifest-path".to_string(),
                path_to_string(&root.join(rel)),
            ],
        ) == 0;
        if !ok {
            bad = Some(rel);
            break;
        }
    }
    if let Some(bad) = bad {
        println_text(&format!("cargo fetch failed: {}", bad));
        return 1;
    }
    let tmp = make_temporary_file("specs", true);
    write_specs(root, &tmp);
    println_text("== applying the manifests");
    let rc = system_exit_code(
        &rk,
        &[
            path_to_string(&cli),
            "apply".to_string(),
            path_to_string(&tmp),
            "--confirm".to_string(),
        ],
    );
    delete_directory_files(&tmp);
    if rc == 0 {
        add_profile_path();
        set_login_shell();
        0
    } else {
        println_text(&format!("apply failed: {}", rc));
        rc
    }
}

// ---------------------------------------------------------------------------
// vault
// ---------------------------------------------------------------------------

fn vault_dir() -> PathBuf {
    home_dir().join(".local/share/state/vault/vault.git")
}

fn vgit(args: &[&str]) -> (i32, String) {
    let git = find_executable_path("git")
        .map(|p| path_to_string(&p))
        .unwrap_or_else(|| "git".to_string());
    let mut cmd = Command::new(git);
    cmd.arg(format!("--git-dir={}", path_to_string(&vault_dir())));
    cmd.args([
        "-c",
        "credential.helper=",
        "-c",
        "credential.helper=!gh auth git-credential",
    ]);
    cmd.args(args);
    match cmd.output() {
        Ok(o) => {
            let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&o.stderr));
            (o.status.code().unwrap_or(1), text)
        }
        Err(_) => (1, String::new()),
    }
}

fn vault_remote() -> Option<String> {
    let r = vgit(&["remote", "get-url", "backup"]);
    if r.0 == 0 {
        Some(r.1.trim().to_string())
    } else {
        None
    }
}

fn vault_local_refs() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let (_, text) = vgit(&[
        "for-each-ref",
        "--format=%(refname) %(objectname)",
        "refs/vault/",
    ]);
    for line in text.split('\n').filter(|l| !l.is_empty()) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 2 {
            map.insert(parts[0].to_string(), parts[1].to_string());
        }
    }
    map
}

fn vault_remote_refs() -> Option<HashMap<String, String>> {
    let r = vgit(&["ls-remote", "backup", "refs/vault/*"]);
    if r.0 != 0 {
        return None;
    }
    let mut map = HashMap::new();
    for line in r.1.split('\n') {
        if !line.contains('\t') || line.ends_with("^{}") {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 2 {
            map.insert(parts[1].to_string(), parts[0].to_string());
        }
    }
    Some(map)
}

fn do_vault(args: &[String]) -> i32 {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("status");
    if !vault_dir().is_dir() {
        println_text("vault: no vault yet");
        return 0;
    }
    if sub == "remote" && args.len() > 1 {
        vgit(&["remote", "remove", "backup"]);
        let r = vgit(&["remote", "add", "backup", args[1].as_str()]);
        println_text(&format!(
            "vault: remote {}",
            if r.0 == 0 {
                args[1].clone()
            } else {
                r.1.clone()
            }
        ));
        return r.0;
    }
    if sub == "remote" {
        println_text(&format!(
            "vault: remote {}",
            vault_remote().unwrap_or_else(|| "none".to_string())
        ));
        return 0;
    }
    if sub == "setup" {
        let gh = find_executable_path("gh");
        let ghrun = |a: &[&str]| -> (i32, String) {
            match &gh {
                Some(exe) => run_capture_trim(exe, a),
                None => (1, String::new()),
            }
        };
        let u = if gh.is_some() {
            ghrun(&["api", "user", "--jq", ".login"])
        } else {
            (1, String::new())
        };
        if u.0 != 0 {
            println_text("vault: gh not logged in");
            return 1;
        }
        let name = "source-packages-vault";
        ghrun(&["repo", "create", name, "--public"]);
        let url = format!("https://github.com/{}/{}.git", u.1, name);
        vgit(&["remote", "remove", "backup"]);
        vgit(&["remote", "add", "backup", &url]);
        println_text(&format!("vault: remote {}", url));
        return 0;
    }
    if vault_remote().is_none() {
        println_text("vault: no backup remote");
        return 0;
    }
    if sub == "push" {
        let r = vgit(&["push", "backup", "+refs/vault/*:refs/vault/*"]);
        print_text(&r.1);
        println_text(&format!(
            "vault: push {}",
            if r.0 == 0 { "done" } else { "FAILED" }
        ));
        return r.0;
    }
    let rem = vault_remote_refs();
    let rem = match rem {
        Some(r) => r,
        None => {
            println_text("vault: remote unreachable");
            return 1;
        }
    };
    let loc = vault_local_refs();
    let ahead = loc.iter().filter(|(k, v)| rem.get(*k) != Some(*v)).count();
    let behind = rem.keys().filter(|k| !loc.contains_key(*k)).count();
    if ahead == 0 && behind == 0 {
        println_text("vault: up to date");
    } else {
        println_text(&format!(
            "vault: {} to push, {} only on remote",
            ahead, behind
        ));
    }
    0
}

// ---------------------------------------------------------------------------
// gitsigns
// ---------------------------------------------------------------------------

fn gitq(d: &Path, args: &[&str]) -> (i32, String) {
    let git = find_executable_path("git")
        .map(|p| path_to_string(&p))
        .unwrap_or_else(|| "git".to_string());
    match Command::new(git).arg("-C").arg(d).args(args).output() {
        Ok(o) => (
            o.status.code().unwrap_or(1),
            String::from_utf8_lossy(&o.stdout).trim().to_string(),
        ),
        Err(_) => (1, String::new()),
    }
}

fn git_sign(
    root: &Path,
    n: &str,
    rem: Option<&HashMap<String, String>>,
    loc: &HashMap<String, String>,
) -> String {
    if git_commit(root, n).is_some() {
        let pre = format!("refs/vault/{}/", n);
        let mine: Vec<(&String, &String)> =
            loc.iter().filter(|(k, _)| k.starts_with(&pre)).collect();
        let pushed = match rem {
            Some(rem) => mine.iter().all(|(k, v)| rem.get(*k) == Some(*v)),
            None => false,
        };
        if pushed {
            "pushed".to_string()
        } else {
            "unpushed".to_string()
        }
    } else {
        let d = match spec_folder(root, n) {
            Some(d) => d,
            None => return "untracked".to_string(),
        };
        if gitq(&d, &["rev-parse", "--is-inside-work-tree"]).0 != 0 {
            "untracked".to_string()
        } else if !gitq(&d, &["status", "--porcelain", "--", "."]).1.is_empty() {
            "modified".to_string()
        } else {
            let a = gitq(&d, &["rev-list", "--count", "@{u}..HEAD"]);
            if a.0 == 0 && a.1 == "0" {
                "pushed".to_string()
            } else {
                "unpushed".to_string()
            }
        }
    }
}

fn do_gitsigns(root: &Path) {
    let rem = vault_remote().and_then(|_| vault_remote_refs());
    let loc = vault_local_refs();
    for n in manifest_names(root) {
        let sign = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            git_sign(root, &n, rem.as_ref(), &loc)
        }))
        .unwrap_or_else(|_| "untracked".to_string());
        println_text(&format!("gitsign: {} {}", n, sign));
    }
}

// ---------------------------------------------------------------------------
// the command line
// ---------------------------------------------------------------------------

fn run(args: &[String]) -> i32 {
    let root = find_root();
    if args.is_empty() {
        usage();
        return 0;
    }
    let first = args[0].as_str();
    if ["edit", "editor", "screen", "state"].contains(&first) {
        return run_embedded(args);
    }
    match first {
        "serve" => return do_serve(),
        "stop" => return do_stop(),
        "settings" => return run_settings(),
        "deverrors" | "dev-errors" => return do_deverrors(&args[1..]),
        "devmode" => return do_devmode(root.as_deref(), &args[1..]),
        "devwatch" => return do_devwatch(root.as_deref()),
        _ => {}
    }
    let root = match root {
        Some(r) => r,
        None => {
            println_text("manifests not found: run in the console root or set CONSOLE_SOURCE_ROOT");
            return 1;
        }
    };
    match first {
        "status" => do_status(&root),
        "dev" => do_dev_marked(&root, &args[1..]),
        "dev-local" => {
            let manifests = manifest_names(&root);
            let ns: Vec<String> = args[1..]
                .iter()
                .filter(|n| manifests.contains(n))
                .cloned()
                .collect();
            let marks: Vec<(String, String)> = ns
                .iter()
                .map(|n| (n.clone(), current_fingerprint(&root, n)))
                .collect();
            let rc = do_dev(&root, &args[1..]);
            if rc == 0 && !marks.is_empty() {
                record_fingerprints(&marks);
            }
            rc
        }
        "live" => do_live(&root, &args[1..]),
        "vault" => do_vault(&args[1..]),
        "gitsigns" => {
            do_gitsigns(&root);
            0
        }
        "path" => {
            for n in &args[1..] {
                let bin = prefix_dir().join(n).join("current/bin");
                if bin.is_dir() {
                    for x in directory_list(&bin) {
                        println_text(&path_to_string(&x));
                    }
                }
            }
            0
        }
        "update" => update_recorded(&root, args[1..].iter().any(|a| a == "--dry")),
        "apply" => do_apply_all(&root),
        "install" => do_install(&root),
        _ => {
            usage();
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args));
}
