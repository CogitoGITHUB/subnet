mod box_frame;
mod build;
mod install;
mod job;
mod defs;
mod modes;
mod journal;
mod pkgs;
mod theme;

use box_frame::{inner, BoxFrame, StatusBar};
use job::Job;
use pkgs::Pkg;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};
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
    Builds,
    Journal,
    Dev,
}

const SCREENS: [(Screen, &str); 4] = [
    (Screen::Packages, "packages"),
    (Screen::Builds, "builds"),
    (Screen::Journal, "journal"),
    (Screen::Dev, "dev"),
];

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
    dev_log: Vec<String>,
}

impl App {
    fn new() -> App {
        App {
            screen: Screen::Packages,
            root: pkgs::root(),
            pkgs: Vec::new(),
            loading: None,
            sel: 0,
            filter: String::new(),
            typing: true,
            cmd: None,
            last: String::new(),
            help: false,
            g: false,
            peek: (String::new(), 0),
            peek_max: Default::default(),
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
            dev_log: Vec::new(),
        }
    }

    fn visible(&self) -> Vec<usize> {
        modes::matches(&self.pkgs, &self.filter)
    }

    fn running(&self) -> usize {
        self.jobs.iter().filter(|j| j.status.is_none()).count()
    }

    fn selected(&self) -> Option<&Pkg> {
        let v = self.visible();
        v.get(self.sel).map(|i| &self.pkgs[*i])
    }

    fn clamp(&mut self) {
        let n = self.visible().len();
        if self.sel >= n {
            self.sel = n.saturating_sub(1);
        }
    }

    fn refresh_status(&mut self) {
        let argv = vec![String::from("console-entry"), String::from("status")];
        self.loading = Some(build::capture(argv));
    }

    fn refresh_dev(&mut self, cmd: &str) {
        self.dev_cmd = cmd.to_string();
        self.dev_lines.clear();
        let argv = vec![String::from("console-entry"), cmd.to_string()];
        self.dev_rx = Some(build::capture(argv));
        self.dev_log = pkgs::dev_log();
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
                self.screen = Screen::Builds;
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
        for (i, (s, name)) in SCREENS.iter().enumerate() {
            let t = format!("{} {}", i + 1, name);
            if *s == self.screen {
                let bold = Style::default().add_modifier(Modifier::BOLD);
                spans.push(Span::styled(format!("[{t}]"), bold));
            } else {
                spans.push(Span::raw(format!(" {t} ")));
            }
        }
        let vis = self.visible().len();
        let label = match self.screen {
            Screen::Packages => {
                let f = if self.filter.is_empty() { "all" } else { &self.filter };
                format!("packages [{f}] · {vis}/{}", self.pkgs.len())
            }
            Screen::Builds => format!("builds · {} running", self.running()),
            Screen::Journal => format!("journal · {}", self.journal_name),
            Screen::Dev => String::from("dev mode"),
        };
        let bottom = if self.message.is_empty() {
            pkgs::counts(&self.pkgs)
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

fn draw(f: &mut Frame, app: &App, tick: usize) {
    let area = f.area();
    let bar = app.status_bar();
    let bar_h = bar.height().min(area.height);
    let [body, foot] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(bar_h)])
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
        Screen::Packages => defs::draw(f, app, content),
        Screen::Builds => draw_builds(f, app, content, tick),
        Screen::Journal => draw_journal(f, app, content),
        Screen::Dev => draw_dev(f, app, content),
    }
}


fn draw_builds(f: &mut Frame, app: &App, area: Rect, tick: usize) {
    let text = Style::default().fg(theme::text());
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
        clip(&format!("now    {}", job.current), w),
        format!("time   {:02}:{:02}", job.secs / 60, job.secs % 60),
    ];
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
    let out = BoxFrame::lines(&format!("output {end}/{}", rows.len()), shown);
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
        KeyCode::Char('j') | KeyCode::Down => {
            if app.sel + 1 < n {
                app.sel += 1;
            }
        }
        KeyCode::Char('k') | KeyCode::Up => app.sel = app.sel.saturating_sub(1),
        KeyCode::Char('g') => app.sel = 0,
        KeyCode::Char('G') => app.sel = n.saturating_sub(1),
        KeyCode::Char('/') => app.typing = true,
        KeyCode::Char('r') => app.refresh_status(),
        KeyCode::Char('d') => app.build_selected("dev"),
        KeyCode::Char('l') => app.build_selected("live"),
        _ => {}
    }
}

fn keys_builds(app: &mut App, code: KeyCode, armed: bool) {
    let n = app.jobs.len();
    match code {
        KeyCode::Char('h') | KeyCode::Left => {
            app.job = app.job.saturating_sub(1);
            app.scroll = 0;
        }
        KeyCode::Char('l') | KeyCode::Right => {
            if app.job + 1 < n {
                app.job += 1;
                app.scroll = 0;
            }
        }
        KeyCode::Char('k') | KeyCode::Up => app.scroll += 1,
        KeyCode::Char('j') | KeyCode::Down => {
            app.scroll = app.scroll.saturating_sub(1)
        }
        KeyCode::Char('e') => app.expanded = !app.expanded,
        KeyCode::Char('s') => {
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
        KeyCode::Char(c @ '1'..='4') => {
            app.goto(SCREENS[(c as u8 - b'1') as usize].0);
        }
        _ => match app.screen {
            Screen::Packages => keys_packages(app, code),
            Screen::Builds => keys_builds(app, code, was_armed),
            Screen::Journal => keys_journal(app, code),
            Screen::Dev => keys_dev(app, code),
        },
    }
    false
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() >= 2 && args[0] == "install" {
        install::run(&args[1]);
        return;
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
    if args.len() >= 2 && (args[0] == "dev" || args[0] == "live") {
        app.start_job(&args[0], &args[1]);
    }
    let mut terminal = ratatui::init();
    let started = Instant::now();
    let mut tick = 0usize;
    let mut dirty = true;
    let mut loops = 0u32;
    loop {
        let got = match &app.loading {
            Some(rx) => rx.try_recv().ok(),
            None => None,
        };
        if let Some(lines) = got {
            app.pkgs = pkgs::parse_status(&lines);
            app.loading = None;
            app.clamp();
            if app.pkgs.is_empty() {
                let first = lines.first().cloned().unwrap_or_default();
                app.message = format!("status: {}", clip(&first, 60));
            }
            dirty = true;
        }
        let got = match &app.dev_rx {
            Some(rx) => rx.try_recv().ok(),
            None => None,
        };
        if let Some(lines) = got {
            app.dev_lines = lines;
            app.dev_rx = None;
            dirty = true;
        }
        let before = app.running();
        for j in app.jobs.iter_mut() {
            if j.poll() {
                dirty = true;
            }
        }
        if app.running() < before {
            app.refresh_status();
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
                    if modes::handle(&mut app, k) {
                        break;
                    }
                }
                Ok(Event::Resize(_, _)) => dirty = true,
                _ => {}
            }
        }
        loops += 1;
        if loops % 20 == 0 {
            theme::reload();
            dirty = true;
        }
    }
    ratatui::restore();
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
}
