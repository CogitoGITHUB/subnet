use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::symbols::border;
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Padding, Paragraph, Widget};

pub struct BoxFrame {
    pub title: String,
    pub rows: Vec<String>,
}

pub struct BoxView<'a> {
    frame: &'a BoxFrame,
    style: Style,
    skip: usize,
    joined: bool,
}

impl BoxFrame {
    pub fn height(&self) -> usize {
        self.rows.len() + 2
    }

    pub fn view(&self, style: Style) -> BoxView<'_> {
        BoxView { frame: self, style, skip: 0, joined: false }
    }
}

impl BoxView<'_> {
    pub fn skip(mut self, rows: usize) -> Self {
        self.skip = rows;
        self
    }

    pub fn joined(mut self, joined: bool) -> Self {
        self.joined = joined;
        self
    }
}

impl Widget for BoxView<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let total = self.frame.height();
        if area.width < 4 || area.height == 0 || self.skip >= total {
            return;
        }
        let shown = (total - self.skip).min(area.height as usize);
        let area = Rect { height: shown as u16, ..area };
        let mut sides = Borders::LEFT | Borders::RIGHT;
        if self.skip == 0 {
            sides |= Borders::TOP;
        }
        if self.skip + shown == total {
            sides |= Borders::BOTTOM;
        }
        let mut set = border::ROUNDED;
        if self.joined {
            set.top_left = "├";
            set.top_right = "┤";
        }
        let mut block = Block::new()
            .borders(sides)
            .border_set(set)
            .padding(Padding::left(1))
            .style(self.style);
        if self.skip == 0 {
            let room = area.width as usize - 3;
            let label: String = format!(" {} ", self.frame.title)
                .chars()
                .take(room)
                .collect();
            block = block.title(format!("─{label}"));
        }
        let rows: Vec<Line> = self
            .frame
            .rows
            .iter()
            .skip(self.skip.saturating_sub(1))
            .take(shown)
            .map(|row| Line::raw(row.as_str()))
            .collect();
        let inner = block.inner(area);
        block.render(area, buf);
        Paragraph::new(rows).render(inner, buf);
    }
}
