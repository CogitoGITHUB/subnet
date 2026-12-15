//! Undo mode: browse the git-backed tree of versions of the current file.
//!
//! Every saved version of the file is a commit on a hidden `refs/undo/<key>`
//! ref of the file's repository, so the whole mode works with `git` through
//! `std::process::Command` and nothing else.

#![allow(dead_code)]

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// The editor session undo mode acts on: the buffer, its file and the caret.
#[derive(Default)]
pub struct Session {
    /// buffer text
    pub text: String,
    /// file the buffer is editing
    pub file: PathBuf,
    /// caret offset in the buffer, in bytes
    pub point: usize,
    /// active editor layer
    pub layer: String,
    /// whether the buffer holds changes not yet saved
    pub unsaved: bool,
}

impl Session {
    /// A session editing `file` with an empty buffer.
    pub fn new(file: impl Into<PathBuf>) -> Self {
        Session {
            file: file.into(),
            layer: "visual".to_string(),
            ..Session::default()
        }
    }
}

/// One version in the tree.
#[derive(Default, Clone)]
pub struct Node {
    pub subject: String,
    /// commit time, as unix seconds
    pub time: String,
}

/// The version tree kept for the current file.
#[derive(Default)]
pub struct Tree {
    /// node id -> (column, row)
    pub pos: HashMap<String, (usize, usize)>,
    /// node id -> child ids, oldest first
    pub kids: HashMap<String, Vec<String>>,
    /// node id -> parent id
    pub parent: HashMap<String, String>,
    pub nodes: HashMap<String, Node>,
    /// node ids, oldest first
    pub order: Vec<String>,
    pub roots: Vec<String>,
    /// parent id -> child to follow
    pub prefer: HashMap<String, String>,
    /// node id -> file text at that version
    pub texts: HashMap<String, String>,
    pub cols: usize,
    pub rows: usize,
}

/// A command registered by this mode: `(keep-open . message)`.
pub type Handler = fn(&mut Undo, &mut Session) -> (bool, String);

#[derive(Clone, Copy)]
pub struct UndoCommand {
    pub run: Handler,
    pub open_needed: bool,
}

/// The state of undo mode.
#[derive(Default)]
pub struct Undo {
    pub active: bool,
    pub file: Option<String>,
    pub top: Option<String>,
    pub rel: Option<String>,
    /// file holding the node to come back to
    pub curf: Option<String>,
    pub cur: Option<String>,
    pub home: Option<String>,
    pub marked: Option<String>,
    pub orig_text: String,
    pub orig_point: usize,
    pub diff: Vec<String>,
    /// file -> (node, point) to come back to
    pub resume: HashMap<String, (String, usize)>,
    pub tree: Tree,
    /// command name -> command registered by this mode
    pub table: HashMap<String, UndoCommand>,
    /// the bar asks this for the rows of the undo view
    pub rows_hook: Option<fn(&Undo, usize, usize) -> Vec<String>>,
}

fn undo_glyph(u: &Undo, id: &str) -> char {
    if u.cur.as_deref() == Some(id) {
        '●'
    } else if u.marked.as_deref() == Some(id) {
        '◆'
    } else {
        '○'
    }
}

fn undo_put(cells: &mut HashMap<(usize, usize), char>, r: usize, x: usize, ch: char) {
    cells.insert((r, x), ch);
}

fn undo_draw(u: &Undo) -> HashMap<(usize, usize), char> {
    let mut cells = HashMap::new();
    for (id, p) in &u.tree.pos {
        let (r, x) = (p.1, 3 * p.0);
        let ks: &[String] = u
            .tree
            .kids
            .get(id)
            .map_or(&[] as &[String], |k| k.as_slice());
        undo_put(&mut cells, r, x, undo_glyph(u, id));
        if ks.is_empty() {
            continue;
        }
        undo_put(&mut cells, r, x + 1, '─');
        undo_put(&mut cells, r, x + 2, '─');
        if ks.len() < 2 {
            continue;
        }
        let later = &ks[1..];
        let lastr = later
            .iter()
            .map(|k| u.tree.pos.get(k).map_or(r, |p| p.1))
            .max()
            .unwrap_or(r);
        for rr in (r + 1)..lastr {
            undo_put(&mut cells, rr, x + 1, '│');
        }
        for k in later {
            let kr = u.tree.pos.get(k).map_or(r, |p| p.1);
            undo_put(&mut cells, kr, x + 1, if kr == lastr { '└' } else { '├' });
            undo_put(&mut cells, kr, x + 2, '─');
        }
    }
    cells
}

fn undo_tree_lines(u: &Undo, inner: usize, rows: usize) -> Vec<String> {
    let cells = undo_draw(u);
    let Some(cur) = u.cur.as_deref() else {
        return Vec::new();
    };
    let Some(p) = u.tree.pos.get(cur).copied() else {
        return Vec::new();
    };
    let total = 1 + 3 * u.tree.cols.saturating_sub(1);
    let x0 = if total <= inner {
        0
    } else {
        (3 * p.0).saturating_sub(inner / 2).min(total - inner)
    };
    let shown = rows.min(u.tree.rows);
    let r0 = p.1.saturating_sub(shown / 2).min(u.tree.rows - shown);
    (r0..r0 + shown)
        .map(|r| {
            (x0..x0 + inner)
                .map(|x| *cells.get(&(r, x)).unwrap_or(&' '))
                .collect::<String>()
        })
        .collect()
}

fn undo_rows(u: &Undo, width: usize, height: usize) -> Vec<String> {
    let Some(cur) = u.cur.as_deref() else {
        return Vec::new();
    };
    if !u.active || !u.tree.pos.contains_key(cur) {
        return Vec::new();
    }
    let inner = width.saturating_sub(4).max(8);
    let Some(node) = u.tree.nodes.get(cur) else {
        return Vec::new();
    };
    let idx = undo_index(cur, &u.tree.order).unwrap_or(0) + 1;
    let live = if u.home.as_deref() == Some(cur) {
        " live"
    } else {
        ""
    };
    let total = u.tree.order.len();
    let subject = node.subject.as_str();
    let title = undo_cut(
        &format!("undo {idx}/{total}{live}  {subject}"),
        width.saturating_sub(22).max(8),
    );
    let stamp = format!(
        "{}{}",
        if u.marked.is_some() { "marked  " } else { "" },
        undo_when(&node.time)
    );
    let top = edge_line("╭", "╮", &title, &stamp, width);
    let bottom = rule_line("╰", "╯", width);
    if !u.diff.is_empty() {
        let mut out = vec![top];
        out.extend(
            undo_first(8, &u.diff)
                .iter()
                .map(|l| body_line(&undo_cut(l, inner), width)),
        );
        out.push(bottom);
        return out;
    }
    let rows = u
        .tree
        .rows
        .min(5)
        .min(height.saturating_sub(12))
        .max(1);
    let tree = undo_tree_lines(u, inner, rows);
    let mut out = vec![top];
    out.extend(tree.iter().map(|l| body_line(l, width)));
    out.push(body_line(
        &undo_cut(
            "h t back forward   n s branch   a w e jump   arrows move",
            inner,
        ),
        width,
    ));
    out.push(body_line(
        &undo_cut(
            "m u d mark unmark diff  y copy  l live  enter keep  esc",
            inner,
        ),
        width,
    ));
    out.push(bottom);
    out
}

fn undo_text(u: &mut Undo, id: &str) -> String {
    if let Some(text) = u.tree.texts.get(id) {
        return text.clone();
    }
    let top = u.top.clone().unwrap_or_default();
    let rel = u.rel.clone().unwrap_or_default();
    let spec = format!("{id}:{rel}");
    let text = undo_git(&top, &["show", spec.as_str()]).unwrap_or_default();
    u.tree.texts.insert(id.to_string(), text.clone());
    text
}

fn undo_set_text(session: &mut Session, text: &str) {
    let current = session_text(session);
    let n = undo_blen(&current);
    if n > 0 {
        let count = n.to_string();
        ask(session, "delete-at", &[("at", "0"), ("count", count.as_str())]);
    }
    if !text.is_empty() {
        ask(session, "insert-at", &[("at", "0"), ("text", text)]);
    }
}

fn undo_go(u: &mut Undo, session: &mut Session, id: &str) {
    u.cur = Some(id.to_string());
    let text = undo_text(u, id);
    undo_set_text(session, &text);
    let point = the_point(session);
    move_to(session, point.min(undo_blen(&text)));
}

fn undo_read_cur(u: &Undo) -> Option<String> {
    let curf = u.curf.as_deref()?;
    if !Path::new(curf).exists() {
        return None;
    }
    let s = fs::read_to_string(curf).ok()?.trim().to_string();
    if u.tree.nodes.contains_key(&s) {
        Some(s)
    } else {
        None
    }
}

fn complete_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_default()
            .join(path)
    }
}

fn undo_start(u: &mut Undo, session: &mut Session) -> (bool, String) {
    let path = complete_path(&session_file(session));
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_string());
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(info) = undo_git(
        &dir,
        &[
            "rev-parse",
            "--absolute-git-dir",
            "--show-toplevel",
            "--show-prefix",
        ],
    ) else {
        return (true, "undo: this file is not in a git repository".to_string());
    };
    let ls: Vec<&str> = info.split('\n').collect();
    if ls.len() < 2 {
        return (true, "undo: this file is not in a git repository".to_string());
    }
    let gitdir = ls[0];
    let top = ls[1].to_string();
    let prefix = if ls.len() >= 3 { ls[2] } else { "" };
    let file = path.to_string_lossy().into_owned();
    u.file = Some(file.clone());
    u.top = Some(top.clone());
    u.rel = Some(format!("{prefix}{name}"));
    let curf = Path::new(gitdir).join(format!("run-undo-cur-{}", shadow_key(&path)));
    u.curf = Some(curf.to_string_lossy().into_owned());
    if session.unsaved {
        command("save", session, &[]);
    }
    shadow_commit_now(&path);
    let rel = u.rel.clone().unwrap_or_default();
    undo_load_tree(u, &top, &rel);
    if u.tree.order.is_empty() {
        shadow_commit_now(&path);
        undo_load_tree(u, &top, &rel);
    }
    if u.tree.order.is_empty() {
        return (true, "undo: no versions yet, save the file first".to_string());
    }
    u.orig_text = session_text(session);
    u.orig_point = the_point(session);
    undo_layout(u);
    let home = match undo_read_cur(u) {
        Some(id) => Some(id),
        None => undo_newest(u),
    };
    u.home = home;
    u.cur = u.home.clone();
    u.marked = None;
    u.diff.clear();
    if let Some((id, point)) = u.resume.get(&file).cloned() {
        if u.tree.nodes.contains_key(&id) {
            u.cur = Some(id.clone());
            let text = undo_text(u, &id);
            undo_set_text(session, &text);
            move_to(session, point.min(undo_blen(&text)));
        }
    }
    u.resume.remove(&file);
    u.active = true;
    set_layer(session, "undo");
    (true, "undo: h t move, k keep, escape back".to_string())
}

fn undo_back(u: &mut Undo, session: &mut Session) -> (bool, String) {
    let cur = u.cur.clone().unwrap_or_default();
    match undo_parent_of(u, &cur) {
        Some(p) => {
            u.tree.prefer.insert(p.clone(), cur);
            undo_go(u, session, &p);
            (true, "undo: back".to_string())
        }
        None => (true, "undo: this is the oldest version".to_string()),
    }
}

fn undo_forward(u: &mut Undo, session: &mut Session) -> (bool, String) {
    let cur = u.cur.clone().unwrap_or_default();
    match undo_next_of(u, &cur) {
        Some(n) => {
            undo_go(u, session, &n);
            (true, "undo: forward".to_string())
        }
        None => (true, "undo: this is the end of the branch".to_string()),
    }
}

fn undo_sibling(u: &mut Undo, session: &mut Session, step: isize) -> (bool, String) {
    let cur = u.cur.clone().unwrap_or_default();
    let p = undo_parent_of(u, &cur);
    let sibs = match &p {
        Some(p) => u.tree.kids.get(p).cloned().unwrap_or_default(),
        None => u.tree.roots.clone(),
    };
    let Some(i) = undo_index(&cur, &sibs) else {
        return (true, "undo: no branch there".to_string());
    };
    let j = i as isize + step;
    if j < 0 || j as usize >= sibs.len() {
        return (true, "undo: no branch there".to_string());
    }
    let target = sibs[j as usize].clone();
    if let Some(p) = &p {
        u.tree.prefer.insert(p.clone(), target.clone());
    }
    undo_go(u, session, &target);
    (true, "undo: other branch".to_string())
}

fn undo_up(u: &mut Undo, session: &mut Session) -> (bool, String) {
    undo_sibling(u, session, -1)
}

fn undo_down(u: &mut Undo, session: &mut Session) -> (bool, String) {
    undo_sibling(u, session, 1)
}

fn undo_branch_back(u: &mut Undo, session: &mut Session) -> (bool, String) {
    let mut id = match u.cur.clone() {
        Some(cur) => undo_parent_of(u, &cur),
        None => None,
    };
    while let Some(node) = id.take() {
        if u.tree.kids.get(&node).map_or(0, |k| k.len()) > 1 {
            undo_go(u, session, &node);
            return (true, "undo: branch point".to_string());
        }
        id = undo_parent_of(u, &node);
    }
    (true, "undo: no branch point before this".to_string())
}

fn undo_branch_forward(u: &mut Undo, session: &mut Session) -> (bool, String) {
    let mut id = match u.cur.clone() {
        Some(cur) => undo_next_of(u, &cur),
        None => None,
    };
    while let Some(node) = id.take() {
        if u.tree.kids.get(&node).map_or(0, |k| k.len()) > 1 {
            undo_go(u, session, &node);
            return (true, "undo: branch point".to_string());
        }
        id = undo_next_of(u, &node);
    }
    (true, "undo: no branch point ahead".to_string())
}

fn undo_tip(u: &mut Undo, session: &mut Session) -> (bool, String) {
    let mut id = u.cur.clone().unwrap_or_default();
    loop {
        match undo_next_of(u, &id) {
            Some(next) => id = next,
            None => {
                undo_go(u, session, &id);
                return (true, "undo: end of the branch".to_string());
            }
        }
    }
}

fn undo_mark(u: &mut Undo, _session: &mut Session) -> (bool, String) {
    u.marked = u.cur.clone();
    (true, "undo: marked".to_string())
}

fn undo_unmark(u: &mut Undo, _session: &mut Session) -> (bool, String) {
    u.marked = None;
    (true, "undo: unmarked".to_string())
}

fn undo_show_diff(u: &mut Undo, _session: &mut Session) -> (bool, String) {
    let base = match &u.marked {
        Some(marked) => Some(marked.clone()),
        None => match u.cur.clone() {
            Some(cur) => undo_parent_of(u, &cur),
            None => None,
        },
    };
    let Some(base) = base else {
        return (true, "undo: nothing to compare".to_string());
    };
    let cur = u.cur.clone().unwrap_or_default();
    if base == cur {
        return (true, "undo: nothing to compare".to_string());
    }
    let top = u.top.clone().unwrap_or_default();
    let rel = u.rel.clone().unwrap_or_default();
    let out = undo_git(
        &top,
        &[
            "diff",
            "--no-ext-diff",
            "-U1",
            base.as_str(),
            cur.as_str(),
            "--",
            rel.as_str(),
        ],
    )
    .unwrap_or_default();
    let lines: Vec<String> = out
        .split('\n')
        .filter(|l| {
            !l.is_empty()
                && !(l.starts_with("diff ")
                    || l.starts_with("index ")
                    || l.starts_with("--- ")
                    || l.starts_with("+++ "))
        })
        .map(|l| l.replace('\t', "    "))
        .collect();
    let empty = lines.is_empty();
    u.diff = lines;
    (
        true,
        if empty {
            "undo: no difference"
        } else {
            "undo: diff, any key closes it"
        }
        .to_string(),
    )
}

fn undo_restore(u: &mut Undo, session: &mut Session) {
    if session_text(session) != u.orig_text {
        undo_set_text(session, &u.orig_text);
    }
    move_to(session, u.orig_point.min(undo_blen(&u.orig_text)));
    session.unsaved = false;
}

fn undo_live(u: &mut Undo, session: &mut Session) -> (bool, String) {
    let point = the_point(session);
    let file = u.file.clone().unwrap_or_default();
    let cur = u.cur.clone().unwrap_or_default();
    u.resume.insert(file, (cur, point));
    undo_restore(u, session);
    u.active = false;
    command("write-mode", session, &[]);
    (
        true,
        "undo: live file, escape saves, space u comes back to the same node and point".to_string(),
    )
}

fn undo_keep(u: &mut Undo, session: &mut Session) -> (bool, String) {
    if let (Some(curf), Some(cur)) = (u.curf.clone(), u.cur.clone()) {
        let _ = fs::write(curf, format!("{cur}\n"));
    }
    command("save", session, &[]);
    u.active = false;
    if let Some(file) = u.file.clone() {
        u.resume.remove(&file);
    }
    command("visual-mode", session, &[]);
    (true, "undo: version kept".to_string())
}

fn undo_cancel(u: &mut Undo, session: &mut Session) -> (bool, String) {
    undo_restore(u, session);
    u.active = false;
    if let Some(file) = u.file.clone() {
        u.resume.remove(&file);
    }
    command("visual-mode", session, &[]);
    (true, "undo: rolled back".to_string())
}

fn undo_index(id: &str, list: &[String]) -> Option<usize> {
    list.iter().position(|item| item.as_str() == id)
}

fn undo_first(n: usize, list: &[String]) -> &[String] {
    &list[..n.min(list.len())]
}

fn undo_reg(u: &mut Undo, name: &str, run: Handler, open_needed: bool) {
    u.table.insert(
        name.to_string(),
        UndoCommand { run, open_needed },
    );
}

/// Run a command registered by this mode.
pub fn undo_run(
    u: &mut Undo,
    session: &mut Session,
    name: &str,
    _words: &[String],
) -> (bool, String) {
    let found = u.table.get(name).map(|c| (c.run, c.open_needed));
    let Some((run, open_needed)) = found else {
        return (true, format!("undo: no command {name}"));
    };
    if open_needed && !u.active {
        return (true, "undo: not open".to_string());
    }
    u.diff.clear();
    run(u, session)
}

/// Register the undo commands and the bar rows hook.
pub fn init(u: &mut Undo) {
    undo_reg(u, "undo-mode", undo_start, false);
    undo_reg(u, "undo-back", undo_back, true);
    undo_reg(u, "undo-forward", undo_forward, true);
    undo_reg(u, "undo-up", undo_up, true);
    undo_reg(u, "undo-down", undo_down, true);
    undo_reg(u, "undo-branch-back", undo_branch_back, true);
    undo_reg(u, "undo-branch-forward", undo_branch_forward, true);
    undo_reg(u, "undo-tip", undo_tip, true);
    undo_reg(u, "undo-mark", undo_mark, true);
    undo_reg(u, "undo-unmark", undo_unmark, true);
    undo_reg(u, "undo-diff", undo_show_diff, true);
    undo_reg(u, "undo-live", undo_live, true);
    undo_reg(u, "undo-keep", undo_keep, true);
    undo_reg(u, "undo-cancel", undo_cancel, true);
    u.rows_hook = Some(undo_rows);
}

// ---- the editor session ----------------------------------------------------

/// Run a named editor command on the session.
fn command(name: &str, session: &mut Session, _args: &[String]) {
    match name {
        "save" => {
            if let Some(dir) = session.file.parent() {
                if !dir.as_os_str().is_empty() {
                    let _ = fs::create_dir_all(dir);
                }
            }
            let _ = fs::write(&session.file, &session.text);
            session.unsaved = false;
        }
        "write-mode" => session.layer = "write".to_string(),
        "visual-mode" => session.layer = "visual".to_string(),
        _ => {}
    }
}

/// Send an editing command with named arguments to the session.
fn ask(session: &mut Session, command: &str, args: &[(&str, &str)]) {
    let arg = |name: &str| {
        args.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, value)| *value)
    };
    match command {
        "delete-at" => {
            let at = arg("at").and_then(|v| v.parse().ok()).unwrap_or(0);
            let count = arg("count").and_then(|v| v.parse().ok()).unwrap_or(0);
            delete_range(session, at, count);
        }
        "insert-at" => {
            let at = arg("at").and_then(|v| v.parse().ok()).unwrap_or(0);
            insert_text(session, at, arg("text").unwrap_or(""));
        }
        _ => {}
    }
}

/// The largest char boundary of `text` at or below `index`.
fn clamp_index(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn delete_range(session: &mut Session, at: usize, count: usize) {
    let at = clamp_index(&session.text, at);
    let end = clamp_index(&session.text, at.saturating_add(count));
    session.text.replace_range(at..end, "");
    session.point = clamp_index(&session.text, session.point);
}

fn insert_text(session: &mut Session, at: usize, text: &str) {
    let at = clamp_index(&session.text, at);
    session.text.insert_str(at, text);
    session.point = clamp_index(&session.text, session.point);
}

fn session_text(session: &Session) -> String {
    session.text.clone()
}

fn session_file(session: &Session) -> PathBuf {
    session.file.clone()
}

fn the_point(session: &Session) -> usize {
    session.point
}

fn move_to(session: &mut Session, point: usize) {
    session.point = clamp_index(&session.text, point);
}

fn set_layer(session: &mut Session, layer: &str) {
    session.layer = layer.to_string();
}

// ---- git -------------------------------------------------------------------

/// Run git in `dir` with `args` and extra environment variables, returning its
/// trimmed standard output when it succeeds.
fn run_git(dir: &Path, args: &[&str], envs: &[(&str, String)]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir);
    cmd.args(args);
    for (key, value) in envs {
        cmd.env(*key, value.as_str());
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    while text.ends_with('\n') || text.ends_with('\r') {
        text.pop();
    }
    Some(text)
}

/// Run git in `repo` with `args`.
fn undo_git(repo: &str, args: &[&str]) -> Option<String> {
    run_git(Path::new(repo), args, &[])
}

/// A stable name for the shadow history of `file`: FNV-1a of its full path.
fn shadow_key(file: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in file.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Commit the current content of `file` to its shadow ref, so the version is
/// part of the file's history even before it is saved.
fn shadow_commit_now(file: &Path) {
    let file = complete_path(file);
    let file_s = file.to_string_lossy().into_owned();
    let dir = file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir_s = dir.to_string_lossy().into_owned();
    let Some(gitdir) = undo_git(&dir_s, &["rev-parse", "--absolute-git-dir"]) else {
        return;
    };
    let Some(prefix) = undo_git(&dir_s, &["rev-parse", "--show-prefix"]) else {
        return;
    };
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let rel = format!("{prefix}{name}");
    let key = shadow_key(&file);
    let refname = format!("refs/undo/{key}");
    let index = Path::new(&gitdir)
        .join(format!("undo-index-{key}"))
        .to_string_lossy()
        .into_owned();
    let envs = [("GIT_INDEX_FILE", index)];
    let Some(blob) = run_git(&dir, &["hash-object", "-w", file_s.as_str()], &[]) else {
        return;
    };
    let parent = run_git(
        &dir,
        &["rev-parse", "--verify", "--quiet", refname.as_str()],
        &[],
    );
    let seeded = match parent.as_deref() {
        Some(p) => run_git(&dir, &["read-tree", p], &envs).is_some(),
        None => run_git(&dir, &["read-tree", "--empty"], &envs).is_some(),
    };
    if !seeded {
        return;
    }
    let cache = format!("100644,{blob},{rel}");
    if run_git(
        &dir,
        &["update-index", "--add", "--replace", "--cacheinfo", cache.as_str()],
        &envs,
    )
    .is_none()
    {
        return;
    }
    let Some(tree) = run_git(&dir, &["write-tree"], &envs) else {
        return;
    };
    let mut commit_args = vec![
        "commit-tree".to_string(),
        tree,
        "-m".to_string(),
        format!("save {rel}"),
    ];
    if let Some(p) = &parent {
        commit_args.push("-p".to_string());
        commit_args.push(p.clone());
    }
    let commit_refs: Vec<&str> = commit_args.iter().map(String::as_str).collect();
    let identity = [
        ("GIT_AUTHOR_NAME", "undo".to_string()),
        ("GIT_AUTHOR_EMAIL", "undo@localhost".to_string()),
        ("GIT_COMMITTER_NAME", "undo".to_string()),
        ("GIT_COMMITTER_EMAIL", "undo@localhost".to_string()),
    ];
    let Some(commit) = run_git(&dir, &commit_refs, &identity) else {
        return;
    };
    let _ = run_git(&dir, &["update-ref", refname.as_str(), commit.as_str()], &[]);
}

// ---- the version tree ------------------------------------------------------

/// Load the versions of `rel` in the repository at `top` into the tree.
fn undo_load_tree(u: &mut Undo, top: &str, rel: &str) {
    let mut tree = Tree::default();
    let Some(log) = undo_git(
        top,
        &[
            "log",
            "--all",
            "--format=%H%x1f%P%x1f%ct%x1f%s",
            "--",
            rel,
        ],
    ) else {
        u.tree = tree;
        return;
    };
    let mut entries: Vec<(String, Vec<String>, String, String)> = Vec::new();
    for line in log.lines() {
        let mut parts = line.split('\u{1f}');
        let id = parts.next().unwrap_or("").trim().to_string();
        if id.is_empty() {
            continue;
        }
        let parents = parts
            .next()
            .unwrap_or("")
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let time = parts.next().unwrap_or("").to_string();
        let subject = parts.next().unwrap_or("").to_string();
        entries.push((id, parents, time, subject));
    }
    entries.reverse();
    for (id, _, time, subject) in &entries {
        tree.nodes.insert(
            id.clone(),
            Node {
                subject: subject.clone(),
                time: time.clone(),
            },
        );
        tree.order.push(id.clone());
    }
    for (id, parents, _, _) in &entries {
        match parents.iter().find(|p| tree.nodes.contains_key(*p)) {
            Some(p) => {
                tree.parent.insert(id.clone(), p.clone());
                tree.kids.entry(p.clone()).or_default().push(id.clone());
            }
            None => tree.roots.push(id.clone()),
        }
    }
    u.tree = tree;
}

/// The most recent version in the tree.
fn undo_newest(u: &Undo) -> Option<String> {
    u.tree
        .order
        .iter()
        .cloned()
        .max_by_key(|id| {
            u.tree
                .nodes
                .get(id)
                .and_then(|n| n.time.trim().parse::<i64>().ok())
                .unwrap_or(0)
        })
}

/// The parent of a version.
fn undo_parent_of(u: &Undo, id: &str) -> Option<String> {
    u.tree.parent.get(id).cloned()
}

/// The child of a version to follow: the preferred one, else the first.
fn undo_next_of(u: &Undo, id: &str) -> Option<String> {
    let kids = u.tree.kids.get(id)?;
    if kids.is_empty() {
        return None;
    }
    if let Some(preferred) = u.tree.prefer.get(id) {
        if kids.iter().any(|k| k == preferred) {
            return Some(preferred.clone());
        }
    }
    Some(kids[0].clone())
}

/// Place every version in the tree: column by depth, row in preorder.
fn undo_layout(u: &mut Undo) {
    let mut pos: HashMap<String, (usize, usize)> = HashMap::new();
    let mut cols = 0;
    let mut row = 0;
    let mut stack: Vec<(String, usize)> = u
        .tree
        .roots
        .iter()
        .rev()
        .map(|id| (id.clone(), 0))
        .collect();
    while let Some((id, col)) = stack.pop() {
        if pos.contains_key(&id) {
            continue;
        }
        pos.insert(id.clone(), (col, row));
        row += 1;
        cols = cols.max(col + 1);
        if let Some(kids) = u.tree.kids.get(&id) {
            for kid in kids.iter().rev() {
                stack.push((kid.clone(), col + 1));
            }
        }
    }
    for id in &u.tree.order {
        if !pos.contains_key(id) {
            pos.insert(id.clone(), (0, row));
            row += 1;
            cols = cols.max(1);
        }
    }
    u.tree.cols = cols.max(1);
    u.tree.rows = row.max(1);
    u.tree.pos = pos;
}

// ---- text ------------------------------------------------------------------

/// The length of `text` as a buffer offset, in bytes.
fn undo_blen(text: &str) -> usize {
    text.len()
}

/// `text` shortened to `width` characters, with an ellipsis when cut.
fn undo_cut(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width - 1).collect();
    out.push('…');
    out
}

/// A commit time as an age: just now, minutes, hours or days.
fn undo_when(time: &str) -> String {
    let Ok(stamp) = time.trim().parse::<i64>() else {
        return time.to_string();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(stamp);
    let secs = now.saturating_sub(stamp).max(0);
    if secs < 60 {
        "just now".to_string()
    } else if secs < 3_600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3_600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

// ---- boxes -----------------------------------------------------------------

/// The top edge of a box, with a title on the left and a stamp on the right.
fn edge_line(left: &str, right: &str, title: &str, stamp: &str, width: usize) -> String {
    if width < 2 {
        return String::new();
    }
    let inner = width - 2;
    if inner < 3 {
        let dashes = "─".repeat(inner);
        return format!("{left}{dashes}{right}");
    }
    let mut stamp_part = if stamp.is_empty() {
        String::new()
    } else {
        format!("{stamp} ─")
    };
    if 3 + stamp_part.chars().count() > inner {
        stamp_part.clear();
    }
    let stamp_w = stamp_part.chars().count();
    let title = undo_cut(title, inner.saturating_sub(3 + stamp_w));
    let title_w = title.chars().count();
    let fill = inner.saturating_sub(3 + title_w + stamp_w);
    let fill = "─".repeat(fill);
    format!("{left}─ {title} {fill}{stamp_part}{right}")
}

/// The bottom edge of a box.
fn rule_line(left: &str, right: &str, width: usize) -> String {
    if width < 2 {
        return String::new();
    }
    let dashes = "─".repeat(width - 2);
    format!("{left}{dashes}{right}")
}

/// One body row of a box, padded or cut to the box width.
fn body_line(text: &str, width: usize) -> String {
    if width < 2 {
        return String::new();
    }
    let inner = width - 2;
    let text: String = text.chars().take(inner).collect();
    let pad = inner.saturating_sub(text.chars().count());
    let pad = " ".repeat(pad);
    format!("│{text}{pad}│")
}
