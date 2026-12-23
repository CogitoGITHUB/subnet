use crate::theme;
use crate::App;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollArea {
    Packages,
    Definition,
    BuildLog,
    History,
    Journal,
    Builds,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Install,
    Live,
    Update,
    Stop,
    Quit,
    Close,
    Push,
    Refresh,
    Expand,
    Engine,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Package(usize),
    UpdateRow(usize),
    Job(usize),
    JournalRow(usize),
    HistoryRow(usize),
    Tab(u8),
    Button(Button),
    Scroll(ScrollArea),
    Pane,
    Footer,
    Popup,
}

#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub rect: Rect,
    pub target: Target,
}

static HITS: Mutex<Vec<Region>> = Mutex::new(Vec::new());
static LAST_CLICK: Mutex<Option<(Instant, u16, u16)>> = Mutex::new(None);

const PAGE: usize = 10;
const TAP_MS: u64 = 400;
const TAP_SLOP: u16 = 2;

const FOOTER_BUTTONS: [(Button, &str); 5] = [
    (Button::Install, "i install"),
    (Button::Live, "l live"),
    (Button::Update, "a update"),
    (Button::Stop, "c stop"),
    (Button::Quit, "q quit"),
];

pub fn capture(on: bool) {
    use ratatui::crossterm::event::{DisableMouseCapture, EnableMouseCapture};
    use ratatui::crossterm::execute;
    let mut out = std::io::stdout();
    if on {
        let _ = execute!(out, EnableMouseCapture);
    } else {
        let _ = execute!(out, DisableMouseCapture);
    }
}

pub fn reset() {
    if let Ok(mut h) = HITS.lock() {
        h.clear();
    }
}

pub fn add(rect: Rect, target: Target) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }
    if let Ok(mut h) = HITS.lock() {
        h.push(Region { rect, target });
    }
}

pub fn inside(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x
        && y >= r.y
        && (x as u32) < r.x as u32 + r.width as u32
        && (y as u32) < r.y as u32 + r.height as u32
}

pub fn hit(regions: &[Region], x: u16, y: u16) -> Option<Target> {
    regions
        .iter()
        .rev()
        .find(|r| inside(r.rect, x, y))
        .map(|r| r.target)
}

pub fn edge_right(area: Rect, text: &str) -> Option<Rect> {
    if text.is_empty() {
        return None;
    }
    let room = area.width.saturating_sub(10) as usize;
    let t: String = text.chars().take(room).collect();
    let n = format!("┤ {t} ├").chars().count() as u16;
    if n + 6 >= area.width {
        return None;
    }
    Some(Rect::new(area.x + area.width - 2 - n, area.y, n, 1))
}

fn at(x: u16, y: u16) -> Option<Target> {
    let h = HITS.lock().ok()?;
    hit(&h, x, y)
}

fn scroll_at(x: u16, y: u16) -> Option<ScrollArea> {
    let h = HITS.lock().ok()?;
    h.iter()
        .rev()
        .filter(|r| inside(r.rect, x, y))
        .find_map(|r| match r.target {
            Target::Scroll(a) => Some(a),
            _ => None,
        })
}

pub fn handle(app: &mut App, m: MouseEvent) -> bool {
    let (x, y) = (m.column, m.row);
    match m.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            let double = is_double(x, y);
            if double && !matches!(at(x, y), Some(Target::Button(_))) {
                return back(app);
            }
            click(app, x, y)
        }
        MouseEventKind::Down(MouseButton::Right) => back(app),
        MouseEventKind::Drag(MouseButton::Left) => {
            drag(app, x, y);
            false
        }
        MouseEventKind::ScrollUp => {
            wheel(app, x, y, false);
            false
        }
        MouseEventKind::ScrollDown => {
            wheel(app, x, y, true);
            false
        }
        _ => false,
    }
}

fn is_double(x: u16, y: u16) -> bool {
    let now = Instant::now();
    let mut last = match LAST_CLICK.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    let prev = *last;
    let double = prev.map_or(false, |(t, lx, ly)| {
        now.duration_since(t) < Duration::from_millis(TAP_MS)
            && x.abs_diff(lx) <= TAP_SLOP
            && y.abs_diff(ly) <= TAP_SLOP
    });
    *last = if double { None } else { Some((now, x, y)) };
    double
}

fn back(app: &mut App) -> bool {
    if app.vault_open {
        app.vault_open = false;
    } else if app.help {
        app.help = false;
    } else if app.open != 0 {
        app.close_pane();
    } else if app.typing {
        app.typing = false;
        app.filter.clear();
        app.sel = 0;
    } else if !app.filter.is_empty() {
        app.filter.clear();
        app.sel = 0;
    } else if app.screen != crate::Screen::Ecosystem {
        app.goto(crate::Screen::Ecosystem);
    }
    false
}

fn click(app: &mut App, x: u16, y: u16) -> bool {
    let t = at(x, y);
    if app.help {
        app.help = false;
        return false;
    }
    if app.vault_open {
        match t {
            Some(Target::Popup)
            | Some(Target::Button(Button::Push))
            | Some(Target::Button(Button::Refresh))
            | Some(Target::Button(Button::Close)) => {}
            _ => {
                app.vault_open = false;
                return false;
            }
        }
    }
    if let Some(t) = t {
        app.focus = Some(t);
    }
    match t {
        Some(Target::Package(pos)) => {
            app.sel = pos;
            false
        }
        Some(Target::UpdateRow(pos)) => {
            app.sel = pos;
            press(app, Button::Install)
        }
        Some(Target::Job(i)) => {
            app.job = i;
            app.scroll = 0;
            false
        }
        Some(Target::JournalRow(pos)) => {
            app.jsel = pos;
            false
        }
        Some(Target::HistoryRow(pos)) => {
            app.jsel = pos;
            false
        }
        Some(Target::Tab(k)) => {
            app.open_pane(k);
            false
        }
        Some(Target::Button(b)) => press(app, b),
        Some(Target::Scroll(_))
        | Some(Target::Pane)
        | Some(Target::Footer)
        | Some(Target::Popup) => false,
        None => {
            if app.open != 0 {
                app.close_pane();
            }
            false
        }
    }
}

fn key(app: &mut App, code: KeyCode) -> bool {
    crate::modes::handle(app, KeyEvent::new(code, KeyModifiers::NONE))
}

fn press(app: &mut App, b: Button) -> bool {
    match b {
        Button::Expand => {
            app.expanded = !app.expanded;
            false
        }
        Button::Engine => {
            if app.open == 3 {
                crate::views::toggle_engine(app);
            }
            false
        }
        Button::Install => key(app, KeyCode::Char('i')),
        Button::Live => key(app, KeyCode::Char('l')),
        Button::Update => {
            if app.screen == crate::Screen::Builds {
                key(app, KeyCode::Char('u'))
            } else {
                key(app, KeyCode::Char('a'))
            }
        }
        Button::Stop => key(app, KeyCode::Char('c')),
        Button::Quit => key(app, KeyCode::Char('q')),
        Button::Close => key(app, KeyCode::Esc),
        Button::Push => key(app, KeyCode::Char('p')),
        Button::Refresh => key(app, KeyCode::Char('r')),
        Button::Open => key(app, KeyCode::Enter),
    }
}

fn drag(app: &mut App, x: u16, y: u16) {
    match at(x, y) {
        Some(Target::Package(pos)) => app.sel = pos,
        Some(Target::Job(i)) => {
            app.job = i;
            app.scroll = 0;
        }
        Some(Target::JournalRow(pos)) => app.jsel = pos,
        Some(Target::HistoryRow(pos)) => app.jsel = pos,
        _ => {}
    }
}

fn wheel(app: &mut App, x: u16, y: u16, down: bool) {
    if app.vault_open || app.help {
        return;
    }
    let area = match scroll_at(x, y) {
        Some(a) => a,
        None => return,
    };
    match area {
        ScrollArea::Packages => {
            let n = app.visible().len();
            app.sel = step(app.sel, n, down);
        }
        ScrollArea::Journal => {
            let n = crate::journal::visible(&app.entries).len();
            app.jsel = step(app.jsel, n, down);
        }
        ScrollArea::History => {
            let n = app.hist.len();
            app.jsel = step(app.jsel, n, down);
        }
        ScrollArea::Definition => crate::defs::scroll(app, down),
        ScrollArea::BuildLog | ScrollArea::Builds => {
            app.scroll = if down {
                app.scroll.saturating_sub(PAGE)
            } else {
                app.scroll + PAGE
            };
        }
    }
}

fn step(v: usize, n: usize, down: bool) -> usize {
    if down {
        (v + PAGE).min(n.saturating_sub(1))
    } else {
        v.saturating_sub(PAGE)
    }
}

pub fn footer_buttons(app: &App, buf: &mut Buffer, x: u16, y: u16, w: u16) {
    let mut at = x;
    let end = x.saturating_add(w);
    for (b, label) in FOOTER_BUTTONS {
        let text = format!("[{label}]");
        let n = text.chars().count() as u16;
        if at + n > end {
            break;
        }
        let style = if app.focus == Some(Target::Button(b)) {
            Style::default()
                .fg(theme::text())
                .add_modifier(Modifier::BOLD)
        } else if b == Button::Update && !app.upd.is_empty() {
            Style::default().fg(theme::error())
        } else {
            Style::default().fg(theme::dim())
        };
        buf.set_string(at, y, text.as_str(), style);
        add(Rect::new(at, y, n, 1), Target::Button(b));
        at += n + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(x: u16, y: u16, w: u16, h: u16, target: Target) -> Region {
        Region {
            rect: Rect::new(x, y, w, h),
            target,
        }
    }

    #[test]
    fn inside_includes_top_left_excludes_edges() {
        let r = Rect::new(10, 5, 4, 3);
        assert!(!inside(r, 9, 5));
        assert!(!inside(r, 10, 4));
        assert!(inside(r, 10, 5));
        assert!(inside(r, 13, 7));
        assert!(!inside(r, 14, 7));
        assert!(!inside(r, 13, 8));
    }

    #[test]
    fn empty_rect_never_hits() {
        let r = Rect::new(3, 3, 0, 5);
        assert!(!inside(r, 3, 3));
        let rows = Rect::new(3, 3, 5, 0);
        assert!(!inside(rows, 3, 3));
    }

    #[test]
    fn topmost_region_wins() {
        let regions = vec![
            region(0, 0, 20, 10, Target::Scroll(ScrollArea::Packages)),
            region(0, 2, 20, 4, Target::Package(3)),
        ];
        assert_eq!(hit(&regions, 5, 3), Some(Target::Package(3)));
        assert_eq!(
            hit(&regions, 5, 8),
            Some(Target::Scroll(ScrollArea::Packages))
        );
        assert_eq!(hit(&regions, 25, 8), None);
    }

    #[test]
    fn later_region_covers_earlier_one() {
        let regions = vec![
            region(4, 4, 10, 3, Target::Pane),
            region(6, 4, 4, 1, Target::Button(Button::Close)),
        ];
        assert_eq!(hit(&regions, 7, 4), Some(Target::Button(Button::Close)));
        assert_eq!(hit(&regions, 5, 6), Some(Target::Pane));
    }

    #[test]
    fn edge_right_mirrors_drawn_edge() {
        let area = Rect::new(0, 0, 40, 5);
        let r = edge_right(area, "x close").unwrap();
        let n = "┤ x close ├".chars().count() as u16;
        assert_eq!(r, Rect::new(40 - 2 - n, 0, n, 1));
        assert_eq!(edge_right(area, ""), None);
        let narrow = Rect::new(0, 0, 11, 5);
        assert_eq!(edge_right(narrow, "x close"), None);
    }
}
