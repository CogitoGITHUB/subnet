use crate::box_frame::BoxFrame;
use crate::job::Job;
use crate::{clip, fit, theme, window, App};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::Frame;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::SystemTime;

pub struct Hist {
    pub age: String,
    pub ok: Option<bool>,
    pub secs: u64,
    pub note: String,
}

impl Hist {
    fn line(&self) -> String {
        let mark = match self.ok {
            Some(true) => "ok  ",
            Some(false) => "FAIL",
            None => "... ",
        };
        let d = if self.secs >= 60 {
            format!("{}m{:02}s", self.secs / 60, self.secs % 60)
        } else {
            format!("{}s", self.secs)
        };
        format!("{:<8} {mark} {d:>7}  {}", self.age, self.note)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum St {
    Wait,
    Run,
    Done,
    Reused,
    Failed,
}

fn dim() -> Style {
    Style::default().fg(theme::dim())
}

fn bad() -> Style {
    Style::default().fg(theme::error())
}

fn row(label: &str, st: St, w: usize) -> Line<'static> {
    let (mark, tail, style) = match st {
        St::Wait => ("·", "", dim()),
        St::Run => (
            "▸",
            "",
            Style::default().add_modifier(Modifier::BOLD),
        ),
        St::Done => ("✓", "", Style::default()),
        St::Reused => ("✓", " · reused", dim()),
        St::Failed => ("✗", " · failed", bad()),
    };
    Line::styled(clip(&format!("{mark} {label}{tail}"), w), style)
}

fn sub(l: &str, w: usize, style: Style) -> Line<'static> {
    Line::styled(clip(&format!("    {l}"), w), style)
}

fn tail_of(v: &[String], n: usize) -> Vec<String> {
    v[v.len().saturating_sub(n)..].to_vec()
}

struct Ev<'a> {
    kind: &'a str,
    who: &'a str,
    what: &'a str,
}

fn parse(line: &str) -> Option<Ev<'_>> {
    let rest = line.split_once("] ")?.1;
    let mut it = rest.splitn(2, " | ");
    let head = it.next()?;
    let tail = it.next().unwrap_or("");
    let mut w = head.split_whitespace();
    let kind = w.next()?;
    let who = w.next().unwrap_or("");
    let what = tail
        .split(" | ")
        .find_map(|p| p.strip_prefix("what: "))
        .unwrap_or("");
    Some(Ev { kind, who, what })
}

fn step_of(what: &str) -> Option<(usize, String, &str)> {
    let w = what.strip_prefix("step-")?;
    let (n, rest) = w.split_once('-')?;
    let n: usize = n.parse().ok()?;
    let (kind, tail) = match rest.split_once(' ') {
        Some((k, t)) => (k, t),
        None => (rest, ""),
    };
    Some((n, kind.to_string(), tail))
}

fn manifest_stages(app: &App, name: &str) -> Vec<(String, bool)> {
    let path = match &app.root {
        Some(r) => r
            .join("state/manifests")
            .join(format!("{name}.run")),
        None => return Vec::new(),
    };
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut inside = false;
    let mut naming = false;
    for l in text.lines() {
        let t = l.trim();
        if t == "stage start" {
            inside = true;
            naming = true;
            continue;
        }
        if t == "stage end" {
            inside = false;
            continue;
        }
        if !inside || t.is_empty() {
            continue;
        }
        if naming {
            out.push((t.to_string(), false));
            naming = false;
            continue;
        }
        if t.starts_with("cargo") {
            if let Some(last) = out.last_mut() {
                last.1 = true;
            }
        }
    }
    out
}

fn mark_failed(
    acts: &mut BTreeMap<usize, (String, St)>,
    a: &mut St,
    b: &mut St,
) {
    for v in acts.values_mut() {
        if v.1 == St::Run {
            v.1 = St::Failed;
        }
    }
    if *a == St::Run {
        *a = St::Failed;
    }
    if *b == St::Run {
        *b = St::Failed;
    }
}

fn build_rows(
    j: &Job,
    plan: &[(String, bool)],
    w: usize,
) -> (String, Vec<Line<'static>>) {
    let mut fetch = St::Wait;
    let mut verify = St::Wait;
    let mut acts: BTreeMap<usize, (String, St)> = BTreeMap::new();
    let mut outs: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut cur: Option<usize> = None;
    for (noise, line) in j.lines.iter() {
        if !*noise {
            if let Some(k) = cur {
                outs.entry(k).or_default().push(line.clone());
            }
            continue;
        }
        let ev = match parse(line) {
            Some(e) => e,
            None => continue,
        };
        match (ev.kind, ev.who) {
            ("START", "fetch") => fetch = St::Run,
            ("END", "fetch") => fetch = St::Done,
            ("START", "verify") => verify = St::Run,
            ("END", "verify") => verify = St::Done,
            ("SKIP", "apply") => {
                if let Some((n, kind, _)) = step_of(ev.what) {
                    acts.insert(n, (kind, St::Reused));
                }
            }
            ("STEP", "journal") => {
                if let Some((n, kind, tail)) = step_of(ev.what) {
                    let start = tail.ends_with("start");
                    let is_run = kind == "run-step";
                    let st = if start { St::Run } else { St::Done };
                    acts.insert(n, (kind, st));
                    if is_run {
                        cur = if start { Some(n) } else { None };
                    }
                }
            }
            ("FAIL", _) => {
                mark_failed(&mut acts, &mut fetch, &mut verify)
            }
            _ => {}
        }
    }
    let dead = matches!(j.status, Some(c) if c != 0);
    if dead {
        mark_failed(&mut acts, &mut fetch, &mut verify);
    }
    let mut rows: Vec<Line<'static>> = Vec::new();
    let mut any_failed = false;
    if fetch != St::Wait {
        rows.push(row("fetch source", fetch, w));
        any_failed |= fetch == St::Failed;
    }
    if verify != St::Wait {
        rows.push(row("verify", verify, w));
        any_failed |= verify == St::Failed;
    }
    let runs: Vec<(usize, St)> = acts
        .iter()
        .filter(|(_, v)| v.0 == "run-step")
        .map(|(n, v)| (*n, v.1))
        .collect();
    let count = plan.len().max(runs.len());
    for i in 0..count {
        let sname = match plan.get(i) {
            Some(p) => p.0.clone(),
            None => format!("step {}", i + 1),
        };
        let cargo = plan.get(i).map_or(false, |p| p.1);
        let (st, out) = match runs.get(i) {
            Some((n, st)) => {
                (*st, outs.get(n).cloned().unwrap_or_default())
            }
            None => (St::Wait, Vec::new()),
        };
        rows.push(row(&format!("stage: {sname}"), st, w));
        any_failed |= st == St::Failed;
        let live = st != St::Wait && st != St::Reused;
        if cargo && j.crates > 0 && live {
            let c = format!("{} crates · {}", j.crates, j.current);
            rows.push(sub(&c, w, dim()));
        }
        match st {
            St::Run => {
                for l in tail_of(&out, 3) {
                    rows.push(sub(&l, w, dim()));
                }
            }
            St::Failed => {
                let mut det: Vec<String> =
                    j.errors.iter().take(6).cloned().collect();
                if det.is_empty() {
                    det = tail_of(&out, 6);
                }
                for l in det {
                    rows.push(sub(&l, w, bad()));
                }
            }
            _ => {}
        }
    }
    let dl: Vec<St> = acts
        .values()
        .filter(|v| {
            v.0.starts_with("install") || v.0.starts_with("copy")
        })
        .map(|v| v.1)
        .collect();
    let dst = if dl.is_empty() {
        St::Wait
    } else if dl.contains(&St::Failed) {
        St::Failed
    } else if dl.contains(&St::Run) {
        St::Run
    } else if dl.contains(&St::Wait) {
        St::Wait
    } else if dl.iter().all(|s| *s == St::Reused) {
        St::Reused
    } else {
        St::Done
    };
    rows.push(row("deliver", dst, w));
    any_failed |= dst == St::Failed;
    rows.push(Line::styled(clip("· proof (not run yet)", w), dim()));
    if dead && !any_failed {
        let c = j.status.unwrap_or(-1);
        let msg = format!("✗ failed, exit {c}");
        rows.push(Line::styled(clip(&msg, w), bad()));
        let mut det: Vec<String> =
            j.errors.iter().take(6).cloned().collect();
        if det.is_empty() {
            let plain: Vec<String> = j
                .lines
                .iter()
                .filter(|l| !l.0)
                .map(|l| l.1.clone())
                .collect();
            det = tail_of(&plain, 8);
        }
        for l in det {
            rows.push(sub(&l, w, bad()));
        }
    }
    let clock = format!("{:02}:{:02}", j.secs / 60, j.secs % 60);
    let title = match j.status {
        None => format!("{} · building {clock}", j.name),
        Some(0) => format!("{} · built {clock}", j.name),
        Some(_) => format!("{} · failed {clock}", j.name),
    };
    (title, rows)
}

fn draw_build(f: &mut Frame, app: &App, area: Rect, name: &str) {
    let text = Style::default().fg(theme::text());
    let w = area.width.saturating_sub(4) as usize;
    let n = area.height.saturating_sub(2) as usize;
    crate::mouse::add(
        area,
        crate::mouse::Target::Scroll(crate::mouse::ScrollArea::BuildLog),
    );
    let job = app.jobs.iter().rev().find(|j| j.name == name);
    let (title, mut rows) = match job {
        Some(j) => build_rows(j, &manifest_stages(app, name), w),
        None => (
            format!("{name} · build"),
            vec![
                Line::styled(
                    String::from("no build in this session"),
                    dim(),
                ),
                Line::styled(
                    String::from("i builds it, j shows past builds"),
                    dim(),
                ),
            ],
        ),
    };
    if rows.len() > n {
        let up = app.scroll.min(rows.len() - n);
        let skip = rows.len() - n - up;
        rows.drain(..skip);
    }
    f.render_widget(BoxFrame::new(&title, rows).view(text), area);
}

fn draw_history(f: &mut Frame, app: &App, area: Rect, name: &str) {
    let text = Style::default().fg(theme::text());
    let w = area.width.saturating_sub(4) as usize;
    let n = area.height.saturating_sub(2) as usize;
    let start = window(app.jsel, n, app.hist.len());
    crate::mouse::add(
        area,
        crate::mouse::Target::Scroll(crate::mouse::ScrollArea::History),
    );
    let mut rows: Vec<Line<'static>> = Vec::new();
    if app.hist.is_empty() {
        rows.push(Line::styled(
            String::from("no past builds of this package"),
            dim(),
        ));
    }
    for (pos, h) in app.hist.iter().enumerate().skip(start).take(n) {
        let mut st = Style::default();
        if pos == app.jsel {
            st = st.add_modifier(Modifier::REVERSED);
        } else if h.ok == Some(false) {
            st = st.fg(theme::error());
        }
        rows.push(Line::styled(fit(&h.line(), w), st));
        crate::mouse::add(
            Rect::new(
                area.x + 2,
                area.y + 1 + (pos - start) as u16,
                area.width.saturating_sub(4),
                1,
            ),
            crate::mouse::Target::HistoryRow(pos),
        );
    }
    let at = if app.hist.is_empty() { 0 } else { app.jsel + 1 };
    let title = format!("{name} · history {at}/{}", app.hist.len());
    let engine = "e engine log";
    let edge = format!("┤ {engine} ├").chars().count() as u16;
    if edge + 6 <= area.width {
        crate::mouse::add(
            Rect::new(area.x + 2, area.y + area.height - 1, edge, 1),
            crate::mouse::Target::Button(crate::mouse::Button::Engine),
        );
    }
    f.render_widget(
        BoxFrame::new(&title, rows).bottom(engine).view(text),
        area,
    );
}

pub(crate) fn open(f: &mut Frame, app: &App, area: Rect, name: &str) {
    let text = Style::default().fg(theme::text());
    let missing = app
        .pkgs
        .iter()
        .any(|p| p.name == name && p.state.contains("not installed"));
    let frame = if missing {
        Style::default().fg(theme::error())
    } else {
        text
    };
    let full = area.height;
    let h = match app.open_at {
        Some(t) => {
            ((t.elapsed().as_millis() / 15) as u16 + 3).min(full)
        }
        None => full,
    }
    .max(3);
    let th = 3u16.min(h);
    let tabs_r = Rect::new(area.x, area.y, area.width, th);
    crate::mouse::add(
        Rect::new(area.x, area.y, area.width, h),
        crate::mouse::Target::Pane,
    );
    let tabs = [(4u8, "definition"), (1, "build"), (3, "history")];
    let mut at = tabs_r.x + 2;
    let mut labels: Vec<String> = Vec::new();
    for (k, n) in tabs {
        let label = if k == app.open {
            format!("● {n}")
        } else {
            format!("  {n}")
        };
        let len = label.chars().count() as u16;
        let room = tabs_r.x + tabs_r.width.saturating_sub(2);
        if at + len <= room {
            crate::mouse::add(
                Rect::new(at, tabs_r.y + 1, len, 1),
                crate::mouse::Target::Tab(k),
            );
        }
        at += len + 3;
        labels.push(label);
    }
    let line = labels.join("   ");
    let title = if missing {
        format!("{name} · not installed")
    } else {
        name.to_string()
    };
    let tw = area.width.saturating_sub(4) as usize;
    let close = BoxFrame::lines(&title, vec![clip(&line, tw)])
        .right("x close");
    if let Some(e) = crate::mouse::edge_right(tabs_r, "x close") {
        crate::mouse::add(
            e,
            crate::mouse::Target::Button(crate::mouse::Button::Close),
        );
    }
    f.render_widget(close.view(frame), tabs_r);
    if h < th + 3 {
        return;
    }
    let content = Rect::new(area.x, area.y + th, area.width, h - th);
    match app.open {
        1 => draw_build(f, app, content, name),
        3 => {
            if app.engine {
                crate::draw_journal(f, app, content)
            } else {
                draw_history(f, app, content, name)
            }
        }
        _ => crate::defs::draw_full(f, app, content, name),
    }
}

pub(crate) fn toggle_engine(app: &mut App) {
    app.engine = !app.engine;
    if app.engine {
        app.reload_journal();
    } else {
        app.jsel = 0;
    }
}

pub(crate) fn scroll(app: &mut App, down: bool) {
    let n = if app.engine {
        crate::journal::visible(&app.entries).len()
    } else {
        app.hist.len()
    };
    if down {
        if app.jsel + 1 < n {
            app.jsel += 1;
        }
    } else {
        app.jsel = app.jsel.saturating_sub(1);
    }
}

fn summary(text: &str, t: SystemTime) -> Hist {
    let lines: Vec<&str> =
        text.lines().filter(|l| !l.trim().is_empty()).collect();
    let last: Value = lines
        .last()
        .and_then(|l| serde_json::from_str::<Value>(l).ok())
        .unwrap_or(Value::Null);
    let s = |k: &str| {
        last.get(k).and_then(|x| x.as_str()).unwrap_or("")
    };
    let done = s("kind") == "END" && s("what") == "run";
    let result = s("result").to_string();
    let ms = last
        .get("duration-ms")
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0) as u64;
    let ok = if done { Some(result == "exit=0") } else { None };
    let mut note = String::new();
    if ok == Some(true) {
        for l in lines.iter() {
            let top = l.starts_with("{\"depth\":0,")
                && l.contains("\"kind\":\"END\"")
                && l.contains("\"who\":\"apply\"");
            if top {
                let word = if l.contains("performed for real") {
                    "built"
                } else if l.contains("skipped") {
                    "reused"
                } else {
                    ""
                };
                note = word.to_string();
            }
        }
    } else if ok == Some(false) {
        for l in lines.iter() {
            if l.contains("\"kind\":\"FAIL\"") {
                if let Ok(v) = serde_json::from_str::<Value>(l) {
                    let r = v
                        .get("result")
                        .and_then(|x| x.as_str())
                        .unwrap_or("");
                    note = r.lines().next().unwrap_or("").to_string();
                }
                break;
            }
        }
        if note.is_empty() {
            note = result;
        }
    } else {
        note = String::from("running or stopped");
    }
    let secs = t.elapsed().map(|d| d.as_secs()).unwrap_or(0);
    let age = if secs < 60 {
        String::from("now")
    } else if secs < 3600 {
        format!("{}m ago", secs / 60)
    } else if secs < 86400 {
        format!("{}h ago", secs / 3600)
    } else {
        format!("{}d ago", secs / 86400)
    };
    Hist { age, ok, secs: ms / 1000, note }
}

pub(crate) fn load_history(name: &str) -> Vec<Hist> {
    if name.is_empty() {
        return Vec::new();
    }
    let dir = crate::pkgs::data_home().join("state/events");
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("jsonl") {
            continue;
        }
        let m = match e.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if m.len() > 4_000_000 {
            continue;
        }
        if let Ok(t) = m.modified() {
            files.push((t, p));
        }
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let key = format!("\"what\":\"{name} ");
    let mut out: Vec<Hist> = Vec::new();
    for (t, p) in files.into_iter().take(120) {
        let text = match std::fs::read_to_string(&p) {
            Ok(x) => x,
            Err(_) => continue,
        };
        if !text.contains(&key) {
            continue;
        }
        out.push(summary(&text, t));
        if out.len() >= 50 {
            break;
        }
    }
    out
}
