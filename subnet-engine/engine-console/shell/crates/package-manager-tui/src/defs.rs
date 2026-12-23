use crate::box_frame::BoxFrame;
use crate::{theme, App};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;
use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

thread_local! {
    static LAST: RefCell<(String, String)> =
        RefCell::new(Default::default());
}

fn view(dir: &Path, file: &Path, w: usize) -> String {
    let out = Command::new("runfile")
        .arg("view")
        .arg(file)
        .arg("--width")
        .arg(w.to_string())
        .env("CONSOLE_PAGE_DIR", dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => {
            String::from_utf8_lossy(&o.stdout).into_owned()
        }
        _ => fs::read_to_string(file).unwrap_or_default(),
    }
}

fn paint(s: &str) -> Line<'static> {
    let base = Style::default().fg(theme::text());
    let mut st = base;
    let mut spans = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\u{1b}' {
            cur.push(c);
            continue;
        }
        if it.peek() == Some(&'[') {
            it.next();
        }
        let mut code = String::new();
        let mut last = ' ';
        for d in it.by_ref() {
            if d.is_ascii_alphabetic() {
                last = d;
                break;
            }
            code.push(d);
        }
        if last != 'm' {
            continue;
        }
        if !cur.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut cur), st));
        }
        let n: Vec<u32> =
            code.split(';').filter_map(|x| x.parse().ok()).collect();
        if n.is_empty() || n.contains(&0) {
            st = base;
        }
        for x in n {
            match x {
                1 => st = st.add_modifier(Modifier::BOLD),
                2 => st = st.fg(theme::dim()),
                31 => st = st.fg(theme::error()),
                _ => {}
            }
        }
    }
    if !cur.is_empty() {
        spans.push(Span::styled(cur, st));
    }
    Line::from(spans)
}

fn preview(app: &App, name: &str, w: usize) -> Vec<Line<'static>> {
    let root = match &app.root {
        Some(r) => r,
        None => return vec![Line::raw("no definition found")],
    };
    let Some(file) = crate::pkgs::manifest_path(
        root,
        name,
        app.screen == crate::Screen::Ecosystem,
    ) else {
        return vec![Line::raw("no definition found")];
    };
    let when = fs::metadata(&file).and_then(|m| m.modified()).ok();
    let key = format!("{name} {w} {when:?}");
    let text = LAST.with(|c| {
        let mut c = c.borrow_mut();
        if c.0 != key {
            *c = (key, view(&root.join("runfile"), &file, w));
        }
        c.1.clone()
    });
    text.lines().map(paint).collect()
}

pub fn draw_full(f: &mut Frame, app: &App, area: Rect, name: &str) {
    let text = Style::default().fg(theme::text());
    if area.width < 8 || area.height < 3 {
        return;
    }
    crate::mouse::add(
        area,
        crate::mouse::Target::Scroll(crate::mouse::ScrollArea::Definition),
    );
    let w = area.width as usize - 4;
    let h = area.height as usize - 2;
    let all = preview(app, name, w);
    let max = all.len().saturating_sub(h);
    app.peek_max.set(max);
    let top = if app.peek.0 == name {
        app.peek.1.min(max)
    } else {
        0
    };
    let shown: Vec<Line<'static>> =
        all.into_iter().skip(top).take(h).collect();
    f.render_widget(BoxFrame::new("definition", shown).view(text), area);
}

pub fn scroll(app: &mut App, down: bool) {
    let name = app.selected().map(|p| p.name.clone()).unwrap_or_default();
    if app.peek.0 != name {
        app.peek = (name, 0);
    }
    app.peek.1 = if down {
        (app.peek.1 + 3).min(app.peek_max.get())
    } else {
        app.peek.1.saturating_sub(3)
    };
}

pub fn draw(f: &mut Frame, app: &App, area: Rect) {
    let text = Style::default().fg(theme::text());
    let vis = app.visible();
    let [list_a, def_a]: [Rect; 2] = if area.width >= 140 {
        Layout::horizontal([
            Constraint::Percentage(45),
            Constraint::Min(20),
        ])
        .areas(area)
    } else {
        let most = (area.height / 2).max(3);
        let list_h = (vis.len() as u16 + 2).max(3).min(most);
        Layout::vertical([
            Constraint::Length(list_h),
            Constraint::Min(0),
        ])
        .areas(area)
    };
    let w = list_a.width.saturating_sub(4) as usize;
    let n = list_a.height.saturating_sub(2) as usize;
    let start = crate::window(app.sel, n, vis.len());
    let mut rows: Vec<Line<'static>> = Vec::new();
    if app.loading.is_some() && app.pkgs.is_empty() {
        rows.push(Line::raw("loading status..."));
    }
    for (pos, idx) in vis.iter().enumerate().skip(start).take(n) {
        let p = &app.pkgs[*idx];
        let busy = app
            .jobs
            .iter()
            .find(|j| j.name == p.name && j.status.is_none());
        let state = match busy {
            Some(j) => format!("building {}s", j.secs),
            None => p.state.clone(),
        };
        let line = format!("{:>2} {:<18} {}", pos + 1, p.name, state);
        let mut st = Style::default();
        if pos == app.sel {
            st = st.add_modifier(Modifier::REVERSED);
        } else if state.contains("fail") {
            st = st.fg(theme::error());
        } else if state.contains("not installed") {
            st = st.fg(theme::dim());
        } else if busy.is_some() {
            st = st.add_modifier(Modifier::BOLD);
        }
        rows.push(Line::styled(crate::fit(&line, w), st));
    }
    let mut title = format!("packages {}/{}", vis.len(), app.pkgs.len());
    if app.typing || !app.filter.is_empty() {
        let cur = if app.typing { "▌" } else { "" };
        title = format!("{title} · /{}{cur}", app.filter);
    }
    f.render_widget(BoxFrame::new(&title, rows).view(text), list_a);
    let name = app.selected().map(|p| p.name.clone()).unwrap_or_default();
    if name.is_empty() || def_a.height < 3 || def_a.width < 8 {
        return;
    }
    let w = def_a.width as usize - 4;
    let h = def_a.height as usize - 2;
    let all = preview(app, &name, w);
    let max = all.len().saturating_sub(h);
    app.peek_max.set(max);
    let at = if app.peek.0 == name { app.peek.1.min(max) } else { 0 };
    let total = all.len();
    let shown: Vec<Line<'static>> =
        all.into_iter().skip(at).take(h).collect();
    let end = at + shown.len();
    let title = format!("{name} · e edits · J K {end}/{total}");
    f.render_widget(BoxFrame::new(&title, shown).view(text), def_a);
}
