//! Undo mode: browse the git-backed tree of versions of the current file.
//!
//! Port of `undo.rkt`. The editor is still Racket, so the services this mode
//! calls into are declared at the bottom as stubs.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

// stays in Racket: the editor session is a Racket struct owned by commands-shared.rkt
pub struct Session;

/// One version in the tree.
// stays in Racket: a node is a Racket struct defined in undo-tree.rkt
#[derive(Default, Clone)]
pub struct Node {
    pub subject: String,
    pub time: String,
}

/// The version tree undo-tree.rkt keeps for the current file.
#[derive(Default)]
pub struct Tree {
    /// node id -> (column, row)
    pub pos: HashMap<String, (usize, usize)>,
    /// node id -> child ids, oldest first
    pub kids: HashMap<String, Vec<String>>,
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

/// The state of undo mode; each field mirrors a global in undo.rkt.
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
    // stays in Racket: `undo-table` is a box holding the bar's command table (bar.rkt)
    pub table: RefCell<HashMap<String, UndoCommand>>,
    // stays in Racket: `undo-rows-hook` is a box holding a procedure (bar.rkt)
    pub rows_hook: Cell<Option<fn(&Undo, usize, usize) -> Vec<String>>>,
    // stays in Racket: `unsaved` is a box shared with the editor (commands-shared.rkt)
    pub unsaved: Cell<bool>,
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
            .map(|k| k.as_slice())
            .unwrap_or(&[] as &[String]);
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
    let cur = u.cur.as_deref().expect("undo-cur is a node");
    let p = *u.tree.pos.get(cur).expect("undo-cur has a position");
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
    let node = &u.tree.nodes[cur];
    let idx = undo_index(cur, &u.tree.order).unwrap_or(0) + 1;
    let live = if u.home.as_deref() == Some(cur) { " live" } else { "" };
    let title = undo_cut(
        &format!("undo {}/{} {}  {}", idx, u.tree.order.len(), live, node.subject),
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
    let gitdir = ls[0];
    let top = ls.get(1).copied().unwrap_or("").to_string();
    let prefix = if ls.len() >= 3 { ls[2] } else { "" };
    let file = path.to_string_lossy().into_owned();
    u.file = Some(file.clone());
    u.top = Some(top.clone());
    u.rel = Some(format!("{prefix}{name}"));
    let curf = Path::new(gitdir).join(format!("run-undo-cur-{}", shadow_key(&path)));
    u.curf = Some(curf.to_string_lossy().into_owned());
    if u.unsaved.get() {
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
    let home = undo_read_cur(u).or_else(|| undo_newest(u));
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
    let mut id = u.cur.clone().and_then(|cur| undo_parent_of(u, &cur));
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
    let mut id = u.cur.clone().and_then(|cur| undo_next_of(u, &cur));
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
    let base = u
        .marked
        .clone()
        .or_else(|| u.cur.clone().and_then(|cur| undo_parent_of(u, &cur)));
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
    u.unsaved.set(false);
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

// undo-index from undo-tree.rkt: the position of id in list.
fn undo_index(id: &str, list: &[String]) -> Option<usize> {
    list.iter().position(|item| item.as_str() == id)
}

// undo-first from undo-tree.rkt: at most n elements of list.
fn undo_first(n: usize, list: &[String]) -> &[String] {
    &list[..n.min(list.len())]
}

fn undo_reg(u: &mut Undo, name: &str, run: Handler, open_needed: bool) {
    u.table.borrow_mut().insert(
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
    let found = {
        let table = u.table.borrow();
        table.get(name).map(|c| (c.run, c.open_needed))
    };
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
    u.rows_hook.set(Some(undo_rows));
}

// ---- services that stay in Racket -------------------------------------------

// stays in Racket: editor commands are Racket procedures (commands-shared.rkt)
fn command(_name: &str, _session: &mut Session, _args: &[String]) {
    todo!()
}

// stays in Racket: ask sends a command to the editor session (commands-shared.rkt)
fn ask(_session: &mut Session, _command: &str, _args: &[(&str, &str)]) {
    todo!()
}

// stays in Racket: the session owns the buffer text (commands-shared.rkt)
fn session_text(_session: &Session) -> String {
    todo!()
}

// stays in Racket: the session owns its file path (commands-shared.rkt)
fn session_file(_session: &Session) -> PathBuf {
    todo!()
}

// stays in Racket: the point lives in the editor session (commands-shared.rkt)
fn the_point(_session: &Session) -> usize {
    todo!()
}

// stays in Racket: moving the point happens in the editor session (commands-shared.rkt)
fn move_to(_session: &mut Session, _point: usize) {
    todo!()
}

// stays in Racket: layers belong to the editor (commands-shared.rkt)
fn set_layer(_session: &mut Session, _layer: &str) {
    todo!()
}

// stays in Racket: git runs as a subprocess (undo-git.rkt)
fn undo_git(_repo: &str, _args: &[&str]) -> Option<String> {
    todo!()
}

// stays in Racket: git-backed shadows are managed by shadow.rkt
fn shadow_key(_file: &Path) -> String {
    todo!()
}

// stays in Racket: git-backed shadows are managed by shadow.rkt
fn shadow_commit_now(_file: &Path) {
    todo!()
}

// stays in Racket: the version tree is built by undo-tree.rkt
fn undo_load_tree(_u: &mut Undo, _top: &str, _rel: &str) {
    todo!()
}

// stays in Racket: the version tree is built by undo-tree.rkt
fn undo_newest(_u: &Undo) -> Option<String> {
    todo!()
}

// stays in Racket: the version tree is built by undo-tree.rkt
fn undo_parent_of(_u: &Undo, _id: &str) -> Option<String> {
    todo!()
}

// stays in Racket: the version tree is built by undo-tree.rkt
fn undo_next_of(_u: &Undo, _id: &str) -> Option<String> {
    todo!()
}

// stays in Racket: layout is shared with the bar (undo-tree.rkt)
fn undo_layout(_u: &mut Undo) {
    todo!()
}

// stays in Racket: text measurement is undo-tree.rkt's
fn undo_blen(_text: &str) -> usize {
    todo!()
}

// stays in Racket: truncation with an ellipsis is undo-tree.rkt's
fn undo_cut(_text: &str, _width: usize) -> String {
    todo!()
}

// stays in Racket: time formatting is undo-tree.rkt's
fn undo_when(_time: &str) -> String {
    todo!()
}

// stays in Racket: box drawing comes from box-shared.rkt
fn edge_line(_left: &str, _right: &str, _title: &str, _stamp: &str, _width: usize) -> String {
    todo!()
}

// stays in Racket: box drawing comes from box-shared.rkt
fn rule_line(_left: &str, _right: &str, _width: usize) -> String {
    todo!()
}

// stays in Racket: box drawing comes from box-shared.rkt
fn body_line(_text: &str, _width: usize) -> String {
    todo!()
}
