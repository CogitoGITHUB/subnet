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
    let mut hits = matches(app.active_pkgs(), &app.last);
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
        Screen::Ecosystem => {
            let n = app.visible().len();
            app.sel = step(app.sel, n);
        }
        Screen::System => {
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
        "vault" => match arg {
            Some(u) => {
                let _ = std::process::Command::new("console-entry")
                    .args(["vault", "remote", &u])
                    .output();
                let _ = crate::build::capture(vec![
                    String::from("console-entry"),
                    String::from("vault"),
                    String::from("push"),
                ]);
                app.message = String::from("vault remote set, pushing");
                app.refresh_vault();
            }
            None => app.message = String::from("vault needs a URL"),
        },
        "dev" | "live" => {
            let sel = app.selected().map(|p| p.name.clone());
            if let Some(n) = arg.or(sel) {
                if app.active_pkgs().iter().any(|p| p.name == n) {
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

        KeyCode::Char('c') if ctrl => KeyCode::Esc,
        c => c,
    };
    if app.pm_update_prompt {
        match code {
            KeyCode::Enter => app.confirm_pm_update(),
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char(' ') => {
                app.pm_update_prompt = false;
                app.pm_update_dismissed = true;
                app.pm_update_deadline = None;
            }
            _ => {}
        }
        return false;
    }
    if app.help {
        app.help = false;
        return false;
    }
    if app.vault_open {
        match code {
            KeyCode::Char('p') => {
                app.vault_rx = Some(crate::build::capture(vec![
                    String::from("sh"),
                    String::from("-c"),
                    String::from("console-entry vault push >/dev/null 2>&1; console-entry vault"),
                ]));
                app.message = String::from("pushing the vault");
            }
            KeyCode::Char('r') => {
                app.refresh_vault();
                app.vault_info = vault_info();
            }
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('v')
            | KeyCode::Char(' ') => app.vault_open = false,
            _ => {}
        }
        return false;
    }
    if !app.picks.is_empty() {
        let picks = std::mem::take(&mut app.picks);
        app.message.clear();
        if let KeyCode::Char(c @ '1'..='9') = code {
            if let Some(p) = picks.get(c as usize - '1' as usize) {
                app.run = Some(p.clone());
                return true;
            }
        }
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
    if !app.package_screen() {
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
    let packages = app.package_screen();
    match code {

        KeyCode::Char('?') => app.help = true,
        KeyCode::Char('s') | KeyCode::Char('/')
            if packages && app.open == 0 =>
        {
            app.typing = true;
            app.filter.clear();
            app.sel = 0;
        }
        KeyCode::Char('v') if packages && app.screen == Screen::Packages && app.open == 0 => {
            if app.vault.contains("no backup remote") {
                let _ = crate::build::capture(vec![
                    String::from("sh"),
                    String::from("-c"),
                    String::from("console-entry vault setup && console-entry vault push"),
                ]);
                app.message = String::from("creating source-packages-vault, pushing");
            } else {
                app.refresh_vault();
                app.vault_info = vault_info();
                app.vault_open = true;
            }
        }
        KeyCode::Char('g') if packages => app.sel = 0,
        KeyCode::Char('g') => app.jsel = 0,
        KeyCode::Char('e') if packages && app.open == 0 => open(app),
        KeyCode::Char('o') if packages && app.open == 0 => {
            return launch(app)
        }
        _ => return crate::on_key(app, code),
    }
    false
}

pub fn overlay(f: &mut Frame, app: &App) {
    if app.pm_update_prompt {
        let area = f.area();
        let w = 48.min(area.width);
        let h = 5.min(area.height);
        let r = Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height - h) / 2,
            w,
            h,
        );
        let seconds = app.pm_update_deadline.map_or(0, |deadline| {
            deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_secs()
                .saturating_add(1)
        });
        let rows = vec![
            String::from("A newer PM build is available."),
            String::from("Enter: update · Space/Esc: cancel"),
            format!("Auto-update in {seconds}s"),
        ];
        let st = Style::default().fg(theme::text());
        f.render_widget(Clear, r);
        f.render_widget(BoxFrame::lines("PM update", rows).view(st), r);
        crate::mouse::add(r, crate::mouse::Target::Popup);
        return;
    }
    if app.vault_open {
        let keys = "p push now · r refresh · esc close";
        let mut rows = vec![app.vault.clone(), String::new()];
        rows.extend(app.vault_info.iter().cloned());
        rows.push(String::new());
        rows.push(String::from(keys));
        let area = f.area();
        let h = (rows.len() as u16 + 2).min(area.height);
        let w = 64.min(area.width);
        let r = Rect {
            x: area.x + (area.width - w) / 2,
            y: area.y + (area.height - h) / 2,
            width: w,
            height: h,
        };
        let keys_y = r.y + 1 + (rows.len() as u16 - 1);
        let st = Style::default().fg(theme::text());
        f.render_widget(Clear, r);
        f.render_widget(BoxFrame::lines("vault", rows).view(st), r);
        crate::mouse::add(r, crate::mouse::Target::Popup);
        let base = r.x + 2;
        for (part, b) in [
            ("p push now", crate::mouse::Button::Push),
            ("r refresh", crate::mouse::Button::Refresh),
            ("esc close", crate::mouse::Button::Close),
        ] {
            if let Some(off) = keys.find(part) {
                let n = part.chars().count() as u16;
                let col = keys[..off].chars().count() as u16;
                let x = base + col;
                if x + n <= r.x + r.width.saturating_sub(2) {
                    crate::mouse::add(
                        Rect::new(x, keys_y, n, 1),
                        crate::mouse::Target::Button(b),
                    );
                }
            }
        }
        return;
    }
    if !app.help || app.open == 0 {
        overlay_list(f, app);
        return;
    }
    let rows: Vec<String> = [
        "f l e j    definition, log, errors, journal",
        "h t        scroll the definition",
        "i          install, stay on the log",
        "enter      edit the file (definition tab)",
        "esc space  close the box",
        "q          quit",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let a = f.area();
    let w = 46u16.min(a.width);
    let h = (rows.len() as u16 + 2).min(a.height);
    let r = ratatui::layout::Rect::new(
        a.x + (a.width - w) / 2,
        a.y + (a.height - h) / 2,
        w,
        h,
    );
    let st = Style::default().fg(theme::text());
    f.render_widget(Clear, r);
    f.render_widget(BoxFrame::lines("keys", rows).view(st), r);
    crate::mouse::add(r, crate::mouse::Target::Popup);
}

fn vault_info() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let g = format!("--git-dir={home}/.local/share/state/vault/vault.git");
    let url = std::process::Command::new("git")
        .arg(&g)
        .args(["remote", "get-url", "backup"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let t = url
        .trim_end_matches(".git")
        .replace("https://", "")
        .replace("git@", "")
        .replace(':', "/");
    let p: Vec<&str> = t.split('/').collect();
    let host = p.first().copied().unwrap_or("");
    let platform = if host.contains("github") {
        "GitHub"
    } else if host.contains("gitlab") {
        "GitLab"
    } else {
        host
    };
    vec![
        format!("platform  {platform}"),
        format!("user      {}", p.get(1).copied().unwrap_or("")),
        format!("repo      {}", p.get(2).copied().unwrap_or("")),
        format!("url       {url}"),
    ]
}

fn overlay_list(f: &mut Frame, app: &App) {    if !app.help {
        return;
    }
    let rows: Vec<String> = [
        "h t        down, up (scroll in box)",
        "g G        top, bottom",
        "s          search, esc ends",
        "enter      open box on definition",
        "  f l e j  def, log, errors, journal",
        "  h t      scroll definition",
        "  enter    edit definition",
        "  esc spc  close box",
        "i          install, opens the log",
        "b          open what is building",
        "v          vault: backup remote",
        "a          update changed here · A install all",
        "l          live build",
        "c          stop build",
        "e          edit definition",
        "o          run the program",
        "r          refresh",
        "q          quit",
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
    crate::mouse::add(r, crate::mouse::Target::Popup);
}

fn open(app: &mut App) {
    let file = app.selected().and_then(|p| {
        app.root.as_ref().map(|r| {
            r.join("state/manifests").join(format!("{}.run", p.name))
        })
    });
    app.edit = file;
}

fn launch(app: &mut App) -> bool {
    if app.running() > 0 {
        app.message = String::from("builds running, open after");
        return false;
    }
    let name = match app.selected() {
        Some(p) => p.name.clone(),
        None => return false,
    };
    let dir = crate::pkgs::data_home()
        .join("state/prefix")
        .join(&name)
        .join("current/bin");
    let mut bins: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect()
        })
        .unwrap_or_default();
    bins.sort();
    let own = std::ffi::OsStr::new(&name);
    if let Some(p) = bins.iter().find(|p| p.file_name() == Some(own)) {
        app.run = Some(p.clone());
        return true;
    }
    match bins.len() {
        0 => app.message = format!("no program in {name}"),
        1 => {
            app.run = bins.pop();
            return true;
        }
        _ => {
            bins.truncate(9);
            let list: Vec<String> = bins
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    let n = p.file_name()?.to_string_lossy();
                    Some(format!("{} {n}", i + 1))
                })
                .collect();
            app.message = format!("open: {}", list.join("  "));
            app.picks = bins;
        }
    }
    false
}
