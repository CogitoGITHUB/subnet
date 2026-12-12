use crate::box_frame::BoxFrame;
use crate::{theme, App};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::Frame;
use std::fs;

fn source(app: &App, name: &str) -> Vec<String> {
    let text = app.root.as_ref().and_then(|r| {
        let d = r.join("state/manifests");
        fs::read_to_string(d.join(format!("{name}.run")))
            .or_else(|_| {
                fs::read_to_string(d.join(format!("{name}.rktd")))
            })
            .ok()
    });
    match text {
        Some(t) => t.lines().map(|l| l.replace('\t', "  ")).collect(),
        None => vec![String::from("no manifest found")],
    }
}

fn wrap(lines: &[String], w: usize) -> Vec<String> {
    let mut out = Vec::new();
    for l in lines {
        let c: Vec<char> = l.trim_end().chars().collect();
        if c.is_empty() {
            out.push(String::new());
        }
        for part in c.chunks(w.max(1)) {
            out.push(part.iter().collect());
        }
    }
    out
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
    let all = wrap(&source(app, &name), w);
    let max = all.len().saturating_sub(h);
    app.peek_max.set(max);
    let at = if app.peek.0 == name { app.peek.1.min(max) } else { 0 };
    let total = all.len();
    let shown: Vec<String> = all.into_iter().skip(at).take(h).collect();
    let end = at + shown.len();
    let title = format!("{name} · J K · {end}/{total}");
    f.render_widget(BoxFrame::lines(&title, shown).view(text), def_a);
}
