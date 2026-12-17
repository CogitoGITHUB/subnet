use ratatui::style::{Color, Style};
use ratatui::symbols::border;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders};

pub fn section(title: &str, color: Color) -> Block<'static> {
    let style = Style::default().fg(color);
    Block::new()
        .borders(Borders::ALL)
        .border_set(border::ROUNDED)
        .border_style(style)
        .title(Line::from(Span::styled(format!("─ {} ", title), style)))
}

pub fn focused(title: &str, color: Color) -> Block<'static> {
    let style = Style::default().fg(color);
    Block::new()
        .borders(Borders::ALL)
        .border_set(border::THICK)
        .border_style(style)
        .title(Line::from(Span::styled(format!("━ {} ", title), style)))
}
