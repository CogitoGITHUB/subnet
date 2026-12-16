//! Shared state and helpers for the tab bar.
//!
//! The shared cells are `Mutex`-guarded statics (`LazyLock` where the initial
//! value is not `const`): a box is a mutable cell, and a `Mutex` is its
//! thread-safe Rust equivalent. The folder scan runs detached on a
//! `std::thread`, so it takes a `Send` callback instead of freely sharing the
//! cells.
//!
//! Helpers expected from sibling modules, with the signatures this file relies
//! on: `tabs_root(&Path) -> PathBuf`, `tabs_parent(&Path) -> Option<PathBuf>`,
//! `tabs_dirs(&Path) -> Vec<String>`, `tabs_project(&Path, &Path) -> String`,
//! `tabs_last(&Path) -> String`, `tabs_labels(&[PathBuf]) -> Vec<String>`,
//! `edge_line(&str, &str, &str, &str, usize) -> String`,
//! `body_line(&str, usize) -> String`, `rule_line(&str, &str, usize) -> String`.

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::thread;

use crate::tui::float::box_shared::{body_line, edge_line, rule_line};

use super::tabs_folders_shared::{
    tabs_dirs, tabs_labels, tabs_last, tabs_parent, tabs_project, tabs_root,
};

/// A cached folder scan: `(root key, workspace folders, project folders)`.
pub type TabLists = (String, Vec<String>, Vec<String>);

/// Open tab files, in display order.
pub static TAB_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Buffer names shown in the tab bar.
pub static TAB_BUFFERS: LazyLock<Mutex<Vec<String>>> =
    LazyLock::new(|| Mutex::new(vec![String::from("main")]));

/// Index of the active buffer in [`TAB_BUFFERS`].
pub static TAB_BUFFER_CURRENT: Mutex<usize> = Mutex::new(0);

/// File of the active tab, or `None` when no tab is active.
pub static TAB_CURRENT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Pending tab switch requested by another module; `None` means no request.
pub static TAB_SWITCH: Mutex<Option<String>> = Mutex::new(None);

/// Where the tab bar is placed (`"bottom"` by default).
pub static TAB_PLACE: LazyLock<Mutex<String>> =
    LazyLock::new(|| Mutex::new(String::from("bottom")));

/// Last saved placement of the tab bar.
pub static TAB_SAVED: LazyLock<Mutex<String>> =
    LazyLock::new(|| Mutex::new(String::from("bottom")));

/// Number of tab levels to show, from 1 to 3.
pub static TAB_COUNT: Mutex<i64> = Mutex::new(3);

/// Whether the tabs are joined into a single bar.
pub static TAB_JOINED: Mutex<bool> = Mutex::new(true);

/// Explicit project folder order; `None` keeps the scan order.
pub static PROJECT_ORDER: Mutex<Option<Vec<String>>> = Mutex::new(None);
/// Project folders hidden from the tab bar.
pub static PROJECT_HIDDEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Explicit workspace folder order; `None` keeps the scan order.
pub static WORKSPACE_ORDER: Mutex<Option<Vec<String>>> = Mutex::new(None);
/// Workspace folders hidden from the tab bar.
pub static WORKSPACE_HIDDEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Latest folder scan, written by the scan thread.
pub static TAB_LISTS: Mutex<Option<TabLists>> = Mutex::new(None);

/// Whether a folder scan is currently running.
pub static TAB_SCANNING: Mutex<bool> = Mutex::new(false);

/// Git status line shown next to the tabs.
pub static TAB_GIT_TEXT: LazyLock<Mutex<String>> =
    LazyLock::new(|| Mutex::new(String::from("reading git")));

pub fn tabs_arranged(
    names: &[String],
    order: Option<&[String]>,
    hidden: &[String],
    current: Option<&str>,
) -> Vec<String> {
    let shown: Vec<&String> = names
        .iter()
        .filter(|name| Some(name.as_str()) == current || !hidden.contains(*name))
        .collect();
    let order = order.unwrap_or(&[]);
    let known: Vec<&String> = order.iter().filter(|name| shown.contains(name)).collect();
    let mut arranged: Vec<String> = known.iter().map(|name| name.to_string()).collect();
    for name in shown {
        if !known.contains(&name) {
            arranged.push(name.to_string());
        }
    }
    arranged
}

pub fn tabs_mark_row(names: &[String], active: Option<usize>, inner: usize) -> String {
    let cells: Vec<String> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            if Some(i) == active {
                format!("● {name}")
            } else {
                name.clone()
            }
        })
        .collect();

    let text = |from: usize| -> String {
        let prefix = if from > 0 { "‹ " } else { "" };
        let rest = cells.get(from..).unwrap_or(&[]);
        format!("{prefix}{}", rest.join("   "))
    };

    let mut from = 0;
    if let Some(active) = active {
        while from < active && text(from).chars().count() > inner {
            from += 1;
        }
    }
    text(from)
}

pub fn tabs_scan_maybe<F>(root: &Path, again: F)
where
    F: FnOnce() + Send + 'static,
{
    let key = root.to_string_lossy().into_owned();
    {
        let mut scanning = TAB_SCANNING.lock().unwrap();
        if *scanning {
            return;
        }
        if TAB_LISTS
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|lists| lists.0 == key)
        {
            return;
        }
        *scanning = true;
    }

    let root = root.to_path_buf();
    // Detached like the original thread: dropping the handle does not stop the
    // scan, and the callback refreshes the caller when it finishes.
    thread::spawn(move || {
        let up = tabs_parent(&root);
        let workspace = up.map(|up| tabs_dirs(&up)).unwrap_or_default();
        let project = tabs_dirs(&root);
        *TAB_LISTS.lock().unwrap() = Some((key, workspace, project));
        *TAB_SCANNING.lock().unwrap() = false;
        again();
    });
}

pub fn tabs_order_moved(files: &[String], current: &str, delta: isize) -> Vec<String> {
    let Some(at) = files.iter().position(|file| file.as_str() == current) else {
        return files.to_vec();
    };
    let to = at as isize + delta;
    if to < 0 || to as usize >= files.len() {
        return files.to_vec();
    }
    let to = to as usize;
    let mut moved = files.to_vec();
    moved.swap(at, to);
    moved
}

/// Add the file to the tab list if missing, then focus it.
pub fn tab_show(file: &Path) {
    let file = file.to_path_buf();
    {
        let mut files = TAB_FILES.lock().unwrap();
        if !files.contains(&file) {
            files.push(file.clone());
        }
    }
    *TAB_CURRENT.lock().unwrap() = Some(file);
}

fn section_rows(sections: &[(String, String)], width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    if let Some((first, rest)) = sections.split_first() {
        rows.push(edge_line("╭", "╮", &first.0, "", width));
        rows.push(body_line(&first.1, width));
        for section in rest {
            rows.push(edge_line("├", "┤", &section.0, "", width));
            rows.push(body_line(&section.1, width));
        }
        rows.push(rule_line("╰", "╯", width));
    }
    rows
}

pub fn tab_rows_all<F>(file: &Path, width: usize, again: F) -> Vec<String>
where
    F: FnOnce() + Send + 'static,
{
    let level = TAB_COUNT.lock().unwrap().clamp(1, 3);
    let files = TAB_FILES.lock().unwrap().clone();
    let labels = tabs_labels(&files);
    let at = {
        let current = TAB_CURRENT.lock().unwrap();
        current
            .as_ref()
            .and_then(|current| files.iter().position(|file| file == current))
    };
    let inner = width.saturating_sub(4).max(1);
    let root = tabs_root(file);
    if level >= 2 {
        tabs_scan_maybe(&root, again);
    }
    let have = TAB_LISTS.lock().unwrap().clone();
    let ready = have
        .as_ref()
        .is_some_and(|lists| lists.0.as_str() == root.to_string_lossy().as_ref());
    let project = tabs_project(file, &root);
    // Kept under an unused name: the row is computed but only the folder
    // sections are rendered.
    let _tabs_text = tabs_mark_row(&labels, at, inner);
    let project_text = if ready {
        let lists = have.as_ref().expect("ready implies a scan result");
        let order = PROJECT_ORDER.lock().unwrap().clone();
        let hidden = PROJECT_HIDDEN.lock().unwrap().clone();
        let arranged = tabs_arranged(
            &lists.2,
            order.as_deref(),
            hidden.as_slice(),
            Some(project.as_str()),
        );
        tabs_mark_row(
            &arranged,
            arranged.iter().position(|name| name == &project),
            inner,
        )
    } else {
        String::from("reading folders")
    };
    let workspace_text = if ready {
        let lists = have.as_ref().expect("ready implies a scan result");
        let last = tabs_last(&root);
        let order = WORKSPACE_ORDER.lock().unwrap().clone();
        let hidden = WORKSPACE_HIDDEN.lock().unwrap().clone();
        let arranged = tabs_arranged(
            &lists.1,
            order.as_deref(),
            hidden.as_slice(),
            Some(last.as_str()),
        );
        tabs_mark_row(
            &arranged,
            arranged.iter().position(|name| name == &last),
            inner,
        )
    } else {
        String::from("reading folders")
    };
    // Kept under an unused name: the buffer row is computed but not rendered.
    let _buffer_text = {
        let buffers = TAB_BUFFERS.lock().unwrap().clone();
        let buffer_current = *TAB_BUFFER_CURRENT.lock().unwrap();
        tabs_mark_row(&buffers, Some(buffer_current), inner)
    };

    let sections = [
        (String::from("workspace"), workspace_text),
        (String::from("project"), project_text),
    ];
    section_rows(&sections, width)
}

pub fn tab_strip(width: usize) -> String {
    let files = TAB_FILES.lock().unwrap().clone();
    let labels = tabs_labels(&files);
    let at = {
        let current = TAB_CURRENT.lock().unwrap();
        current
            .as_ref()
            .and_then(|current| files.iter().position(|file| file == current))
    };
    tabs_mark_row(&labels, at, width.saturating_sub(12).max(1))
}

pub fn tab_osc() -> String {
    let files = TAB_FILES.lock().unwrap().clone();
    let at = {
        let current = TAB_CURRENT.lock().unwrap();
        current
            .as_ref()
            .and_then(|current| files.iter().position(|file| file == current))
    };
    let marks: Vec<String> = tabs_labels(&files)
        .iter()
        .enumerate()
        .map(|(i, name)| format!("{}{name}", if Some(i) == at { "● " } else { "○ " }))
        .collect();
    format!("\u{1b}]7701;{}\u{7}", marks.join("  "))
}

pub fn tab_rows<F>(file: &Path, width: usize, again: F) -> Vec<String>
where
    F: FnOnce() + Send + 'static,
{
    let root = tabs_root(file);
    tabs_scan_maybe(&root, again);
    let have = TAB_LISTS.lock().unwrap().clone();
    let ready = have
        .as_ref()
        .is_some_and(|lists| lists.0.as_str() == root.to_string_lossy().as_ref());
    let inner = width.saturating_sub(4).max(1);
    let ws_now = tabs_last(&root);
    let pr_now = tabs_project(file, &root);
    let (ws_list, pr_list) = if ready {
        let lists = have.as_ref().expect("ready implies a scan result");
        let ws_list = {
            let order = WORKSPACE_ORDER.lock().unwrap().clone();
            let hidden = WORKSPACE_HIDDEN.lock().unwrap().clone();
            tabs_arranged(
                &lists.1,
                order.as_deref(),
                hidden.as_slice(),
                Some(ws_now.as_str()),
            )
        };
        let pr_list = {
            let order = PROJECT_ORDER.lock().unwrap().clone();
            let hidden = PROJECT_HIDDEN.lock().unwrap().clone();
            tabs_arranged(
                &lists.2,
                order.as_deref(),
                hidden.as_slice(),
                Some(pr_now.as_str()),
            )
        };
        (ws_list, pr_list)
    } else {
        (Vec::new(), Vec::new())
    };

    let mut sections: Vec<(String, String)> = Vec::new();
    if ws_list.len() > 1 {
        sections.push((
            String::from("workspace"),
            tabs_mark_row(
                &ws_list,
                ws_list.iter().position(|name| name == &ws_now),
                inner,
            ),
        ));
    }
    if pr_list.len() > 1 {
        sections.push((
            String::from("project"),
            tabs_mark_row(
                &pr_list,
                pr_list.iter().position(|name| name == &pr_now),
                inner,
            ),
        ));
    }
    section_rows(&sections, width)
}
