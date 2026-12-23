//! Layered view: bar rows, pane boxes, float overlay, modal dialog, notes.
//!
//! Mirrors the multiplexer's frame composition (`frame/frame-compose.rkt`,
//! `tui/widgets/widgets.rkt`, `tui/notify/notify.rkt`): a focused pane draws
//! with `┏━┓┗┛`, an unfocused one with `╭─╮╰╯`, edge labels sit in the border,
//! a float sits above the panes, a modal dims everything behind it and
//! notifications come last.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph, Widget};

/// The border characters for one pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BorderChars {
    pub top_left: &'static str,
    pub top_right: &'static str,
    pub bottom_left: &'static str,
    pub bottom_right: &'static str,
    pub horizontal: &'static str,
    pub vertical: &'static str,
}

/// Focused panes are thick, unfocused ones rounded.
pub fn border_chars(focused: bool) -> BorderChars {
    if focused {
        BorderChars {
            top_left: "┏",
            top_right: "┓",
            bottom_left: "┗",
            bottom_right: "┛",
            horizontal: "━",
            vertical: "┃",
        }
    } else {
        BorderChars {
            top_left: "╭",
            top_right: "╮",
            bottom_left: "╰",
            bottom_right: "╯",
            horizontal: "─",
            vertical: "│",
        }
    }
}

pub fn cut(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

pub fn pad(text: &str, width: usize) -> String {
    let mut out = cut(text, width);
    let used = out.chars().count();
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
}

/// `╭─┤ label ├────╮`; the horizontal run is thin even on a thick border.
pub fn edge_line(left: &str, right: &str, label: &str, width: usize) -> String {
    if width < 2 {
        return String::new();
    }
    let head = if label.is_empty() {
        String::from(left)
    } else {
        format!("{}─┤ {} ├", left, label)
    };
    let head = if head.chars().count() + 1 > width {
        cut(&head, width.saturating_sub(1))
    } else {
        head
    };
    let fill = width.saturating_sub(head.chars().count() + 1);
    format!("{}{}{}", head, "─".repeat(fill), right)
}

/// A bordered pane box with a top and bottom edge label.
#[derive(Clone, Debug)]
pub struct PaneBox {
    pub title: String,
    pub bottom: String,
    pub focused: bool,
    pub rows: Vec<String>,
    pub style: Style,
}

impl PaneBox {
    pub fn new(title: &str, rows: Vec<String>) -> Self {
        Self {
            title: String::from(title),
            bottom: String::new(),
            focused: false,
            rows,
            style: Style::default().fg(crate::theme::text()),
        }
    }

    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    pub fn bottom(mut self, label: &str) -> Self {
        self.bottom = String::from(label);
        self
    }

    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }
}

impl Widget for &PaneBox {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width < 4 || area.height < 2 {
            return;
        }
        let chars = border_chars(self.focused);
        let inner_w = area.width.saturating_sub(4) as usize;
        let inner_h = area.height.saturating_sub(2) as usize;
        let mut lines: Vec<Line> = Vec::new();
        lines.push(Line::from(edge_line(
            chars.top_left,
            chars.top_right,
            &self.title,
            area.width as usize,
        )));
        for index in 0..inner_h {
            let text = self.rows.get(index).map(String::as_str).unwrap_or("");
            lines.push(Line::from(format!(
                "{} {} {}",
                chars.vertical,
                pad(text, inner_w),
                chars.vertical
            )));
        }
        lines.push(Line::from(edge_line(
            chars.bottom_left,
            chars.bottom_right,
            &self.bottom,
            area.width as usize,
        )));
        let style = if self.focused {
            self.style.add_modifier(Modifier::BOLD)
        } else {
            self.style
        };
        Clear.render(area, buf);
        Paragraph::new(lines).style(style).render(area, buf);
    }
}

/// A floating box above the panes.
#[derive(Clone, Debug)]
pub struct FloatOverlay {
    pub title: String,
    pub rows: Vec<String>,
    pub style: Style,
}

impl FloatOverlay {
    pub fn new(title: &str, rows: Vec<String>) -> Self {
        Self {
            title: String::from(title),
            rows,
            style: Style::default().fg(crate::theme::text()),
        }
    }
}

impl Widget for &FloatOverlay {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let pane = PaneBox {
            title: self.title.clone(),
            bottom: String::new(),
            focused: false,
            rows: self.rows.clone(),
            style: self.style,
        };
        Widget::render(&pane, area, buf);
    }
}

/// A modal dialog: dims the screen behind it and draws its buttons.
#[derive(Clone, Debug, Default)]
pub struct ModalDialog {
    pub title: String,
    pub lines: Vec<String>,
    pub buttons: Vec<String>,
    pub focus: usize,
    pub pinned: bool,
}

impl ModalDialog {
    pub fn new(title: &str, lines: &[&str], buttons: &[&str]) -> Self {
        Self {
            title: String::from(title),
            lines: lines.iter().map(|line| String::from(*line)).collect(),
            buttons: buttons.iter().map(|button| String::from(*button)).collect(),
            focus: 0,
            pinned: false,
        }
    }

    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    pub fn next(&mut self) {
        if !self.buttons.is_empty() {
            self.focus = (self.focus + 1) % self.buttons.len();
        }
    }

    pub fn previous(&mut self) {
        if !self.buttons.is_empty() {
            self.focus = (self.focus + self.buttons.len() - 1) % self.buttons.len();
        }
    }
}

fn dim_area(buf: &mut Buffer, area: Rect) {
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_style(cell.style().add_modifier(Modifier::DIM));
            }
        }
    }
}

impl Widget for &ModalDialog {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width < 12 || area.height < 5 {
            return;
        }
        dim_area(buf, area);
        let widest = self
            .lines
            .iter()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
        let buttons_width: usize = self
            .buttons
            .iter()
            .map(|button| button.chars().count() + 4)
            .sum::<usize>()
            + self.buttons.len().saturating_sub(1) * 2;
        let width = (area.width as usize - 2)
            .min(
                34usize
                    .max(widest + 6)
                    .max(buttons_width + 6)
                    .max(self.title.chars().count() + 8),
            )
            .max(4);
        let height = (area.height as usize).min(self.lines.len() + 4).max(5);
        let rect = Rect {
            x: area.x + ((area.width as usize - width) / 2) as u16,
            y: area.y + ((area.height as usize - height) / 2) as u16,
            width: width as u16,
            height: height as u16,
        };
        let mut rows: Vec<String> = self
            .lines
            .iter()
            .map(|line| cut(line, width.saturating_sub(6)))
            .collect();
        rows.push(String::new());
        let button_row: String = self
            .buttons
            .iter()
            .enumerate()
            .map(|(index, button)| {
                if index == self.focus {
                    format!("[ {} ]", button)
                } else {
                    format!("  {}  ", button)
                }
            })
            .collect();
        rows.push(button_row);
        let title = if self.pinned {
            format!("{} · pinned", self.title)
        } else {
            self.title.clone()
        };
        let pane = PaneBox {
            title,
            bottom: String::new(),
            focused: true,
            rows,
            style: Style::default().fg(crate::theme::text()),
        };
        Widget::render(&pane, rect, buf);
    }
}

/// Everything one screen shows, in drawing order.
pub struct LayeredView {
    pub bar: Vec<String>,
    pub panes: Vec<PaneBox>,
    pub float: Option<FloatOverlay>,
    pub modal: Option<ModalDialog>,
    pub notifications: bool,
}

impl Default for LayeredView {
    fn default() -> Self {
        Self::new()
    }
}

impl LayeredView {
    pub fn new() -> Self {
        Self {
            bar: Vec::new(),
            panes: Vec::new(),
            float: None,
            modal: None,
            notifications: false,
        }
    }
}

/// Draw the layers bottom to top: bar, panes, float, modal, notifications.
pub fn draw_layered(frame: &mut ratatui::Frame, view: LayeredView) {
    let area = frame.area();
    if !view.bar.is_empty() {
        let rect = Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: (view.bar.len() as u16).min(area.height),
        };
        frame.render_widget(
            Paragraph::new(view.bar.join("\n")).style(Style::default().fg(crate::theme::text())),
            rect,
        );
    }
    for pane in &view.panes {
        frame.render_widget(pane, area);
    }
    if let Some(float) = &view.float {
        frame.render_widget(float, area);
    }
    if let Some(modal) = &view.modal {
        frame.render_widget(modal, area);
    }
    if view.notifications {
        crate::notify::draw_notify(frame, area);
    }
}
