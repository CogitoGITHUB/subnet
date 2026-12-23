use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::symbols::border;
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Padding, Paragraph, Widget};

pub struct BoxFrame {
    pub title: String,
    pub right: String,
    pub bottom: String,
    pub rows: Vec<Line<'static>>,
}

pub struct BoxView<'a> {
    frame: &'a BoxFrame,
    style: Style,
}

pub struct StatusBar {
    pub top_title: String,
    pub top: Vec<Line<'static>>,
    pub label: String,
    pub bottom: Vec<Line<'static>>,
}

pub struct StatusView<'a> {
    bar: &'a StatusBar,
    style: Style,
}

pub fn inner(area: Rect) -> Rect {
    Rect {
        x: area.x + 2,
        y: area.y + 1,
        width: area.width.saturating_sub(4),
        height: area.height.saturating_sub(2),
    }
}

fn title_text(title: &str, width: u16) -> String {
    let room = (width as usize).saturating_sub(2);
    if room < 8 {
        return String::new();
    }
    let t: String = title.chars().take(room - 5).collect();
    format!("─┤ {t} ├")
}

fn edge_text(buf: &mut Buffer, area: Rect, text: &str, right: bool, y: u16, style: Style) {
    if text.is_empty() {
        return;
    }
    let room = (area.width as usize).saturating_sub(10);
    let t: String = text.chars().take(room).collect();
    let s = format!("┤ {t} ├");
    let n = s.chars().count() as u16;
    if n + 6 > area.width {
        return;
    }
    let x = if right { area.x + area.width - 2 - n } else { area.x + 2 };
    let style = if text.contains("update needed") {
        Style::default().fg(crate::theme::error())
    } else {
        style
    };
    buf.set_string(x, y, s, style);
}

impl BoxFrame {
    pub fn new(title: &str, rows: Vec<Line<'static>>) -> BoxFrame {
        BoxFrame { title: title.to_string(), right: String::new(), bottom: String::new(), rows }
    }

    pub fn lines(title: &str, rows: Vec<String>) -> BoxFrame {
        let rows = rows.into_iter().map(Line::from).collect();
        BoxFrame { title: title.to_string(), right: String::new(), bottom: String::new(), rows }
    }

    pub fn empty(title: &str) -> BoxFrame {
        BoxFrame { title: title.to_string(), right: String::new(), bottom: String::new(), rows: Vec::new() }
    }

    pub fn right(mut self, t: &str) -> BoxFrame {
        self.right = t.to_string();
        self
    }

    pub fn bottom(mut self, t: &str) -> BoxFrame {
        self.bottom = t.to_string();
        self
    }

    pub fn height(&self) -> u16 {
        self.rows.len() as u16 + 2
    }

    pub fn view(&self, style: Style) -> BoxView<'_> {
        BoxView { frame: self, style }
    }
}

impl Widget for BoxView<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        if area.width < 4 || area.height < 2 {
            return;
        }
        let block = Block::new()
            .borders(Borders::ALL)
            .border_set(border::ROUNDED)
            .padding(Padding::horizontal(1))
            .style(self.style)
            .title(title_text(&self.frame.title, area.width));
        let inside = block.inner(area);
        block.render(area, buf);
        Paragraph::new(self.frame.rows.clone()).render(inside, buf);
        let by = area.y + area.height - 1;
        edge_text(buf, area, &self.frame.right, true, area.y, self.style);
        edge_text(buf, area, &self.frame.bottom, false, by, self.style);
    }
}

impl StatusBar {
    pub fn height(&self) -> u16 {
        (self.top.len() + self.bottom.len()) as u16 + 3
    }

    pub fn view(&self, style: Style) -> StatusView<'_> {
        StatusView { bar: self, style }
    }
}

impl Widget for StatusView<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let s = self.bar;
        if area.width < 8 || area.height < s.height() {
            return;
        }
        let top_h = s.top.len() as u16 + 1;
        let top = Rect { height: top_h, ..area };
        let block = Block::new()
            .borders(Borders::TOP | Borders::LEFT | Borders::RIGHT)
            .border_set(border::ROUNDED)
            .padding(Padding::horizontal(1))
            .style(self.style)
            .title(title_text(&s.top_title, area.width));
        let inside = block.inner(top);
        block.render(top, buf);
        Paragraph::new(s.top.clone()).render(inside, buf);
        let w = area.width as usize;
        let cut: String = s.label.chars().take(w.saturating_sub(8)).collect();
        let label = format!("┤ {cut} ├");
        let n = label.chars().count();
        let fill = w.saturating_sub(2 + n);
        let left = fill / 2;
        let line = format!(
            "├{}{}{}┤",
            "─".repeat(left),
            label,
            "─".repeat(fill - left)
        );
        let rule = Rect { y: area.y + top_h, height: 1, ..area };
        Paragraph::new(line).style(self.style).render(rule, buf);
        let low = Rect {
            y: area.y + top_h + 1,
            height: s.bottom.len() as u16 + 1,
            ..area
        };
        let block = Block::new()
            .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
            .border_set(border::ROUNDED)
            .padding(Padding::horizontal(1))
            .style(self.style);
        let inside = block.inner(low);
        block.render(low, buf);
        Paragraph::new(s.bottom.clone()).render(inside, buf);
    }
}
