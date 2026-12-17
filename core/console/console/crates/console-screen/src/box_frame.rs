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
    focused: bool,
    top_right: Option<String>,
    bottom: Option<String>,
}

impl BoxFrame {
    pub fn height(&self) -> usize {
        self.rows.len() + 2
    }

    pub fn view(&self, style: Style) -> BoxView<'_> {
        BoxView {
            frame: self,
            style,
            skip: 0,
            joined: false,
            focused: false,
            top_right: None,
            bottom: None,
        }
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

    /// A focused box uses `┏━┓┗┛`, an unfocused one `╭─╮╰╯`.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// A label on the right of the top edge.
    pub fn label_top_right(mut self, label: &str) -> Self {
        self.top_right = Some(String::from(label));
        self
    }

    /// A label on the bottom edge.
    pub fn label_bottom(mut self, label: &str) -> Self {
        self.bottom = Some(String::from(label));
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
        let area = Rect {
            height: shown as u16,
            ..area
        };
        let mut sides = Borders::LEFT | Borders::RIGHT;
        if self.skip == 0 {
            sides |= Borders::TOP;
        }
        if self.skip + shown == total {
            sides |= Borders::BOTTOM;
        }
        let mut set = if self.focused {
            border::THICK
        } else {
            border::ROUNDED
        };
        if self.joined {
            set.top_left = if self.focused { "┣" } else { "├" };
            set.top_right = if self.focused { "┫" } else { "┤" };
        }
        let mut block = Block::new()
            .borders(sides)
            .border_set(set)
            .padding(Padding::left(1))
            .style(self.style);
        let horizontal = if self.focused { "━" } else { "─" };
        if self.skip == 0 {
            let room = area.width as usize - 3;
            let label: String = format!(" {} ", self.frame.title)
                .chars()
                .take(room)
                .collect();
            block = block.title_top(Line::raw(format!("{}{}", horizontal, label)));
            if let Some(label) = &self.top_right {
                block = block
                    .title_top(Line::raw(format!(" {}{} ", label, horizontal)).right_aligned());
            }
        }
        if let Some(label) = &self.bottom {
            block = block.title_bottom(Line::raw(format!("{}{} ", horizontal, label)));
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
