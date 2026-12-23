mod box_frame;
mod res;
mod build;
mod install;
mod job;
mod defs;
mod modes;
mod journal;
mod views;
mod pkgs;
mod theme;
mod mouse;

use box_frame::{inner, BoxFrame, StatusBar};
use job::Job;
use pkgs::Pkg;
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEventKind, MouseEventKind,
};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Packages,
    Ecosystem,
    System,
    Builds,
    Journal,
    Dev,
}

const SCREENS: [(Screen, &str); 6] = [
    (Screen::Packages, "Critical"),
    (Screen::Ecosystem, "SubNet Ecosystem"),
    (Screen::System, "System Packages"),
    (Screen::Builds, "Builds"),
    (Screen::Journal, "Journal"),
    (Screen::Dev, "Dev"),
];

enum UpdateCheckResult {
    PackageManager(Result<Vec<String>, String>),
    OtherPackages(Result<Vec<String>, String>),
}

fn clip(s: &str, w: usize) -> String {
    s.chars().take(w).collect()
}

fn fit(s: &str, w: usize) -> String {
    let c = clip(s, w);
    format!("{c:<w$}")
}


fn window(sel: usize, rows: usize, len: usize) -> usize {
    sel.saturating_sub(rows / 2).min(len.saturating_sub(rows))
}

fn tail(
    rows: &[String],
    visible: usize,
    up: usize,
    w: usize,
) -> (Vec<String>, usize) {
    let up = up.min(rows.len().saturating_sub(visible));
    let end = rows.len() - up;
    let start = end.saturating_sub(visible);
    let mut shown: Vec<String> =
        rows[start..end].iter().map(|r| clip(r, w)).collect();
    while shown.len() < visible {
        shown.push(String::new());
    }
    (shown, end)
}

struct App {
    screen: Screen,
    root: Option<PathBuf>,
    pkgs: Vec<Pkg>,
    ecosystem_pkgs: Vec<Pkg>,
    system_pkgs: Vec<Pkg>,
    loading: Option<Receiver<Vec<String>>>,
    sel: usize,
    filter: String,
    typing: bool,
    cmd: Option<String>,
    last: String,
    help: bool,
    g: bool,
    peek: (String, usize),
    peek_max: std::cell::Cell<usize>,
    edit: Option<PathBuf>,
    run: Option<PathBuf>,
    picks: Vec<PathBuf>,
    jobs: Vec<Job>,
    job: usize,
    scroll: usize,
    expanded: bool,
    asked: bool,
    stop_armed: bool,
    message: String,
    journal_name: String,
    entries: Vec<journal::Entry>,
    jsel: usize,
    dev_cmd: String,
    dev_lines: Vec<String>,
    dev_rx: Option<Receiver<Vec<String>>>,
    upd: Vec<String>,
    upd_rx: Option<Receiver<UpdateCheckResult>>,
    vault: String,
    vault_rx: Option<Receiver<Vec<String>>>,
    signs: std::collections::HashMap<String, String>,
    signs_rx: Option<Receiver<Vec<String>>>,
    pm_update_prompt: bool,
    pm_update_dismissed: bool,
    pm_update_deadline: Option<Instant>,
    relaunch_name: Option<String>,
    vault_open: bool,
    vault_info: Vec<String>,
    queue: Vec<String>,
    open: u8,
    open_at: Option<Instant>,
    dev_log: Vec<String>,
    hist: Vec<views::Hist>,
    engine: bool,
    focus: Option<mouse::Target>,
}

impl App {
    fn new() -> App {
        App {
            screen: Screen::Packages,
            root: pkgs::root(),
            pkgs: Vec::new(),
            ecosystem_pkgs: Vec::new(),
            system_pkgs: Vec::new(),
            loading: None,
            sel: 0,
            filter: String::new(),
            typing: false,
            cmd: None,
            last: String::new(),
            help: false,
            g: false,
            peek: (String::new(), 0),
            peek_max: Default::default(),
            edit: None,
            run: None,
            picks: Vec::new(),
            jobs: Vec::new(),
            job: 0,
            scroll: 0,
            expanded: false,
            asked: false,
            stop_armed: false,
            message: String::new(),
            journal_name: String::new(),
            entries: Vec::new(),
            jsel: 0,
            dev_cmd: String::new(),
            dev_lines: Vec::new(),
            dev_rx: None,
            upd: Vec::new(),
            upd_rx: None,
            vault: String::new(),
            vault_rx: None,
            signs: std::collections::HashMap::new(),
            signs_rx: None,
            pm_update_prompt: false,
            pm_update_dismissed: false,
            pm_update_deadline: None,
            relaunch_name: None,
            vault_open: false,
            vault_info: Vec::new(),
            queue: Vec::new(),
            open: 0,
            open_at: None,
            dev_log: Vec::new(),
            hist: Vec::new(),
            engine: false,
            focus: None,
        }
    }

    fn visible(&self) -> Vec<usize> {
        modes::matches(self.active_pkgs(), &self.filter)
    }

    fn active_pkgs(&self) -> &[Pkg] {
        match self.screen {
            Screen::Ecosystem => &self.ecosystem_pkgs,
            Screen::System => &self.system_pkgs,
            _ => &self.pkgs,
        }
    }

    fn package_screen(&self) -> bool {
        matches!(self.screen, Screen::Packages | Screen::Ecosystem | Screen::System)
    }

    fn running(&self) -> usize {
        self.jobs.iter().filter(|j| j.status.is_none()).count()
    }

    fn selected(&self) -> Option<&Pkg> {
        let v = self.visible();
        v.get(self.sel).map(|i| &self.active_pkgs()[*i])
    }

    fn clamp(&mut self) {
        let n = self.visible().len();
        if self.sel >= n {
            self.sel = n.saturating_sub(1);
        }
    }

    fn refresh_status(&mut self) {
        if let Some(root) = &self.root {
            self.pkgs = pkgs::status(root, false);
            self.ecosystem_pkgs = pkgs::status(root, true);
            self.system_pkgs = pkgs::system_status(root);
        } else {
            self.pkgs.clear();
            self.ecosystem_pkgs.clear();
            self.system_pkgs.clear();
        }
        self.loading = None;
        self.clamp();
    }

    fn refresh_dev(&mut self, cmd: &str) {
        self.dev_cmd = cmd.to_string();
        self.dev_lines.clear();
        let argv = vec![String::from("console-entry"), cmd.to_string()];
        self.dev_rx = Some(build::capture(argv));
        self.dev_log = pkgs::dev_log();
    }

    fn refresh_upd(&mut self) {
        let mut seen = std::collections::HashSet::new();
        let all: Vec<Pkg> = self
            .pkgs
            .iter()
            .chain(&self.ecosystem_pkgs)
            .chain(&self.system_pkgs)
            .filter(|pkg| seen.insert(pkg.name.clone()))
            .map(|pkg| Pkg {
                name: pkg.name.clone(),
                state: pkg.state.clone(),
            })
            .collect();
        let (package_manager, other_packages): (Vec<Pkg>, Vec<Pkg>) =
            all.into_iter().partition(|pkg| {
                pkg.name == "runpm"
            });
        self.upd.clear();
        self.upd_rx = None;
        let Some(root) = self.root.clone() else {
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        self.upd_rx = Some(receiver);
        std::thread::spawn(move || {
            let result = pkgs::changed_packages(&root, &package_manager)
                .map_err(|error| error.to_string());
            if sender.send(UpdateCheckResult::PackageManager(result)).is_ok() {
                let result = pkgs::changed_packages(&root, &other_packages)
                    .map_err(|error| error.to_string());
                let _ = sender.send(UpdateCheckResult::OtherPackages(result));
            }
        });
    }

    fn update_check_finished(&mut self) {
        if !self.pm_update_dismissed
            && self
                .upd
                .iter()
                .any(|name| name == "runpm")
        {
            self.pm_update_prompt = true;
            self.pm_update_deadline =
                Some(Instant::now() + Duration::from_secs(5));
        }
    }

    fn refresh_vault(&mut self) {
        let argv = vec![
            String::from("console-entry"),
            String::from("vault"),
        ];
        self.vault_rx = Some(build::capture(argv));
        self.signs_rx = Some(build::capture(vec![
            String::from("console-entry"),
            String::from("gitsigns"),
        ]));
    }

    fn update_all(&mut self) {
        if self.upd_rx.is_some() {
            self.message = String::from("still checking for changes");
            return;
        }
        let visible_names: std::collections::HashSet<&str> =
            self.active_pkgs().iter().map(|pkg| pkg.name.as_str()).collect();
        let queue: Vec<String> = self
            .upd
            .iter()
            .filter(|name| visible_names.contains(name.as_str()))
            .cloned()
            .collect();
        if queue.is_empty() {
            self.message = String::from("nothing changed");
            return;
        }
        self.queue = queue;
        let n = self.queue.remove(0);
        let before = self.jobs.len();
        self.start_job("dev", &n);
        if self.jobs.len() == before {
            self.queue.clear();
        }
    }

    fn install_all(&mut self) {
        self.queue = self
            .active_pkgs()
            .iter()
            .map(|pkg| pkg.name.clone())
            .collect();
        if self.queue.is_empty() {
            self.message = String::from("no packages in this tab");
            return;
        }
        let n = self.queue.remove(0);
        let before = self.jobs.len();
        self.start_job("dev", &n);
        if self.jobs.len() == before {
            self.queue.clear();
        }
    }

    fn confirm_pm_update(&mut self) {
        let packages: Vec<String> = self
            .upd
            .iter()
            .filter(|name| name.as_str() == "runpm")
            .cloned()
            .collect();
        if packages.is_empty() {
            self.pm_update_prompt = false;
            self.pm_update_dismissed = true;
            self.pm_update_deadline = None;
            return;
        }
        self.pm_update_prompt = false;
        self.pm_update_dismissed = true;
        self.pm_update_deadline = None;
        self.relaunch_name = packages.last().cloned();
        self.queue = packages;
        let first = self.queue.remove(0);
        self.focus_package(&first);
        self.close_pane();
        let before = self.jobs.len();
        self.start_job("dev", &first);
        if self.jobs.len() > before {
            self.open_pane(1);
        } else {
            self.queue.clear();
            self.relaunch_name = None;
        }
    }

    fn jump_building(&mut self) {
        let vis = self.visible();
        let busy: Vec<usize> = vis
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                self.jobs.iter().any(|j| {
                    j.name == self.active_pkgs()[**i].name && j.status.is_none()
                })
            })
            .map(|(pos, _)| pos)
            .collect();
        if busy.is_empty() {
            self.message = String::from("nothing is building");
            return;
        }
        self.sel = busy
            .iter()
            .copied()
            .find(|p| *p > self.sel)
            .unwrap_or(busy[0]);
    }

    fn edit_selected(&mut self) {
        let f = self.selected().and_then(|pkg| {
            self.root.as_ref().and_then(|root| {
                if self.screen == Screen::System {
                    pkgs::system_manifest_path(root, &pkg.name)
                } else {
                    pkgs::manifest_path(root, &pkg.name, self.screen == Screen::Ecosystem)
                }
            })
        });
        self.edit = f;
    }

    fn focus_package(&mut self, name: &str) {
        self.screen = Screen::Ecosystem;
        self.filter.clear();
        self.typing = false;
        let selected = self
            .visible()
            .iter()
            .position(|index| self.ecosystem_pkgs[*index].name == name)
            .unwrap_or(0);
        self.sel = selected;
        self.clamp();
    }

    fn open_pane(&mut self, p: u8) {
        if p == 3 {
            let nm = self
                .selected()
                .map(|x| x.name.clone())
                .unwrap_or_default();
            self.hist = views::load_history(&nm);
            self.engine = false;
            self.jsel = 0;
        }
        if self.open == 0 {
            self.open_at = Some(Instant::now());
        }
        self.open = p;
    }

    fn close_pane(&mut self) {
        self.open = 0;
        self.open_at = None;
    }

    fn enter_pane(&mut self) {
        let name = self.selected().map(|p| p.name.clone());
        let bad = match name {
            Some(n) => self
                .jobs
                .iter()
                .rev()
                .find(|j| j.name == n)
                .map_or(false, |j| {
                    matches!(j.status, Some(c) if c != 0)
                }),
            None => return,
        };
        let nm = self.selected().map(|p| p.name.clone());
        let run = self
            .jobs
            .iter()
            .any(|j| Some(&j.name) == nm.as_ref() && j.status.is_none());
        self.open_pane(if bad || run { 1 } else { 4 });
    }

    fn stop_selected(&mut self) {
        let name = self.selected().map(|p| p.name.clone());
        if let Some(n) = name {
            self.queue.clear();
            for j in self.jobs.iter_mut() {
                if j.name == n && j.status.is_none() {
                    j.stop();
                }
            }
        }
    }

    fn reload_journal(&mut self) {
        let (name, entries) = journal::load();
        self.journal_name = name;
        self.entries = entries;
        self.jsel = journal::visible(&self.entries).len().saturating_sub(1);
    }

    fn goto(&mut self, s: Screen) {
        self.screen = s;
        if s == Screen::Journal {
            self.reload_journal();
        }
        if s == Screen::Dev {
            self.refresh_dev("deverrors");
        }
        if s == Screen::Builds {
            self.refresh_upd();
        }
    }

    fn start_job(&mut self, verb: &str, name: &str) {
        if self.jobs.iter().any(|j| j.name == name && j.status.is_none()) {
            self.message = format!("{name} is already building");
            return;
        }
        match Job::start(verb, name) {
            Ok(j) => {
                self.jobs.push(j);
                self.job = self.jobs.len() - 1;
                self.scroll = 0;
            }
            Err(e) => self.message = e,
        }
    }

    fn build_selected(&mut self, verb: &str) {
        let name = self.selected().map(|p| p.name.clone());
        if let Some(n) = name {
            self.start_job(verb, &n);
        }
    }


    fn status_bar(&self) -> StatusBar {
        let mut spans: Vec<Span<'static>> = Vec::new();
        for (s, name) in SCREENS.iter() {
            let t = name.to_string();
            if *s == self.screen {
                let bold = Style::default().add_modifier(Modifier::BOLD);
                spans.push(Span::styled(format!("● {t}  "), bold));
            } else {
                spans.push(Span::raw(format!("○ {t}  ")));
            }
        }
        let vis = self.visible().len();
        let label = match self.screen {
            Screen::Packages => {
                let f = if self.filter.is_empty() { "all" } else { &self.filter };
                format!("Critical [{f}] · {vis}/{}", self.pkgs.len())
            }
            Screen::Ecosystem => {
                let f = if self.filter.is_empty() { "all" } else { &self.filter };
                format!("SubNet Ecosystem [{f}] · {vis}/{}", self.ecosystem_pkgs.len())
            }
            Screen::System => {
                let f = if self.filter.is_empty() { "all" } else { &self.filter };
                format!("System Packages [{f}] · {vis}/{}", self.system_pkgs.len())
            }
            Screen::Builds => format!("builds · {} running", self.running()),
            Screen::Journal => format!("journal · {}", self.journal_name),
            Screen::Dev => String::from("dev mode"),
        };
        let bottom = if self.message.is_empty() {
            pkgs::counts(self.active_pkgs())
        } else {
            self.message.clone()
        };
        let dot = if self.running() > 0 { "● " } else { "" };
        StatusBar {
            top_title: format!("{dot}runpm"),
            top: vec![Line::from(spans)],
            label,
            bottom: vec![Line::from(bottom)],
        }
    }
}

fn spin(tick: usize) -> &'static str {
    const S: [&str; 10] =
        ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    S[tick % 10]
}

fn pane_lines(app: &App, name: &str) -> Vec<String> {
    let job = app.jobs.iter().rev().find(|j| j.name == name);
    let mut v: Vec<String> = match job {
        Some(j) => j.lines.iter().map(|l| l.1.clone()).collect(),
        None => {
            let p = std::env::temp_dir()
                .join(format!("runpm-{name}.log"));
            std::fs::read_to_string(p)
                .map(|t| {
                    t.lines().map(String::from).collect::<Vec<String>>()
                })
                .unwrap_or_default()
        }
    };
    if v.is_empty() {
        v.push(String::from("no build output yet"));
    }
    v
}

fn draw_open(f: &mut Frame, app: &App, area: Rect, name: &str) {
    views::open(f, app, area, name);
}

#[allow(dead_code)]
fn draw_open_prev(f: &mut Frame, app: &App, area: Rect, name: &str) {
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
    let tabs = [
        (4u8, "definition"),
        (1, "log"),
        (2, "errors"),
        (3, "journal"),
    ];
    let line = tabs
        .iter()
        .map(|(k, n)| {
            if *k == app.open {
                format!("● {n}")
            } else {
                format!("  {n}")
            }
        })
        .collect::<Vec<String>>()
        .join("   ");
    let title = if missing {
        format!("{name} · not installed")
    } else {
        name.to_string()
    };
    let tw = area.width.saturating_sub(4) as usize;
    f.render_widget(
        BoxFrame::lines(&title, vec![clip(&line, tw)]).view(frame),
        tabs_r,
    );
    if h < th + 3 {
        return;
    }
    let content = Rect::new(area.x, area.y + th, area.width, h - th);
    match app.open {
        1 => {
            let lines = pane_lines(app, name);
            let w = content.width.saturating_sub(4) as usize;
            let rows = content.height.saturating_sub(2) as usize;
            let (shown, _) = tail(&lines, rows, 0, w);
            f.render_widget(
                BoxFrame::lines("log", shown).view(text),
                content,
            );
        }
        2 => draw_dev(f, app, content),
        4 => defs::draw_full(f, app, content, name),
        _ => draw_journal(f, app, content),
    }
}

#[allow(dead_code)]
fn draw_open_old(f: &mut Frame, app: &App, area: Rect, name: &str) {
    let text = Style::default().fg(theme::text());
    let dim = Style::default().fg(theme::dim());
    let full = area.height;
    let h = match app.open_at {
        Some(t) => {
            ((t.elapsed().as_millis() / 15) as u16 + 3).min(full)
        }
        None => full,
    }
    .max(3);
    let r = Rect::new(area.x, area.y, area.width, h);
    let kind = ["", "log", "errors", "journal", "definition"][app.open as usize % 5];
    let title = format!("{name} · {kind}");
    let missing = app
        .pkgs
        .iter()
        .any(|p| p.name == name && p.state.contains("not installed"));
    let (title, frame) = if missing {
        (
            format!("{title} · not installed"),
            Style::default().fg(theme::error()),
        )
    } else {
        (title, text)
    };
    f.render_widget(BoxFrame::empty(&title).view(frame), r);
    let inn = inner(r);
    if inn.height < 3 || inn.width < 8 {
        return;
    }
    let content = Rect::new(inn.x, inn.y, inn.width, inn.height - 1);
    let hint = clip(
        "f def  l log  e err  j journal  h t scroll  i install  enter edit",
        inn.width as usize,
    );
    f.buffer_mut()
        .set_string(inn.x, inn.y + inn.height - 1, hint, dim);
    match app.open {
        1 => {
            let lines = pane_lines(app, name);
            let w = content.width.saturating_sub(4) as usize;
            let rows = content.height.saturating_sub(2) as usize;
            let (shown, _) = tail(&lines, rows, 0, w);
            f.render_widget(
                BoxFrame::lines("log", shown).view(text),
                content,
            );
        }
        2 => draw_dev(f, app, content),
        4 => defs::draw_full(f, app, content, name),
        _ => draw_journal(f, app, content),
    }
}

#[allow(dead_code)]
fn draw_help(f: &mut Frame, area: Rect) {
    let text = Style::default().fg(theme::text());
    let w = area.width.saturating_sub(4) as usize;
    let rows: Vec<String> = [
        "h / down    next package",
        "t / up      previous package",
        "g / G       first / last",
        "/           search",
        "enter       open box (log, errors, journal)",
        "  l e j     switch to log, errors, journal",
        "  esc       close box",
        "d           dev build selected",
        "l           live build selected",
        "c           stop build",
        "a           update changed packages · A install all",
        "r           refresh status",
        "q           quit",
        "?           this help (any key closes)",
    ]
    .iter()
    .map(|l| clip(l, w))
    .collect();
    f.render_widget(BoxFrame::lines("keys", rows).view(text), area);
}

fn built_info(name: &str) -> Option<String> {
    let d = pkgs::data_home()
        .join("state/prefix")
        .join(name)
        .join("current");
    let age = std::fs::metadata(&d)
        .and_then(|m| m.modified())
        .ok()?
        .elapsed()
        .ok()?
        .as_secs();
    let a = if age < 3600 {
        format!("{} min", age / 60)
    } else if age < 86400 {
        format!("{}h", age / 3600)
    } else {
        format!("{}d", age / 86400)
    };
    let n = std::fs::read_dir(d.join("bin"))
        .map(|r| r.flatten().count())
        .unwrap_or(0);
    let b = if n == 1 { "binary" } else { "binaries" };
    Some(format!("built {a} ago · {n} {b}"))
}

fn draw_pkgs(f: &mut Frame, app: &App, area: Rect, tick: usize) {
    let text = Style::default().fg(theme::text());
    let mut names: Vec<String> = Vec::new();
    if app.open == 0 {
        for j in app.jobs.iter().filter(|j| j.status.is_none()) {
            if !names.contains(&j.name) {
                names.push(j.name.clone());
            }
        }
    }
    if true || names.is_empty() || area.height < 8 {
        draw_pkgs_list(f, app, area, tick);
        return;
    }
    let w = area.width.saturating_sub(4) as usize;
    let sel = app.selected().map(|p| p.name.clone());
    let mut rows: Vec<String> = Vec::new();
    for n in names.iter().take(4) {
        let j = match app
            .jobs
            .iter()
            .rev()
            .find(|j| &j.name == n && j.status.is_none())
        {
            Some(j) => j,
            None => continue,
        };
        let mark = if sel.as_ref() == Some(n) { "▸ " } else { "  " };
        let a = format!(
            "{mark}{n}  {:02}:{:02} · {} crates",
            j.secs / 60,
            j.secs % 60,
            j.crates
        );
        rows.push(clip(&a, w));
        rows.push(clip(&format!("    now  {}", j.current), w));
    }
    let h = (rows.len() as u16 + 2).min(area.height / 2).max(3);
    rows.truncate(h as usize - 2);
    let list_a = Rect::new(area.x, area.y, area.width, area.height - h);
    let box_a =
        Rect::new(area.x, area.y + area.height - h, area.width, h);
    draw_pkgs_list(f, app, list_a, tick);
    let t = format!("building {}", spin(tick));
    f.render_widget(BoxFrame::lines(&t, rows).view(text), box_a);
}

fn summary_of(app: &App, name: &str) -> Option<String> {
    let f = pkgs::manifest_path(
        app.root.as_ref()?,
        name,
        app.screen == Screen::Ecosystem,
    )?;
    let s = std::fs::read_to_string(f).ok()?;
    let mut lines = s.lines().map(str::trim);
    if lines.any(|l| l == "summary start") {
        let t: Vec<&str> = lines
            .take_while(|l| {
                *l != "summary end" && *l != "contract start"
            })
            .filter(|l| !l.is_empty() && !l.starts_with("name: "))
            .collect();
        return Some(t.join(" "));
    }
    s.lines()
        .find_map(|l| l.trim().strip_prefix("(summary \""))
        .and_then(|r| r.split('"').next())
        .map(String::from)
}

fn draw_pkgs_list(f: &mut Frame, app: &App, area: Rect, tick: usize) {
    let text = Style::default().fg(theme::text());
    let vis = app.visible();
    let w = area.width.saturating_sub(4) as usize;
    if vis.is_empty() {
        let m = if app.loading.is_some() {
            "loading status..."
        } else {
            "no packages"
        };
        let rows = vec![m.to_string()];
        let title = if app.screen == Screen::Ecosystem {
            "SubNet Ecosystem"
        } else {
            "System Packages"
        };
        f.render_widget(BoxFrame::lines(title, rows).view(text), area);
        return;
    }
    let sel = app.sel.min(vis.len() - 1);
    if app.open != 0 {
        draw_open(f, app, area, &app.active_pkgs()[vis[sel]].name);
        return;
    }
    mouse::add(
        area,
        mouse::Target::Scroll(mouse::ScrollArea::Packages),
    );
    let mut boxes: Vec<(String, Vec<String>, Style)> = Vec::new();
    let mut edges: Vec<(&'static str, Option<mouse::Target>)> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    for (pos, idx) in vis.iter().enumerate() {
        let p = &app.active_pkgs()[*idx];
        let changed =
            app.upd.contains(&p.name) || app.queue.contains(&p.name);
        let job = app.jobs.iter().rev().find(|j| j.name == p.name);
        let mut st = text;
        if p.state.contains("fail") {
            st = Style::default().fg(theme::error());
        } else if p.state.contains("not installed") {
            st = Style::default().fg(theme::error());
        }
        let busy = matches!(job, Some(j) if j.status.is_none());
        let shown = match p.state.rsplit_once('-') {
            Some((v, h))
                if h.len() == 12
                    && h.chars().all(|c| c.is_ascii_hexdigit()) =>
            {
                v.to_string()
            }
            _ => p.state.clone(),
        };
        let mut rows = Vec::new();
        if !shown.chars().all(|c| c.is_ascii_digit() || c == '.') {
            rows.push(clip(&shown, w));
        }
        if p.state.contains("not installed") {
            rows = vec![clip("not installed · i installs", w)];
        } else {
            if let Some(b) = built_info(&p.name) {
                rows.push(clip(&b, w));
            }
        }
        if let Some(j) = job {
            match j.status {
                None => {
                    let a = format!(
                        "building {}  {:02}:{:02} · {} crates",
                        spin(tick),
                        j.secs / 60,
                        j.secs % 60,
                        j.crates
                    );
                    rows = vec![
                        clip(&a, w),
                        clip(&format!("now  {}", j.current), w),
                    ];
                    let n = j.lines.len();
                    for l in &j.lines[n.saturating_sub(2)..] {
                        rows.push(clip(&l.1, w));
                    }
                    st = text;
                }
                Some(c) if c != 0 => {
                    let err = j
                        .lines
                        .iter()
                        .rev()
                        .find(|l| l.1.contains("error"))
                        .map(|l| l.1.clone())
                        .unwrap_or_default();
                    rows = vec![
                        clip(&format!("build failed, exit {c}"), w),
                        clip(&err, w),
                        clip("enter opens errors", w),
                    ];
                    st = Style::default().fg(theme::error());
                }
                _ => {}
            }
        }
        if job.map_or(true, |j| j.status == Some(0)) {
            if let Some(d) = summary_of(app, &p.name) {
                rows.insert(0, clip(&d, w));
            }
        }
        let mark = if pos == sel { "▸ " } else { "  " };
        let title = if changed {
            format!("{mark}{}", p.name)
        } else {
            format!("{mark}{}", p.name)
        };
        let title = if busy {
            format!("{title} {}", spin(tick))
        } else {
            title
        };
        if pos == sel {
            st = st.add_modifier(Modifier::BOLD);
        }
        let not_installed = p.state.contains("not installed");
        edges.push(if changed && !busy {
            ("⟳ update needed", Some(mouse::Target::UpdateRow(pos)))
        } else if not_installed && !busy {
            ("i install", Some(mouse::Target::UpdateRow(pos)))
        } else if pos == sel {
            (
                "enter open",
                Some(mouse::Target::Button(mouse::Button::Open)),
            )
        } else {
            ("", None)
        });
        let tag = match app.signs.get(&p.name).map(|s| s.as_str()) {
            Some("pushed") => "✓ pushed",
            Some("unpushed") => "↑ not pushed",
            Some("modified") => "± modified",
            Some("untracked") => "∅ not tracked",
            _ => "",
        };
        tags.push(tag.to_string());
        boxes.push((title, rows, st));
    }
    let hidden: Vec<bool> = vis
        .iter()
        .map(|i| {
            app.jobs
                .iter()
                .any(|j| j.name == app.active_pkgs()[*i].name && j.status.is_none())
        })
        .collect();
    let hs: Vec<u16> = boxes
        .iter()
        .enumerate()
        .map(|(k, b)| {
            if hidden[k] { 0 } else { b.1.len() as u16 + 2 }
        })
        .collect();
    let mut start = 0usize;
    while start < sel {
        let need: u16 = hs[start..=sel].iter().sum();
        if need <= area.height {
            break;
        }
        start += 1;
    }
    let mut y = area.y;
    for i in start..boxes.len() {
        if hs[i] == 0 {
            continue;
        }
        if y + hs[i] > area.y + area.height {
            break;
        }
        let r = Rect::new(area.x, y, area.width, hs[i]);
        let t = if tags[i].is_empty() {
            boxes[i].0.to_string()
        } else {
            let g = tags[i].trim_start_matches(
                |c: char| !c.is_alphabetic());
            format!("{} │ vault status: {}", boxes[i].0, g)
        };
        mouse::add(r, mouse::Target::Package(i));
        let mut b = BoxFrame::lines(t.trim_start(), boxes[i].1.clone());
        if !edges[i].0.is_empty() {
            b = b.right(edges[i].0);
            if let (Some(e), Some(t)) =
                (mouse::edge_right(r, edges[i].0), edges[i].1)
            {
                mouse::add(e, t);
            }
        }
        f.render_widget(b.view(boxes[i].2), r);
        y += hs[i];
    }
}

type CoreSnap = (
    Instant,
    std::collections::HashMap<u64, u64>,
    f64,
    Vec<f64>,
);
static LAST: std::sync::Mutex<Option<CoreSnap>> =
    std::sync::Mutex::new(None);

fn ncores() -> usize {
    std::fs::read_to_string("/sys/devices/system/cpu/present")
        .ok()
        .and_then(|t| t.trim().split('-').last().map(String::from))
        .and_then(|x| x.parse::<usize>().ok())
        .map(|x| x + 1)
        .unwrap_or(1)
}

fn snap() -> std::collections::HashMap<u64, (u64, usize)> {
    let mut m = std::collections::HashMap::new();
    let procs = match std::fs::read_dir("/proc") {
        Ok(r) => r,
        Err(_) => return m,
    };
    for p in procs.flatten() {
        let name = p.file_name().to_string_lossy().to_string();
        if !name.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let tasks = match std::fs::read_dir(format!("/proc/{name}/task")) {
            Ok(t) => t,
            Err(_) => continue,
        };
        for t in tasks.flatten() {
            let tn = t.file_name().to_string_lossy().to_string();
            let txt = match std::fs::read_to_string(
                format!("/proc/{name}/task/{tn}/stat"),
            ) {
                Ok(x) => x,
                Err(_) => continue,
            };
            let i = match txt.rfind(')') {
                Some(i) => i,
                None => continue,
            };
            let f: Vec<&str> = txt[i + 1..].split_whitespace().collect();
            if f.len() < 37 {
                continue;
            }
            let ticks = f[11].parse::<u64>().unwrap_or(0)
                + f[12].parse::<u64>().unwrap_or(0);
            let core = f[36].parse::<usize>().unwrap_or(0);
            if let Ok(id) = tn.parse::<u64>() {
                m.insert(id, (ticks, core));
            }
        }
    }
    m
}

fn core_load(n: usize) -> (f64, Vec<f64>) {
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if let Some((t, _, b, v)) = g.as_ref() {
        if now.duration_since(*t).as_millis() < 900 {
            return (*b, v.clone());
        }
    }
    let cur = snap();
    let mut per = vec![0.0f64; n];
    let mut tot = 0.0f64;
    if let Some((t, prev, _, _)) = g.as_ref() {
        let dt = now.duration_since(*t).as_secs_f64().max(0.1);
        for (tid, (ticks, core)) in cur.iter() {
            if let Some(p) = prev.get(tid) {
                let d = ticks.saturating_sub(*p) as f64 / 100.0 / dt;
                tot += d;
                if *core < n {
                    per[*core] += d;
                }
            }
        }
    }
    let ticks: std::collections::HashMap<u64, u64> =
        cur.iter().map(|(k, v)| (*k, v.0)).collect();
    *g = Some((now, ticks, tot, per.clone()));
    (tot, per)
}

fn core_line() -> String {
    let n = ncores();
    let (_, per) = core_load(n);
    let bars = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let s: String = per
        .iter()
        .map(|x| bars[(x.min(1.0) * 7.0).round() as usize])
        .collect();
    format!("per core  {s}")
}

fn sys_line() -> String {
    let mem =
        std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kb = |k: &str| -> f64 {
        mem.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    let g = |x: f64| x / 1048576.0;
    let rt = kb("MemTotal:");
    let ru = rt - kb("MemAvailable:");
    let st = kb("SwapTotal:");
    let su = st - kb("SwapFree:");
    let n = std::fs::read_to_string("/sys/devices/system/cpu/present")
        .ok()
        .and_then(|t| {
            t.trim().split('-').last().map(String::from)
        })
        .and_then(|x| x.parse::<usize>().ok())
        .map(|x| x + 1)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        });
    let (busy, _per) = core_load(n);
    format!(
        "cores {busy:.1}/{n} · cpu {}% · ram {:.1}/{:.1}G · swap {:.1}/{:.1}G",
        (busy * 100.0 / n as f64) as u32,
        g(ru),
        g(rt),
        g(su),
        g(st)
    )
}

fn footer(
    app: &App,
    tick: usize,
    w: usize,
) -> (String, Vec<String>) {
    let mut rows: Vec<String> = Vec::new();
    let title: String;
    if !app.message.is_empty() {
        rows.push(clip(&app.message, w));
    }
    let run: Vec<&Job> =
        app.jobs.iter().filter(|j| j.status.is_none()).collect();
    if app.upd_rx.is_some() && run.is_empty() {
        title = String::from("status");
        rows.push(clip(&pkgs::counts(app.active_pkgs()), w));
    } else if !run.is_empty() {
        title = format!("building {}", spin(tick));
        for j in run.iter().take(2) {
            let a = format!(
                "{}  {:02}:{:02} · {} crates",
                j.name,
                j.secs / 60,
                j.secs % 60,
                j.crates
            );
            rows.push(clip(&a, w));
        }
        let q = app.queue.len();
        if q > 0 {
            rows.push(clip(&format!("{q} queued"), w));
        }
    } else if !app.upd.is_empty() {
        title = format!("{} changed", app.upd.len());
        let names: Vec<String> = app.upd.iter().cloned().collect();
        rows.push(clip(&names.join(", "), w));
        rows.push(clip("a update changed · A install all · i install selected", w));
    } else {
        title = String::from("status");
        let c = format!("{} · all current", pkgs::counts(app.active_pkgs()));
        rows.push(clip(&c, w));
    }
    rows.push(String::new());
    (title, rows)
}

fn edges() -> (String, String) {
    let s = sys_line();
    let p: Vec<&str> = s.split(" · ").collect();
    let bars = core_line().replace("per core", "");
    let bars = bars.trim().to_string();
    if p.len() < 4 {
        return (s.clone(), bars);
    }
    (
        format!("{} {} · {}", p[0], bars,
            p[1..].join(" · ")),
        String::new(),
    )
}

fn draw_footer(f: &mut Frame, app: &App, body: Rect, tick: usize) {
    let text = Style::default().fg(theme::text());
    let inn = inner(body);
    let w = inn.width.saturating_sub(4) as usize;
    let (title, rows) = footer(app, tick, w);
    let row_count = rows.len() as u16;
    let h = (rows.len() as u16 + 2).min(inn.height);
    let r = Rect::new(inn.x, inn.y + inn.height - h, inn.width, h);
    let busy = app.jobs.iter().any(|j| j.status.is_none());
    let (right, bottom) = if busy {
        (edges().0, app.vault.clone())
    } else {
        (String::new(), app.vault.clone())
    };
    let bx = BoxFrame::lines(&title, rows).right(&right).bottom(&bottom);
    f.render_widget(bx.view(text), r);
    mouse::add(r, mouse::Target::Footer);
    if h == row_count + 2 {
        let by = r.y + row_count;
        mouse::footer_buttons(
            app,
            f.buffer_mut(),
            r.x + 2,
            by,
            r.width.saturating_sub(4),
        );
    }
    if r.width > 40 {
        let (t, st) = if app.upd_rx.is_some() {
            (format!("┤ checking updates {} ├", spin(tick)), text)
        } else if !app.upd.is_empty() {
            (
                String::from("┤ ⟳ updates needed ├"),
                Style::default().fg(theme::error()),
            )
        } else {
            return;
        };
        let n = t.chars().count() as u16;
        let x = r.x + (r.width.saturating_sub(n)) / 2;
        let y = r.y + r.height - 1;
        f.buffer_mut().set_string(x, y, t, st);
    }
}

fn draw(f: &mut Frame, app: &App, tick: usize) {
    mouse::reset();
    let body = f.area();
    let text = Style::default().fg(theme::text());
    let tabs = SCREENS
        .iter()
        .map(|(screen, label)| {
            let marker = if *screen == app.screen { "●" } else { "○" };
            format!("{marker} {label}")
        })
        .collect::<Vec<_>>()
        .join("  ");
    let tab = if app.running() > 0 {
        format!("{tabs} {}", spin(tick))
    } else {
        tabs
    };
    f.render_widget(BoxFrame::empty(&tab).view(text), body);
    let mut content = inner(body);
    let fw = content.width.saturating_sub(4) as usize;
    let fh = footer(app, tick, fw).1.len() as u16 + 2;
    content.height = content.height.saturating_sub(fh);
    if content.width < 8 || content.height < 3 {
        return;
    }
    match app.screen {
        Screen::Packages => draw_pkgs(f, app, content, tick),
        Screen::Ecosystem => draw_pkgs(f, app, content, tick),
        Screen::System => draw_pkgs(f, app, content, tick),
        Screen::Builds => draw_builds(f, app, content, tick),
        Screen::Journal => draw_journal(f, app, content),
        Screen::Dev => draw_dev(f, app, content),
    }
    draw_footer(f, app, body, tick);
    return;
    #[allow(unreachable_code)]
    let first = if app.message.is_empty() {
        pkgs::counts(app.active_pkgs())
    } else {
        app.message.clone()
    };
    let mut parts: Vec<String> = vec![first];
    if app.upd_rx.is_some() {
        parts.push(format!("checking for changes {}", spin(tick)));
    } else if app.running() > 0 {
        let n = app.queue.len();
        let q = if n > 0 {
            format!(" · {n} queued")
        } else {
            String::new()
        };
        parts.push(format!("building{q} · c stops"));
    } else if !app.upd.is_empty() {
        parts.push(format!(
            "{} changed · u updates all",
            app.upd.len()
        ));
    }
    let mut line = String::from("─");
    for p in &parts {
        line.push_str(&format!("┤ {p} ├─"));
    }
    let room = body.width.saturating_sub(2) as usize;
    let line: String = line.chars().take(room).collect();
    f.buffer_mut().set_string(
        body.x + 1,
        body.y + body.height - 1,
        line,
        text,
    );
}

#[allow(dead_code)]
fn draw_old(f: &mut Frame, app: &App, tick: usize) {
    let area = f.area();
    let bar = app.status_bar();
    let bar_h = bar.height().min(area.height);
    let [foot, body] =
        Layout::vertical([Constraint::Length(bar_h), Constraint::Min(0)])
            .areas(area);
    let text = Style::default().fg(theme::text());
    f.render_widget(bar.view(text), foot);
    let name = SCREENS
        .iter()
        .find(|(s, _)| *s == app.screen)
        .map(|(_, n)| *n)
        .unwrap_or("");
    f.render_widget(BoxFrame::empty(name).view(text), body);
    let content = inner(body);
    if content.width < 8 || content.height < 3 {
        return;
    }
    match app.screen {
        Screen::Packages => {
            let rest = draw_changed(f, app, content, tick);
            defs::draw(f, app, rest)
        }
        Screen::Ecosystem => {
            let rest = draw_changed(f, app, content, tick);
            defs::draw(f, app, rest)
        }
        Screen::System => {
            let rest = draw_changed(f, app, content, tick);
            defs::draw(f, app, rest)
        }
        Screen::Builds => draw_builds(f, app, content, tick),
        Screen::Journal => draw_journal(f, app, content),
        Screen::Dev => draw_dev(f, app, content),
    }
}


fn draw_changed(f: &mut Frame, app: &App, area: Rect, tick: usize) -> Rect {
    let text = Style::default().fg(theme::text());
    if app.upd.is_empty()
        && app.queue.is_empty()
        && app.upd_rx.is_none()
    {
        area
    } else {
        let h = (app.upd.len() + app.queue.len())
            .clamp(1, 6) as u16 + 2;
        let [top, rest] = Layout::vertical([
            Constraint::Length(h),
            Constraint::Min(3),
        ])
        .areas(area);
        let mut rows: Vec<String> = Vec::new();
        if app.upd_rx.is_some() {
            let sp = ["⠋", "⠙", "⠹", "⠸", "⠼",
                "⠴", "⠦", "⠧", "⠇", "⠏"];
            rows.push(format!(
                "checking for changes {}",
                sp[tick % sp.len()]));
        }
        for n in &app.queue {
            rows.push(format!("queued   {n}"));
        }
        for n in &app.upd {
            rows.push(format!("changed  {n}"));
        }
        rows.truncate(6);
        let t = "changed · u updates all";
        f.render_widget(BoxFrame::lines(t, rows).view(text), top);
        rest
    }
}

fn draw_builds(f: &mut Frame, app: &App, area: Rect, tick: usize) {
    let text = Style::default().fg(theme::text());
    let area = draw_changed(f, app, area, tick);
    if app.jobs.is_empty() {
        let rows = vec![String::from("no builds yet")];
        f.render_widget(BoxFrame::lines("builds", rows).view(text), area);
        return;
    }
    let w = area.width.saturating_sub(4) as usize;
    let job = &app.jobs[app.job.min(app.jobs.len() - 1)];
    let spin = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    let (title, state) = match job.status {
        None => (
            format!("{} {} {}", job.verb, job.name, spin[tick % spin.len()]),
            String::from("running"),
        ),
        Some(0) => (
            format!("{} {} built", job.verb, job.name),
            String::from("built"),
        ),
        Some(c) => (
            format!("{} {} failed", job.verb, job.name),
            format!("failed, exit {c}"),
        ),
    };
    let failed = matches!(job.status, Some(c) if c != 0);
    let rows = vec![
        clip(&format!("state  {state}"), w),
        format!("crates {}", job.crates),
        clip(&format!("now    {}", if job.status.is_none() { outside().join(", ") } else { job.current.clone() }), w),
        format!("time   {:02}:{:02}", job.secs / 60, job.secs % 60),
    ];
    let mut rows = rows;
    if job.status.is_none() {
        rows.extend(res::rows().iter().map(|l| clip(l, w)));
    }
    let cmd = BoxFrame::lines(&title, rows);
    let errs: Vec<String> =
        job.errors.iter().take(8).map(|e| clip(e, w)).collect();
    let err_h = if errs.is_empty() { 0 } else { errs.len() as u16 + 2 };
    let jobs_h = if app.jobs.len() > 1 {
        app.jobs.len().min(5) as u16 + 2
    } else {
        0
    };
    let [jobs_a, cmd_a, err_a, out_a] = Layout::vertical([
        Constraint::Length(jobs_h),
        Constraint::Length(cmd.height()),
        Constraint::Length(err_h),
        Constraint::Min(3),
    ])
    .areas(area);
    if jobs_h > 0 {
        let start = app.job.saturating_sub(4);
        let mut jr: Vec<Line<'static>> = Vec::new();
        for (i, j) in app.jobs.iter().enumerate().skip(start).take(5) {
            let st = match j.status {
                None => format!("running {:02}:{:02}", j.secs / 60, j.secs % 60),
                Some(0) => String::from("built"),
                Some(c) => format!("failed, exit {c}"),
            };
            let line = format!("{:<5} {:<16} {st}", j.verb, j.name);
            let mut style = Style::default();
            if i == app.job {
                style = style.add_modifier(Modifier::REVERSED);
            }
            jr.push(Line::styled(fit(&line, w), style));
            mouse::add(
                Rect::new(
                    jobs_a.x + 2,
                    jobs_a.y + 1 + (i - start) as u16,
                    jobs_a.width.saturating_sub(4),
                    1,
                ),
                mouse::Target::Job(i),
            );
        }
        f.render_widget(BoxFrame::new("jobs", jr).view(text), jobs_a);
    }
    let mut main = Style::default().fg(theme::text());
    if failed {
        main = Style::default().fg(theme::error());
    }
    if job.status != Some(0) {
        main = main.add_modifier(Modifier::BOLD);
    }
    f.render_widget(cmd.view(main), cmd_a);
    if err_h > 0 {
        let e = Style::default().fg(theme::error());
        f.render_widget(BoxFrame::lines("error", errs).view(e), err_a);
    }
    let n = out_a.height.saturating_sub(2) as usize;
    let rows: Vec<String> = job
        .lines
        .iter()
        .filter(|(noise, _)| app.expanded || !*noise)
        .map(|(_, s)| s.clone())
        .collect();
    let (shown, end) = tail(&rows, n, app.scroll, w);
    let mut st = Style::default().fg(theme::text());
    if job.status == Some(0) {
        st = Style::default().fg(theme::dim());
    }
    mouse::add(out_a, mouse::Target::Scroll(mouse::ScrollArea::Builds));
    let noise = if app.expanded {
        "e hide noise"
    } else {
        "e show noise"
    };
    let out = BoxFrame::lines(&format!("output {end}/{}", rows.len()), shown)
        .right(noise);
    if let Some(e) = mouse::edge_right(out_a, noise) {
        mouse::add(e, mouse::Target::Button(mouse::Button::Expand));
    }
    f.render_widget(out.view(st), out_a);
}

fn draw_journal(f: &mut Frame, app: &App, area: Rect) {
    let text = Style::default().fg(theme::text());
    let w = area.width.saturating_sub(4) as usize;
    let vis = journal::visible(&app.entries);
    let det = match vis.get(app.jsel) {
        Some(i) => journal::detail(&app.entries[*i], w),
        None => Vec::new(),
    };
    let det_h = if det.is_empty() { 0 } else { det.len() as u16 + 2 };
    let det_h = det_h.min(area.height.saturating_sub(5));
    let [list_a, det_a] = Layout::vertical([
        Constraint::Min(3),
        Constraint::Length(det_h),
    ])
    .areas(area);
    let n = list_a.height.saturating_sub(2) as usize;
    let start = window(app.jsel, n, vis.len());
    mouse::add(
        list_a,
        mouse::Target::Scroll(mouse::ScrollArea::Journal),
    );
    let mut rows: Vec<Line<'static>> = Vec::new();
    for (pos, idx) in vis.iter().enumerate().skip(start).take(n) {
        let e = &app.entries[*idx];
        let mut st = Style::default();
        if pos == app.jsel {
            st = st.add_modifier(Modifier::REVERSED);
        } else if e.kind == "FAIL" {
            st = st.fg(theme::error());
        } else if e.kind == "STEP" || e.kind == "INFO" {
            st = st.fg(theme::dim());
        }
        rows.push(Line::styled(fit(&journal::line(e), w), st));
        mouse::add(
            Rect::new(
                list_a.x + 2,
                list_a.y + 1 + (pos - start) as u16,
                list_a.width.saturating_sub(4),
                1,
            ),
            mouse::Target::JournalRow(pos),
        );
    }
    let at = if vis.is_empty() { 0 } else { app.jsel + 1 };
    let title = format!("{} {at}/{}", app.journal_name, vis.len());
    f.render_widget(BoxFrame::new(&title, rows).view(text), list_a);
    if det_h > 0 {
        let b = BoxFrame::lines("detail", det);
        f.render_widget(b.view(text), det_a);
    }
}

fn draw_dev(f: &mut Frame, app: &App, area: Rect) {
    let text = Style::default().fg(theme::text());
    let w = area.width.saturating_sub(4) as usize;
    let [a, b] = Layout::vertical([
        Constraint::Percentage(50),
        Constraint::Percentage(50),
    ])
    .areas(area);
    let mut first = app.dev_lines.clone();
    if first.is_empty() && app.dev_rx.is_some() {
        first.push(String::from("running..."));
    }
    let (shown, _) = tail(&first, a.height.saturating_sub(2) as usize, 0, w);
    let title = format!("dev · {}", app.dev_cmd);
    f.render_widget(BoxFrame::lines(&title, shown).view(text), a);
    let (shown, _) =
        tail(&app.dev_log, b.height.saturating_sub(2) as usize, 0, w);
    f.render_widget(BoxFrame::lines("dev log", shown).view(text), b);
}

fn keys_packages(app: &mut App, code: KeyCode) {
    let n = app.visible().len();
    match code {
        KeyCode::Char('h') | KeyCode::Down => {
            if app.sel + 1 < n {
                app.sel += 1;
            }
        }
        KeyCode::Char('t') | KeyCode::Up => app.sel = app.sel.saturating_sub(1),
        KeyCode::Char('g') => app.sel = 0,
        KeyCode::Char('G') => app.sel = n.saturating_sub(1),
        KeyCode::Char('/') => app.typing = true,
        KeyCode::Char('r') => app.refresh_status(),
        KeyCode::Char('a') => app.update_all(),
        KeyCode::Char('c') => app.stop_selected(),
        KeyCode::Char('i') => {
            app.build_selected("dev");
            app.open_pane(1);
        }
        KeyCode::Char('b') => {
            app.jump_building();
            if app.running() > 0 {
                app.open_pane(1);
            }
        }
        KeyCode::Char('l') => app.build_selected("live"),
        _ => {}
    }
}

fn keys_ecosystem(app: &mut App, code: KeyCode) {
    let n = app.visible().len();
    match code {
        KeyCode::Char('h') | KeyCode::Down => {
            if app.sel + 1 < n {
                app.sel += 1;
            }
        }
        KeyCode::Char('t') | KeyCode::Up => app.sel = app.sel.saturating_sub(1),
        KeyCode::Char('g') => app.sel = 0,
        KeyCode::Char('G') => app.sel = n.saturating_sub(1),
        KeyCode::Char('/') => app.typing = true,
        KeyCode::Char('r') => {
            app.refresh_status();
            app.refresh_upd();
        }
        KeyCode::Char('a') => app.update_all(),
        KeyCode::Char('A') => app.install_all(),
        KeyCode::Char('c') => app.stop_selected(),
        KeyCode::Char('e') => app.edit_selected(),
        KeyCode::Char('i') => {
            app.build_selected("dev");
            app.open_pane(1);
        }
        KeyCode::Char('b') => {
            app.jump_building();
            if app.running() > 0 {
                app.open_pane(1);
            }
        }
        _ => {}
    }
}

fn keys_builds(app: &mut App, code: KeyCode, armed: bool) {
    let n = app.jobs.len();
    match code {
        KeyCode::Char('p') | KeyCode::Left => {
            app.job = app.job.saturating_sub(1);
            app.scroll = 0;
        }
        KeyCode::Char('n') | KeyCode::Right => {
            if app.job + 1 < n {
                app.job += 1;
                app.scroll = 0;
            }
        }
        KeyCode::Char('t') | KeyCode::Up => app.scroll += 1,
        KeyCode::Char('h') | KeyCode::Down => {
            app.scroll = app.scroll.saturating_sub(1)
        }
        KeyCode::Char('u') => app.update_all(),
        KeyCode::Char('r') => app.refresh_upd(),
        KeyCode::Char('e') => app.expanded = !app.expanded,
        KeyCode::Char('c') => {
            let i = app.job.min(n.saturating_sub(1));
            if n > 0 && app.jobs[i].status.is_none() {
                if armed {
                    app.jobs[i].stop();
                } else {
                    app.stop_armed = true;
                    app.message = String::from("s again stops this build");
                }
            }
        }
        KeyCode::Char('x') => {
            app.jobs.retain(|j| j.status.is_none());
            app.job = app.job.min(app.jobs.len().saturating_sub(1));
        }
        _ => {}
    }
}

fn keys_journal(app: &mut App, code: KeyCode) {
    let n = journal::visible(&app.entries).len();
    match code {
        KeyCode::Char('j') | KeyCode::Down => {
            if app.jsel + 1 < n {
                app.jsel += 1;
            }
        }
        KeyCode::Char('k') | KeyCode::Up => app.jsel = app.jsel.saturating_sub(1),
        KeyCode::Char('g') => app.jsel = 0,
        KeyCode::Char('G') => app.jsel = n.saturating_sub(1),
        KeyCode::Char('r') => app.reload_journal(),
        _ => {}
    }
}

fn keys_dev(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Char('r') => app.refresh_dev("deverrors"),
        KeyCode::Char('m') => app.refresh_dev("devmode"),
        _ => {}
    }
}

fn on_key(app: &mut App, code: KeyCode) -> bool {
    let was_asked = app.asked;
    let was_armed = app.stop_armed;
    app.asked = false;
    app.stop_armed = false;
    app.message.clear();
    if app.typing {
        match code {
            KeyCode::Esc => {
                app.typing = false;
                app.filter.clear();
                app.sel = 0;
            }
            KeyCode::Enter => app.typing = false,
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
    if app.package_screen() {
        if app.open != 0 {
            match code {
                KeyCode::Enter if app.open == 4 => app.edit_selected(),
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char(' ') => {
                    app.close_pane()
                }
KeyCode::Char('s') | KeyCode::Tab => app.open_pane(next_tab(app.open, 1)),
KeyCode::BackTab => app.open_pane(next_tab(app.open, 2)),
                KeyCode::Char('f') => app.open_pane(4),
                KeyCode::Char('i') => {
                    app.build_selected("dev");
                    app.open_pane(1);
                }
                KeyCode::Char('h') if app.open == 4 => {
                    defs::scroll(app, true)
                }
                KeyCode::Char('t') if app.open == 4 => {
                    defs::scroll(app, false)
                }
                KeyCode::Char('l') => app.open_pane(1),
                KeyCode::Char('e') if app.open == 3 => {
                    views::toggle_engine(app)
                }
                KeyCode::Char('h') if app.open == 3 => {
                    views::scroll(app, true)
                }
                KeyCode::Char('t') if app.open == 3 => {
                    views::scroll(app, false)
                }
                KeyCode::Char('j') => app.open_pane(3),
                _ => {}
            }
            if code != KeyCode::Char('q') {
                return false;
            }
        } else if code == KeyCode::Enter {
            app.enter_pane();
            return false;
        }
    }
    match code {
        KeyCode::Char('q') => {
            if app.running() > 0 && !was_asked {
                app.asked = true;
                app.message = String::from("builds running: q again stops them");
                return false;
            }
            for j in app.jobs.iter() {
                if j.status.is_none() {
                    j.stop();
                }
            }
            return true;
        }
        KeyCode::Tab | KeyCode::BackTab => {
            let i = SCREENS.iter().position(|(s, _)| *s == app.screen);
            let i = i.unwrap_or(0);
            let next = if code == KeyCode::Tab {
                (i + 1) % SCREENS.len()
            } else {
                (i + SCREENS.len() - 1) % SCREENS.len()
            };
            app.goto(SCREENS[next].0);
        }
        KeyCode::Char('s') => {
            let n = 0usize;
            app.goto(SCREENS[n].0);
        }
        _ => match app.screen {
            Screen::Packages => keys_packages(app, code),
            Screen::Ecosystem => keys_ecosystem(app, code),
            Screen::System => keys_ecosystem(app, code),
            Screen::Builds => keys_builds(app, code, was_armed),
            Screen::Journal => keys_journal(app, code),
            Screen::Dev => keys_dev(app, code),
        },
    }
    false
}

fn next_tab(o: u8, d: usize) -> u8 { let t = [4u8, 1, 3]; let i = t.iter().position(|x| *x == o).unwrap_or(0); t[(i + d) % 3] }
/// Runs the package manager the way the `runpm` command does: the TUI when
/// there is nothing to say, and the command line (or `__apply`/`__record`,
/// `install`) when the words ask for it.
pub fn run(args: Vec<String>) {
    // The phone's cargo speed settings are part of the machine setup: put
    // them back whenever they are missing, before anything builds. This is
    // the runpm binary the package installs; the library door in
    // `package_manager::entry::cli` is only reached by the `subnet-pm` binary.
    package_manager::machine::cargo_config::ensure_cargo_config();
    // Reached as `console pm ...`, anything that runs this executable again
    // (the dev build, a jobs worker) has to say `pm` again. The runpm wrapper
    // binary is already the package manager, so it needs no prefix.
    if std::env::current_exe()
        .ok()
        .and_then(|exe| exe.file_name().map(|name| name == "console"))
        .unwrap_or(false)
    {
        std::env::set_var("SUBNET_PM_REEXEC_PREFIX", "pm");
    }
    if args.first().map(String::as_str) == Some("__apply") {
        let code = args.get(1).map_or(2, |name| Job::apply_package(name));
        std::process::exit(code);
    }
    if args.first().map(String::as_str) == Some("__record") {
        let Some(root) = pkgs::root() else {
            eprintln!("PM source root is unavailable");
            std::process::exit(1);
        };
        let Some(name) = args.get(1) else {
            eprintln!("package name is required");
            std::process::exit(2);
        };
        if let Err(error) = pkgs::record_fingerprint(&root, name) {
            eprintln!("cannot record {name} fingerprint: {error}");
            std::process::exit(1);
        }
        for pid in pkgs::stop_stale_processes(name) {
            eprintln!("stopped {pid}: it was running an older {name}");
        }
        return;
    }
    if args.len() >= 2 && args[0] == "install" {
        install::run(&args[1]);
        return;
    }
    if !args.is_empty() && args[0] != "dev" && args[0] != "live" {
        std::process::exit(package_manager::entry::dispatch::run_cli(&args));
    }
    let mut app = App::new();
    let unset = std::env::var("CONSOLE_SOURCE_ROOT")
        .map(|v| v.is_empty())
        .unwrap_or(true);
    if let (true, Some(r)) = (unset, &app.root) {
        std::env::set_var("CONSOLE_SOURCE_ROOT", r);
    }
    app.refresh_status();
    app.reload_journal();
    app.refresh_upd();
    if args.len() >= 2 && (args[0] == "dev" || args[0] == "live") {
        app.start_job(&args[0], &args[1]);
    }
    let mut terminal = ratatui::init();
    mouse::capture(true);
    let started = Instant::now();
    let mut tick = 0usize;
    let mut dirty = true;
    let mut loops = 0u32;
    let mut relaunch = false;
    loop {
        let got = match &app.dev_rx {
            Some(rx) => rx.try_recv().ok(),
            None => None,
        };
        if let Some(lines) = got {
            app.dev_lines = lines;
            app.dev_rx = None;
            dirty = true;
        }
        let vg = match &app.vault_rx {
            Some(rx) => rx.try_recv().ok(),
            None => None,
        };
        if let Some(lines) = vg {
            app.vault = lines
                .iter()
                .find(|l| l.starts_with("vault:"))
                .cloned()
                .unwrap_or_default();
            app.vault_rx = None;
            dirty = true;
        }
        let sg = match &app.signs_rx {
            Some(rx) => rx.try_recv().ok(),
            None => None,
        };
        if let Some(lines) = sg {
            app.signs = lines
                .iter()
                .filter_map(|l| {
                    let t = l.strip_prefix("gitsign: ")?;
                    let mut it = t.split_whitespace();
                    Some((it.next()?.to_string(), it.next()?.to_string()))
                })
                .collect();
            app.signs_rx = None;
            dirty = true;
        }
        let update_result = match &app.upd_rx {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(UpdateCheckResult::OtherPackages(Err(String::from(
                        "update-check worker stopped",
                    ))))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            },
            None => None,
        };
        if let Some(result) = update_result {
            match result {
                UpdateCheckResult::PackageManager(Ok(changed)) => {
                    for name in changed {
                        if !app.upd.contains(&name) {
                            app.upd.push(name);
                        }
                    }
                    app.update_check_finished();
                }
                UpdateCheckResult::PackageManager(Err(error)) => {
                    app.message = format!("update check: {error}");
                }
                UpdateCheckResult::OtherPackages(Ok(changed)) => {
                    app.upd_rx = None;
                    for name in changed {
                        if !app.upd.contains(&name) {
                            app.upd.push(name);
                        }
                    }
                }
                UpdateCheckResult::OtherPackages(Err(error)) => {
                    app.upd_rx = None;
                    app.message = format!("update check: {error}");
                }
            }
            dirty = true;
        }
        if app.pm_update_prompt
            && app
                .pm_update_deadline
                .map_or(false, |deadline| Instant::now() >= deadline)
        {
            app.confirm_pm_update();
            dirty = true;
        }
        if app.pm_update_prompt {
            dirty = true;
        }
        if app.running() == 0 && !app.queue.is_empty() {
            let bad = app.jobs.last().map_or(false, |j| {
                matches!(j.status, Some(c) if c != 0)
            });
            if bad {
                app.queue.clear();
            } else {
                let n = app.queue.remove(0);
                if app.relaunch_name.is_some() {
                    app.focus_package(&n);
                }
                app.start_job("dev", &n);
                if app.relaunch_name.is_some() && app.open == 0 && app.running() > 0 {
                    app.open_pane(1);
                }
            }
            dirty = true;
        }
        if app.open_at.map_or(false, |t| {
            t.elapsed().as_millis() < 700
        }) {
            dirty = true;
        }
        let before = app.running();
        for j in app.jobs.iter_mut() {
            if j.poll() {
                dirty = true;
            }
        }
        for job in &mut app.jobs {
            if job.status == Some(0) && !job.fingerprint_recorded {
                if let Some(root) = &app.root {
                    if let Err(error) = pkgs::record_fingerprint(root, &job.name) {
                        app.message = format!("fingerprint {}: {error}", job.name);
                    }
                }
                job.fingerprint_recorded = true;
            }
        }
        if app.running() < before {
            app.refresh_status();
            app.refresh_upd();
        }
        if let Some(name) = app.relaunch_name.as_deref() {
            if let Some(job) = app.jobs.iter().find(|job| job.name == name) {
                match job.status {
                    Some(0) => {
                        relaunch = true;
                        break;
                    }
                    Some(_) => {
                        app.relaunch_name = None;
                        app.message = String::from("PM update failed; see the build log");
                        dirty = true;
                    }
                    None => {}
                }
            }
        }
        if app.running() > 0 {
            let n = (started.elapsed().as_millis() / 250) as usize;
            if n != tick {
                tick = n;
                dirty = true;
            }
        }
        if dirty {
            let _ = terminal.draw(|f| { draw(f, &app, tick); modes::overlay(f, &app) });
            dirty = false;
        }
        if event::poll(Duration::from_millis(100)).unwrap_or(false) {
            match event::read() {
                Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => {
                    dirty = true;
                    app.focus = None;
                    if modes::handle(&mut app, k) {
                        break;
                    }
                }
                Ok(Event::Mouse(m)) => {
                    if m.kind != MouseEventKind::Moved {
                        dirty = true;
                    }
                    if mouse::handle(&mut app, m) {
                        break;
                    }
                }
                Ok(Event::Resize(_, _)) => dirty = true,
                _ => {}
            }
        }
        if let Some(file) = app.edit.take() {
            mouse::capture(false);
            let _ = ratatui::crossterm::terminal::disable_raw_mode();
            let run = std::process::Command::new("runtd")
                .arg(&file)
                .status();
            terminal = ratatui::init();
            mouse::capture(true);
            let _ = terminal.clear();
            if let Err(e) = run {
                app.message = format!("editor: {e}");
            }
            dirty = true;
        }
        loops += 1;
        if loops % 20 == 0 {
            theme::reload();
            dirty = true;
        }
    }
    mouse::capture(false);
    ratatui::restore();
    if relaunch {
        if unset {
            std::env::remove_var("CONSOLE_SOURCE_ROOT");
        }
        use std::os::unix::process::CommandExt;
        let updated_pm = pkgs::data_home()
            .join("state/prefix/runpm/current/bin/runpm");
        let error = std::process::Command::new(&updated_pm).exec();
        println!("cannot restart updated PM at {}: {error}", updated_pm.display());
    }
    for j in &app.jobs {
        let up = j.name.to_uppercase();
        match j.status {
            Some(0) => println!("=== {up} BUILT ==="),
            Some(c) => {
                println!("=== {up} FAILED, exit {c} ===");
                for e in j.errors.iter().take(8) {
                    println!("{e}");
                }
                println!("log: {}", j.log_path.display());
            }
            None => println!("=== {up} STOPPED ==="),
        }
    }
    if let Some(program) = app.run.take() {
        use std::os::unix::process::CommandExt;
        if unset {
            std::env::remove_var("CONSOLE_SOURCE_ROOT");
        }
        let e = std::process::Command::new(&program).exec();
        println!("cannot open {}: {e}", program.display());
    }
}

fn outside() -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let raw = std::fs::read(e.path().join("cmdline"));
        let raw = raw.unwrap_or_default();
        let args: Vec<String> = raw
            .split(|b| *b == 0)
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect();
        if !args.iter().take(2).any(|a| a.ends_with("rustc")) {
            continue;
        }
        if let Some(i) = args.iter().position(|a| a == "--crate-name") {
            if let Some(n) = args.get(i + 1) {
                out.insert(n.clone());
            }
        }
    }
    out.into_iter().collect()
}
