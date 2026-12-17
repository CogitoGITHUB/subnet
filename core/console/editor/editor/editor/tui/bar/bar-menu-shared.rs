// Translation of bar-menu-shared.rkt: shared menu drawing for the bar menu.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

// ---- Runtime objects: keymap, layers, labels and the kind filter ----
//
// `sequence-of` and `keys-of` are plain functions over a keymap, `editor-layers`
// and `mode-label` are static slices, and `kind-filter` is a mutable box. Here
// they are std values: a keymap behind a `OnceLock`, static slices for the
// layers and labels, and a `Mutex` for the box.

/// One key binding: its key sequence and the command it runs.
pub type Binding = (&'static str, &'static str);

/// Split a key sequence into its keys, the inverse of [`kseq`].
pub fn sequence_of(keys: &str) -> Vec<String> {
    keys.split_whitespace().map(str::to_string).collect()
}

/// The mode key sequences: the binding that enters each editor layer.
const MODE_BINDINGS: &[(&str, &str)] = &[
    ("w", "write-mode"),
    ("v", "visual-mode"),
    ("u", "undo-mode"),
    ("p", "pin-mode"),
    ("c", "cursor-mode"),
    ("f", "float-mode"),
    ("tm", "tab-move-mode"),
    ("pm", "project-move-mode"),
    ("wm", "workspace-move-mode"),
    ("bl", "bar-level-mode"),
    ("tl", "tab-level-mode"),
];

/// Layers the editor can switch between, in menu order.
static EDITOR_LAYERS: &[&str] = &[
    "write",
    "visual",
    "undo",
    "pin",
    "cursor",
    "float",
    "tab-move",
    "project-move",
    "workspace-move",
    "bar-level",
    "tab-level",
];

/// A layer's bindings, owned for the life of the process.
type Keymap = BTreeMap<String, &'static [Binding]>;

fn leak(bindings: Vec<Binding>) -> &'static [Binding] {
    Box::leak(bindings.into_boxed_slice())
}

/// The default keymap: the mode entries plus the block-kind picker.
fn seeded_keymap() -> Keymap {
    let mut map = Keymap::new();

    let mut visual: Vec<Binding> = MODE_BINDINGS.to_vec();
    for &(cmd, group, _) in MENU_GROUPS {
        if group == "kind" {
            visual.push((cmd.trim_start_matches("kind-"), cmd));
        }
    }
    map.insert("visual".to_string(), leak(visual));

    for &(key, cmd) in MODE_BINDINGS {
        let layer = cmd.strip_suffix("-mode").unwrap_or(cmd);
        map.insert(layer.to_string(), leak(vec![(key, cmd)]));
    }

    map
}

fn keymap() -> &'static Mutex<Keymap> {
    static KEYMAP: OnceLock<Mutex<Keymap>> = OnceLock::new();
    KEYMAP.get_or_init(|| Mutex::new(seeded_keymap()))
}

/// The bindings active in a layer.
pub fn keys_of(layer: &str) -> &'static [Binding] {
    match keymap().lock().expect("keymap lock").get(layer) {
        Some(bindings) => *bindings,
        None => &[],
    }
}

/// Install (or replace) a layer's bindings at runtime.
pub fn register_keys(layer: &str, bindings: Vec<Binding>) -> &'static [Binding] {
    let leaked = leak(bindings);
    keymap()
        .lock()
        .expect("keymap lock")
        .insert(layer.to_string(), leaked);
    leaked
}

/// Every layer the editor can switch to.
pub fn editor_layers() -> &'static [&'static str] {
    EDITOR_LAYERS
}

/// The display name of a layer.
pub fn mode_label(layer: &str) -> &'static str {
    match layer {
        "write" => "write",
        "visual" => "visual",
        "undo" => "undo",
        "pin" => "pin",
        "cursor" => "cursor",
        "float" => "float",
        "tab-move" => "move tabs",
        "project-move" => "move projects",
        "workspace-move" => "move workspaces",
        "bar-level" => "bar level",
        "tab-level" => "tab level",
        _ => "mode",
    }
}

/// The current block-kind filter, the port of Racket's `kind-filter` box.
static KIND_FILTER: Mutex<&'static str> = Mutex::new("any");

/// The value of the block-kind filter.
pub fn kind_filter() -> &'static str {
    *KIND_FILTER.lock().expect("kind filter lock")
}

/// Set the block-kind filter.
pub fn set_kind_filter(value: &'static str) {
    *KIND_FILTER.lock().expect("kind filter lock") = value;
}

// ---- Functions ----

pub fn kname(s: &str) -> String {
    if s == "space" {
        "SPC".to_string()
    } else {
        s.to_string()
    }
}

pub fn kseq(s: &str) -> String {
    sequence_of(s)
        .iter()
        .map(|k| kname(k))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn cell_pad(s: &str, n: usize) -> String {
    let len = s.chars().count();
    let mut out = String::from(s);
    if n > len {
        out.push_str(&" ".repeat(n - len));
    }
    out
}

pub fn grid(title: &str, headers: &[String], rows: &[Vec<String>]) -> Vec<String> {
    let n = headers.len();
    let mut base = Vec::with_capacity(n);
    for i in 0..n {
        let mut m = headers[i].chars().count();
        for r in rows {
            m = m.max(r[i].chars().count());
        }
        base.push(m);
    }

    let head = format!("╭─┤ {} ├", title);
    let raw_total = base.iter().map(|w| *w + 2).sum::<usize>() + n + 1;
    let extra = (head.chars().count() + 1).saturating_sub(raw_total);
    let mut ws: Vec<usize> = base[..n - 1].to_vec();
    ws.push(base[n - 1] + extra);
    let total = ws.iter().map(|w| *w + 2).sum::<usize>() + n + 1;

    let line = |l: &str, m: &str, r: &str| -> String {
        let mid = ws
            .iter()
            .map(|w| "─".repeat(w + 2))
            .collect::<Vec<_>>()
            .join(m);
        format!("{}{}{}", l, mid, r)
    };
    let row = |cells: &[String]| -> String {
        let inner = cells
            .iter()
            .zip(ws.iter())
            .map(|(c, w)| format!(" {} ", cell_pad(c, *w)))
            .collect::<Vec<_>>()
            .join("│");
        format!("│{}│", inner)
    };

    let top = format!(
        "{}{}╮",
        head,
        "─".repeat(total.saturating_sub(head.chars().count() + 1))
    );
    let mut out = vec![top, row(headers), line("├", "┼", "┤")];
    out.extend(rows.iter().map(|r| row(r)));
    out.push(line("╰", "┴", "╯"));
    out
}

pub fn enter_key(layer: &str) -> String {
    let suffix = format!("{}-mode", layer);
    keys_of("visual")
        .iter()
        .find(|b| b.1.ends_with(&suffix))
        .map(|b| kseq(b.0))
        .unwrap_or_else(|| "-".to_string())
}

pub fn menu_text(layer: &str, pending: &[String], width: usize) -> String {
    let following: Vec<(String, &str)> = keys_of(layer)
        .iter()
        .filter_map(|b| {
            let s = sequence_of(b.0);
            if s.len() > pending.len() && s[..pending.len()] == pending[..] {
                Some((
                    s[pending.len()..]
                        .iter()
                        .map(|k| kname(k))
                        .collect::<Vec<_>>()
                        .join(" "),
                    b.1,
                ))
            } else {
                None
            }
        })
        .collect();

    let reachable: Vec<&str> = editor_layers()
        .iter()
        .copied()
        .filter(|l| enter_key(l) != "-")
        .collect();
    let switch_to: Vec<&str> = reachable.iter().copied().filter(|l| *l != layer).collect();
    let (mode_headers, mode_rows) = menu_mode_rows(&switch_to, width);

    let shown: Vec<&(String, &str)> = following
        .iter()
        .filter(|p| !menu_mode_key(p.1, &reachable))
        .collect();

    let key_width = shown
        .iter()
        .map(|p| p.0.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);

    let mut names: Vec<&str> = Vec::new();
    for p in &shown {
        let g = menu_group_of(p.1);
        if !names.contains(&g) {
            names.push(g);
        }
    }
    names.sort_by_key(|g| menu_group_rank(g));

    let mut group_boxes: Vec<String> = Vec::new();
    for g in &names {
        let cells: Vec<String> = shown
            .iter()
            .filter(|p| menu_group_of(p.1) == *g)
            .map(|p| format!("{} > {}", cell_pad(&p.0, key_width), menu_label_of(p.1)))
            .collect();
        group_boxes.extend(menu_box(
            g,
            &menu_cells(&cells, width.saturating_sub(8)),
            width.saturating_sub(4),
        ));
    }

    let pick_cells: Vec<String> = keys_of("visual")
        .iter()
        .filter(|b| b.1.starts_with("kind-") && !b.0.contains(' '))
        .map(|b| format!("{} > {}", b.0, menu_label_of(b.1)))
        .collect();
    let pick_boxes: Vec<String> = if layer == "visual" {
        menu_box(
            "pick · h t move between",
            &menu_cells(&pick_cells, width.saturating_sub(8)),
            width.saturating_sub(4),
        )
    } else {
        Vec::new()
    };

    let after = if pending.is_empty() {
        "keys".to_string()
    } else {
        format!(
            "keys after {}",
            pending
                .iter()
                .map(|k| kname(k))
                .collect::<Vec<_>>()
                .join(" ")
        )
    };

    let mut out = menu_table("modes · switch to", &mode_headers, &mode_rows, width);
    let mut boxes = pick_boxes;
    boxes.extend(group_boxes);
    out.extend(menu_box(
        &format!("{} [{}] · {}", mode_label(layer), kind_filter(), after),
        &boxes,
        width,
    ));
    out.join("\n")
}

// ---- Menu groups ----

pub const MENU_GROUPS: &[(&str, &str, &str)] = &[
    ("save", "file", "save"),
    ("quit", "file", "quit"),
    ("send", "file", "send"),
    ("check", "file", "check"),
    ("undo-mode", "view", "undo tree"),
    ("level-up", "page", "more rows"),
    ("next-block", "blocks", "next"),
    ("block-end", "blocks", "block end"),
    ("blocks", "blocks", "list"),
    ("focus-toggle", "view", "focus"),
    ("explorer", "view", "explorer"),
    ("block-up", "move", "block up"),
    ("view-up", "move", "view up"),
    ("view-down", "move", "view down"),
    ("view-page-up", "move", "page up"),
    ("view-page-down", "move", "page down"),
    ("pin-mode", "view", "pin-mode"),
    ("pin-add", "view", "pin-add"),
    ("pin-delete", "view", "pin-delete"),
    ("pin-next", "view", "pin-next"),
    ("pin-prev", "view", "pin-prev"),
    ("pin-top", "view", "pin-top"),
    ("pin-bottom", "view", "pin-bottom"),
    ("pin-hide", "view", "pin-hide"),
    ("pin-keep", "view", "pin-keep"),
    ("pin-earlier", "view", "pin-earlier"),
    ("pin-later", "view", "pin-later"),
    ("block-down", "move", "block down"),
    ("move-left", "move", "left"),
    ("move-right", "move", "right"),
    ("move-up", "move", "up"),
    ("move-down", "move", "down"),
    ("block-move-up", "move", "move block up"),
    ("block-move-down", "move", "move block down"),
    ("block-edit", "edit", "edit raw"),
    ("block-text", "edit", "edit text"),
    ("delete", "edit", "backspace"),
    ("kind-any", "kind", "any block"),
    ("kind-paragraph", "kind", "paragraph"),
    ("kind-section", "kind", "chapter"),
    ("kind-code", "kind", "code"),
    ("kind-comment", "kind", "comment"),
    ("kind-title", "kind", "title"),
    ("kind-todo", "todo", "any todo"),
    ("kind-todo-open", "todo", "open todo"),
    ("kind-todo-done", "todo", "done todo"),
    ("tab-move-mode", "move", "move tabs"),
    ("tab-move-back", "leave", "back to tab"),
    ("tab-rename", "go", "rename tab"),
    ("project-move-mode", "move", "move projects"),
    ("project-move-back", "leave", "back to project"),
    ("workspace-move-mode", "move", "move workspaces"),
    ("workspace-move-back", "leave", "back to workspace"),
    ("tab-prev", "go", "tab before"),
    ("tab-next", "go", "tab after"),
    ("tab-open", "go", "open next page"),
    ("tab-close", "go", "close tab"),
    ("bar-place-next", "place", "next place"),
    ("bar-bottom", "place", "bottom"),
    ("bar-top", "place", "top"),
    ("bar-left", "place", "left"),
    ("bar-right", "place", "right"),
    ("bar-sides", "place", "sides"),
    ("tab-place-next", "place", "other place"),
    ("tab-top", "place", "top"),
    ("tab-bottom", "place", "bottom"),
    ("tab-join", "place", "share edge"),
    ("bar-style", "style", "docked or floating"),
    ("bar-hide", "style", "hide or show"),
    ("tab-hide", "style", "hide or show"),
    ("bar-less", "level", "hide one part"),
    ("bar-more", "level", "show one part"),
    ("tab-less", "level", "hide one level"),
    ("tab-more", "level", "show one level"),
    ("bar-level-mode", "level", "level adjuster"),
    ("tab-level-mode", "level", "level adjuster"),
    ("cursor-mode", "view", "cursors"),
    ("cur-leave", "cursor", "back"),
    ("cur-below", "cursor", "line below"),
    ("cur-above", "cursor", "line above"),
    ("cur-next-block", "cursor", "next block"),
    ("cur-prev-block", "cursor", "block before"),
    ("cur-next-match", "cursor", "next match"),
    ("cur-all-matches", "cursor", "all matches"),
    ("cur-drop", "cursor", "drop last"),
    ("cur-clear", "cursor", "clear"),
    ("sel-left", "select", "left"),
    ("sel-right", "select", "right"),
    ("sel-up", "select", "up"),
    ("sel-down", "select", "down"),
    ("sel-word", "select", "word"),
    ("sel-word-back", "select", "word back"),
    ("sel-block-forward", "select", "block after"),
    ("sel-block-back", "select", "block before"),
    ("sel-next-match", "select", "next match"),
    ("sel-all-matches", "select", "all matches"),
    ("sel-drop", "select", "drop last"),
    ("sel-cancel", "select", "drop selection"),
    ("copy", "edit", "copy"),
    ("cut", "edit", "cut"),
    ("paste", "edit", "paste"),
    ("undo-back", "undo", "back"),
    ("undo-forward", "undo", "forward"),
    ("undo-up", "undo", "branch above"),
    ("undo-down", "undo", "branch below"),
    ("undo-branch-back", "undo", "last branch point"),
    ("undo-branch-forward", "undo", "next branch point"),
    ("undo-tip", "undo", "branch end"),
    ("undo-mark", "undo", "mark"),
    ("undo-unmark", "undo", "unmark"),
    ("undo-diff", "undo", "diff"),
    ("undo-live", "undo", "live file"),
    ("undo-keep", "undo", "keep"),
    ("undo-cancel", "undo", "roll back"),
    ("float-todo", "float", "to-do"),
    ("float-journal", "float", "journal"),
    ("float-notes", "float", "notes"),
    ("float-back", "float", "back"),
    ("float-capture", "float", "capture line"),
    ("float-size", "float", "size"),
    ("float-grow", "float", "grow"),
    ("float-shrink", "float", "shrink"),
    ("float-mode", "float", "float layer"),
    ("pane-focus-left", "focus", "left"),
    ("pane-focus-right", "focus", "right"),
    ("pane-focus-up", "focus", "up"),
    ("pane-focus-down", "focus", "down"),
    ("pane-split-right", "split", "right"),
    ("pane-split-down", "split", "down"),
    ("pane-close", "split", "close pane"),
    ("pane-swap-left", "swap", "move left"),
    ("pane-swap-right", "swap", "move right"),
    ("pane-swap-up", "swap", "move up"),
    ("pane-swap-down", "swap", "move down"),
    ("pane-grow-width", "size", "wider"),
    ("pane-shrink-width", "size", "narrower"),
    ("pane-grow-height", "size", "taller"),
    ("pane-shrink-height", "size", "shorter"),
    ("pane-flip", "layout", "mirror"),
    ("pane-turn", "layout", "turn split"),
    ("pane-equalise", "layout", "equal sizes"),
    ("project-prev", "go", "project before"),
    ("project-next", "go", "project after"),
    ("workspace-prev", "go", "workspace before"),
    ("workspace-next", "go", "workspace after"),
    ("project-move-left", "move", "project left"),
    ("project-move-right", "move", "project right"),
    ("project-close", "go", "hide project"),
    ("project-open", "go", "show hidden"),
    ("workspace-move-left", "move", "workspace left"),
    ("workspace-move-right", "move", "workspace right"),
    ("workspace-close", "go", "hide workspace"),
    ("workspace-open", "go", "show hidden"),
    ("project-new", "go", "new project"),
    ("project-rename", "go", "rename project"),
    ("project-remove", "go", "remove project"),
    ("workspace-new", "go", "new workspace"),
    ("workspace-rename", "go", "rename workspace"),
    ("workspace-remove", "go", "remove workspace"),
    ("search-mode", "search", "search forward"),
    ("search-word", "search", "word under point"),
    ("search-forward", "search", "again forward"),
    ("search-backward", "search", "again backward"),
    ("search-next", "search", "next match"),
    ("search-prev", "search", "previous match"),
    ("leave-write", "leave", "save and leave"),
    ("mode", "leave", "other layer"),
];

pub const MENU_GROUP_ORDER: &[&str] = &[
    "file", "page", "blocks", "view", "move", "edit", "kind", "todo", "go", "place", "style",
    "level", "focus", "split", "swap", "size", "layout", "keys", "search", "leave",
];

pub fn menu_group_of(cmd: &str) -> &'static str {
    MENU_GROUPS
        .iter()
        .find(|(k, _, _)| *k == cmd)
        .map(|(_, g, _)| *g)
        .unwrap_or("keys")
}

pub fn menu_label_of(cmd: &str) -> &str {
    MENU_GROUPS
        .iter()
        .find(|(k, _, _)| *k == cmd)
        .map(|(_, _, l)| *l)
        .unwrap_or(cmd)
}

pub fn menu_group_rank(g: &str) -> usize {
    MENU_GROUP_ORDER
        .iter()
        .position(|x| *x == g)
        .unwrap_or(MENU_GROUP_ORDER.len())
}

pub fn menu_mode_key(cmd: &str, layers: &[&str]) -> bool {
    layers.iter().any(|l| cmd.ends_with(&format!("{}-mode", l)))
}

pub fn menu_box(title: &str, lines: &[String], width: usize) -> Vec<String> {
    let inner = width.saturating_sub(4);
    let head = format!("╭─┤ {} ├", title);
    let top = format!(
        "{}{}╮",
        head,
        "─".repeat(width.saturating_sub(head.chars().count() + 1))
    );
    let mut out = vec![top];
    out.extend(lines.iter().map(|l| format!("│ {} │", cell_pad(l, inner))));
    out.push(format!("╰{}╯", "─".repeat(width.saturating_sub(2))));
    out
}

pub fn menu_mode_rows(layers: &[&str], width: usize) -> (Vec<String>, Vec<Vec<String>>) {
    let pairs: Vec<(&str, String)> = layers.iter().map(|l| (*l, enter_key(l))).collect();
    let name_w = pairs
        .iter()
        .map(|p| p.0.chars().count())
        .max()
        .unwrap_or(0)
        .max(4);
    let key_w = pairs
        .iter()
        .map(|p| p.1.chars().count())
        .max()
        .unwrap_or(0)
        .max(3);
    let two = pairs.len() > 1 && width.saturating_sub(1) >= 2 * (name_w + key_w + 6);
    if two {
        let rows_n = (pairs.len() + 1) / 2;
        let left = &pairs[..rows_n];
        let right = &pairs[rows_n..];
        let mut rows = Vec::with_capacity(rows_n);
        for i in 0..rows_n {
            let mut row = vec![left[i].0.to_string(), left[i].1.clone()];
            if i < right.len() {
                row.push(right[i].0.to_string());
                row.push(right[i].1.clone());
            } else {
                row.push(String::new());
                row.push(String::new());
            }
            rows.push(row);
        }
        (
            vec![
                "mode".to_string(),
                "key".to_string(),
                "mode".to_string(),
                "key".to_string(),
            ],
            rows,
        )
    } else {
        (
            vec!["mode".to_string(), "key".to_string()],
            pairs
                .iter()
                .map(|p| vec![p.0.to_string(), p.1.clone()])
                .collect(),
        )
    }
}

pub fn menu_table(
    title: &str,
    headers: &[String],
    rows: &[Vec<String>],
    width: usize,
) -> Vec<String> {
    let n = headers.len();
    let mut natural = Vec::with_capacity(n);
    for i in 0..n {
        let mut m = headers[i].chars().count();
        for r in rows {
            m = m.max(r[i].chars().count());
        }
        natural.push(m);
    }
    let extra = width.saturating_sub(natural.iter().sum::<usize>() + 3 * n + 1);
    let name_cols = (n + 1) / 2;
    let ws: Vec<usize> = natural
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i % 2 == 0 {
                *w + extra / name_cols + if i / 2 < extra % name_cols { 1 } else { 0 }
            } else {
                *w
            }
        })
        .collect();
    let total = ws.iter().sum::<usize>() + 3 * n + 1;

    let line = |l: &str, m: &str, r: &str| -> String {
        let mid = ws
            .iter()
            .map(|w| "─".repeat(w + 2))
            .collect::<Vec<_>>()
            .join(m);
        format!("{}{}{}", l, mid, r)
    };
    let row = |cells: &[String]| -> String {
        let inner = cells
            .iter()
            .zip(ws.iter())
            .map(|(c, w)| format!(" {} ", cell_pad(c, *w)))
            .collect::<Vec<_>>()
            .join("│");
        format!("│{}│", inner)
    };

    let head = format!("╭─┤ {} ├", title);
    let top = format!(
        "{}{}╮",
        head,
        "─".repeat(total.saturating_sub(head.chars().count() + 1))
    );
    let mut out = vec![top, row(headers), line("├", "┼", "┤")];
    out.extend(rows.iter().map(|r| row(r)));
    out.push(line("╰", "┴", "╯"));
    out
}

pub fn menu_float(text: &str, width: usize) -> String {
    let ls: Vec<&str> = text.split('\n').collect();
    let widest = ls.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let pad = " ".repeat(width.saturating_sub(widest) / 2);
    ls.iter()
        .map(|l| format!("{}{}", pad, l))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn menu_screen(menu: &str, top: usize, height: usize) -> (String, usize) {
    let ms: Vec<&str> = menu.split('\n').collect();
    let visible = height.saturating_sub(1).max(1);
    let n = ms.len().min(visible);
    let before = (visible - n) / 2;
    let lead = top.saturating_sub(1);
    let blank = |k: usize| vec![""; k];
    let mut parts = blank(lead);
    parts.extend(blank(before));
    parts.extend(ms[..n].iter().copied());
    parts.extend(blank(visible - n - before));
    (parts.join("\n"), lead + before)
}

pub fn menu_cells(cells: &[String], inner: usize) -> Vec<String> {
    let widest = cells.iter().map(|c| c.chars().count()).max().unwrap_or(0);
    let cw = 2 + widest.max(1);
    let per = ((inner + 2) / cw).max(1);
    let mut out = Vec::new();
    let mut rest = cells;
    while !rest.is_empty() {
        let n = per.min(rest.len());
        let joined = rest[..n]
            .iter()
            .map(|c| cell_pad(c, cw))
            .collect::<Vec<_>>()
            .concat();
        out.push(joined.trim_end().to_string());
        rest = &rest[n..];
    }
    out
}
