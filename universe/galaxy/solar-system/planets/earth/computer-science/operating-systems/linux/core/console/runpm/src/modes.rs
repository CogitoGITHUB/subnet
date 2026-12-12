use crate::box_frame::BoxFrame;
use crate::pkgs::Pkg;
use crate::{journal, theme, App, Screen};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::Clear;
use ratatui::Frame;

fn score(name: &str, q: &str) -> Option<usize> {
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let mut at = 0;
    let mut cost = 0;
    let mut prev: Option<usize> = None;
    for c in q.to_lowercase().chars() {
        let i = at + n[at..].iter().position(|x| *x == c)?;
        cost += match prev {
            Some(p) => i - p - 1,
            None => i,
        };
        prev = Some(i);
        at = i + 1;
    }
    Some(cost)
}

pub fn matches(pkgs: &[Pkg], q: &str) -> Vec<usize> {
    let mut v: Vec<(usize, usize)> = pkgs
        .iter()
        .enumerate()
        .filter_map(|(i, p)| score(&p.name, q).map(|s| (s, i)))
        .collect();
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}

fn close(app: &mut App) {
    let at = app.visible().get(app.sel).copied();
    if !app.filter.is_empty() {
        app.last = std::mem::take(&mut app.filter);
    }
    app.typing = false;
    app.sel = at.unwrap_or(0);
}

fn jump(app: &mut App, back: bool) {
    if app.last.is_empty() {
        return;
    }
    let mut hits = matches(&app.pkgs, &app.last);
    hits.sort();
    let next = if back {
        hits.iter().rev().find(|i| **i < app.sel).or(hits.last())
    } else {
        hits.iter().find(|i| **i > app.sel).or(hits.first())
    };
    if let Some(i) = next.copied() {
        app.sel = i;
    }
}

fn page(app: &mut App, down: bool) {
    let step = |v: usize, n: usize| {
        if down {
            (v + 10).min(n.saturating_sub(1))
        } else {
            v.saturating_sub(10)
        }
    };
    match app.screen {
        Screen::Packages => {
            let n = app.visible().len();
            app.sel = step(app.sel, n);
        }
        Screen::Journal => {
            let n = journal::visible(&app.entries).len();
            app.jsel = step(app.jsel, n);
        }
        Screen::Builds => {
            app.scroll = if down {
                app.scroll.saturating_sub(10)
            } else {
                app.scroll + 10
            };
        }
        Screen::Dev => {}
    }
}

fn run_cmd(app: &mut App, line: &str) -> bool {
    let mut it = line.split_whitespace();
    let verb = it.next().unwrap_or("");
    let arg = it.next().map(String::from);
    match verb {
        "" => {}
        "q" | "quit" => return crate::on_key(app, KeyCode::Char('q')),
        "r" => app.refresh_status(),
        "dev" | "live" => {
            let sel = app.selected().map(|p| p.name.clone());
            if let Some(n) = arg.or(sel) {
                if app.pkgs.iter().any(|p| p.name == n) {
                    app.start_job(verb, &n);
                } else {
                    app.message = format!("no package {n}");
                }
            }
        }
        _ => app.message = format!("unknown command: {verb}"),
    }
    false
}

pub fn handle(app: &mut App, k: KeyEvent) -> bool {
    let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
    let code = match k.code {
        KeyCode::Char('d') if ctrl => KeyCode::PageDown,
        KeyCode::Char('u') if ctrl => KeyCode::PageUp,
        KeyCode::Char('n') | KeyCode::Char('j') if ctrl => KeyCode::Down,
        KeyCode::Char('p') | KeyCode::Char('k') if ctrl => KeyCode::Up,
        KeyCode::Char('c') if ctrl => KeyCode::Esc,
        c => c,
    };
    if app.help {
        app.help = false;
        return false;
    }
    if let Some(mut line) = app.cmd.take() {
        app.message.clear();
        match code {
            KeyCode::Esc => return false,
            KeyCode::Enter => return run_cmd(app, &line),
            KeyCode::Backspace => {
                if line.pop().is_none() {
                    return false;
                }
            }
            KeyCode::Char(c) => line.push(c),
            _ => {}
        }
        app.message = format!(":{line}▌");
        app.cmd = Some(line);
        return false;
    }
    if app.screen != Screen::Packages {
        app.typing = false;
    }
    if app.typing {
        match code {
            KeyCode::Esc | KeyCode::Enter => close(app),
            KeyCode::Down => {
                let n = app.visible().len();
                app.sel = (app.sel + 1).min(n.saturating_sub(1));
            }
            KeyCode::Up => app.sel = app.sel.saturating_sub(1),
            KeyCode::Backspace => {
                app.filter.pop();
                app.sel = 0;
            }
            KeyCode::Char(c) => {
                app.filter.push(c);
                app.sel = 0;
            }
            _ => {}
        }
        return false;
    }
    let g = std::mem::take(&mut app.g);
    let packages = app.screen == Screen::Packages;
    match code {
        KeyCode::Char(':') => {
            app.cmd = Some(String::new());
            app.message = String::from(":▌");
        }
        KeyCode::Char('?') => app.help = true,
        KeyCode::Char('/') if packages => {
            app.typing = true;
            app.filter.clear();
            app.sel = 0;
        }
        KeyCode::Char('g') if !g => app.g = true,
        KeyCode::Char('g') if packages => app.sel = 0,
        KeyCode::Char('g') => app.jsel = 0,
        KeyCode::Char('n') if packages => jump(app, false),
        KeyCode::Char('N') if packages => jump(app, true),
        KeyCode::Char('J') if packages => crate::defs::scroll(app, true),
        KeyCode::Char('K') if packages => crate::defs::scroll(app, false),
        KeyCode::PageDown => page(app, true),
        KeyCode::PageUp => page(app, false),
        _ => return crate::on_key(app, code),
    }
    false
}

pub fn overlay(f: &mut Frame, app: &App) {
    if !app.help {
        return;
    }
    let rows: Vec<String> = [
        "j k        down, up",
        "gg G       top, bottom",
        "ctrl-d u   page down, up",
        "/          search",
        "esc        leave search",
        "n N        next, previous match",
        "J K        scroll definition",
        ":dev :live build a package",
        ":r :q      refresh, quit",
        "d l        dev, live",
        "tab 1-4    screens",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let area = f.area();
    let h = (rows.len() as u16 + 2).min(area.height);
    let w = 44.min(area.width);
    let r = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    let st = Style::default().fg(theme::text());
    f.render_widget(Clear, r);
    f.render_widget(BoxFrame::lines("keys", rows).view(st), r);
}
