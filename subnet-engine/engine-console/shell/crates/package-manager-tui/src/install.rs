use crate::box_frame::BoxFrame;
use crate::{build, pkgs, theme};
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEventKind, KeyModifiers,
};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::Frame;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct Row {
    name: String,
    state: String,
    secs: u64,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn status(work: &Path, name: &str) -> (String, u64) {
    let p = work.join("status").join(name);
    let t = fs::read_to_string(p).unwrap_or_default();
    let mut it = t.split_whitespace();
    let state = it.next().unwrap_or("waiting").to_string();
    let start: Option<u64> = it.next().and_then(|x| x.parse().ok());
    let end: Option<u64> = it.next().and_then(|x| x.parse().ok());
    let secs = match start {
        Some(s) => end.unwrap_or_else(now).saturating_sub(s),
        None => 0,
    };
    (state, secs)
}

fn names() -> Vec<String> {
    let mut out = Vec::new();
    if let Some(r) = pkgs::root() {
        if let Ok(dir) = fs::read_dir(r.join("state/manifests")) {
            for e in dir.flatten() {
                let f = e.file_name().to_string_lossy().into_owned();
                if let Some(n) = f.strip_suffix(".rktd").or_else(|| f.strip_suffix(".run")) {
                    out.push(n.to_string());
                }
            }
        }
    }
    out.sort();
    out
}

fn log_rows(work: &Path, name: &str, n: usize, w: usize) -> Vec<String> {
    let p = work.join("logs").join(format!("{name}.log"));
    let mut buf = Vec::new();
    if let Ok(mut f) = fs::File::open(p) {
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let from = SeekFrom::Start(len.saturating_sub(16384));
        if f.seek(from).is_ok() {
            let _ = f.read_to_end(&mut buf);
        }
    }
    let all: Vec<String> = String::from_utf8_lossy(&buf)
        .split(|c| c == '\n' || c == '\r')
        .map(build::plain)
        .filter(|l| !l.trim().is_empty())
        .collect();
    let mut shown: Vec<&String> = all
        .iter()
        .filter(|l| !(l.starts_with('[') && l.contains(" | what:")))
        .collect();
    if shown.is_empty() {
        shown = all.iter().collect();
    }
    let mut out = Vec::new();
    for l in shown {
        let c: Vec<char> = l.chars().collect();
        for part in c.chunks(w.max(1)) {
            out.push(part.iter().collect::<String>());
        }
    }
    let skip = out.len().saturating_sub(n);
    out.split_off(skip)
}

fn mmss(s: u64) -> String {
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn draw(
    f: &mut Frame,
    work: &Path,
    rows: &[Row],
    sel: usize,
    all: &(String, u64),
) {
    let area = f.area();
    let w = area.width.saturating_sub(4) as usize;
    let text = Style::default().fg(theme::text());
    let want = rows.len() as u16 + 2;
    let top = want.min(area.height * 6 / 10);
    let [a, b] = Layout::vertical([
        Constraint::Length(top),
        Constraint::Min(3),
    ])
    .areas(area);
    let n = a.height.saturating_sub(2) as usize;
    let start = crate::window(sel, n, rows.len());
    let mut lines: Vec<Line<'static>> = Vec::new();
    for (i, r) in rows.iter().enumerate().skip(start).take(n) {
        let time = if r.state == "waiting" {
            String::new()
        } else {
            mmss(r.secs)
        };
        let line = format!("{:<18} {:<8} {time}", r.name, r.state);
        let mut st = Style::default();
        if r.state == "failed" {
            st = st.fg(theme::error());
        } else if r.state == "waiting" {
            st = st.fg(theme::dim());
        } else if r.state == "building" {
            st = st.add_modifier(Modifier::BOLD);
        }
        if i == sel {
            st = st.add_modifier(Modifier::REVERSED);
        }
        lines.push(Line::styled(crate::fit(&line, w), st));
    }
    let ok = rows.iter().filter(|r| r.state == "ok").count();
    let bad = rows.iter().filter(|r| r.state == "failed").count();
    let word = if all.0 == "done" { "done" } else { "installing" };
    let title = format!(
        "{word} {ok}/{} · {bad} failed · {}",
        rows.len(),
        mmss(all.1)
    );
    f.render_widget(BoxFrame::new(&title, lines).view(text), a);
    let name = rows.get(sel).map(|r| r.name.as_str()).unwrap_or("");
    let h = b.height.saturating_sub(2) as usize;
    let log = log_rows(work, name, h, w);
    let title = format!("log · {name} · j k f q");
    f.render_widget(BoxFrame::lines(&title, log).view(text), b);
}

pub fn run(work: &str) {
    let work = PathBuf::from(work);
    let names = names();
    let mut term = ratatui::init();
    let mut sel = 0usize;
    let mut follow = true;
    loop {
        theme::reload();
        let rows: Vec<Row> = names
            .iter()
            .map(|n| {
                let (state, secs) = status(&work, n);
                Row { name: n.clone(), state, secs }
            })
            .collect();
        let all = status(&work, "_all");
        if follow {
            let mut at = rows.iter().position(|r| r.state == "building");
            if at.is_none() && all.0 == "done" {
                at = rows.iter().position(|r| r.state == "failed");
            }
            sel = at.unwrap_or(sel);
        }
        let _ = term.draw(|f| draw(f, &work, &rows, sel, &all));
        if !event::poll(Duration::from_millis(500)).unwrap_or(false) {
            continue;
        }
        if let Ok(Event::Key(k)) = event::read() {
            if k.kind != KeyEventKind::Press {
                continue;
            }
            let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
            match k.code {
                KeyCode::Char('q') => break,
                KeyCode::Char('c') if ctrl => break,
                KeyCode::Char('f') => follow = true,
                KeyCode::Char('j') | KeyCode::Down => {
                    follow = false;
                    sel = (sel + 1).min(rows.len().saturating_sub(1));
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    follow = false;
                    sel = sel.saturating_sub(1);
                }
                _ => {}
            }
        }
    }
    ratatui::restore();
}
