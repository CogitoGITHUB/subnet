//! One job: the real-widget view of the editor -- structure in, widgets out.
//!
//! DESIGN NOTE. The face would send, per frame, only structure: the page size,
//! the focused block, the blocks themselves (kind, rect inside the content area,
//! styled spans of text, and the source range each block covers) and a status
//! string -- never box-drawing characters, per-line padding or string surgery.
//! ratatui owns the presentation: Layout splits the page into tabs, content and
//! status, Block draws every border, Paragraph clips and wraps text to the inner
//! area, Tabs shows the block kinds, Gauge shows the focus position, and the
//! terminal's double buffer decides which cells actually change. The meaning
//! side keeps the meaning: which block is focused, what kind each block is,
//! what style each span has and which source range it came from; it never
//! learns a cell coordinate. During the switch the old text-frame path
//! (join/face.rs) can stay alive untouched: both binaries read the same
//! JSON-line stdin, the editor chooses which one to spawn, and a structured
//! page and its cell grid can be compared side by side until the meaning side
//! sends structure only.
//!
//! One page per line on stdin:
//!
//!   {"w":120,"h":40,"focus":1,
//!    "blocks":[{"index":0,"kind":"title","rect":{"x":0,"y":0,"w":120,"h":3},
//!               "spans":[{"text":"...","style":"bold"}],"range":[0,42]}],
//!    "status":"..."}
//!
//! Every field is optional: a block without a rect is placed by Layout, a
//! block without spans is an empty pane, a page without w/h fills the terminal.
//! Block rects are in content coordinates (below the tabs row, above the status
//! row); the chrome is the face's business, not the meaning side's.

use std::io::{self, BufRead, IsTerminal};

use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, BorderType, Borders, Gauge, Paragraph, Tabs, Wrap,
};
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};
use serde_json::Value;

/// One styled run of a block: its text and the style words that style it.
struct SpanSpec {
    text: String,
    style: String,
}

/// One block of the structured view: where it sits, what it is, what it says.
struct BlockSpec {
    index: usize,
    kind: String,
    rect: Option<Rect>,
    spans: Vec<SpanSpec>,
    range: Option<(usize, usize)>,
}

/// One page: the size, the focus, the blocks and the status line.
struct Page {
    w: Option<u16>,
    h: Option<u16>,
    focus: Option<usize>,
    blocks: Vec<BlockSpec>,
    status: Option<String>,
}

impl Page {
    /// Parse one page, tolerating every missing field.
    fn from_value(v: &Value) -> Page {
        let blocks = v
            .get("blocks")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .enumerate()
                    .map(|(position, block)| block_from_value(position, block))
                    .collect()
            })
            .unwrap_or_default();
        Page {
            w: as_u16(v, "w"),
            h: as_u16(v, "h"),
            focus: as_usize(v, "focus"),
            blocks,
            status: v.get("status").map(|s| match s.as_str() {
                Some(text) => text.to_string(),
                None => s.to_string(),
            }),
        }
    }

    /// The position in `blocks` of the focused block. `focus` is a block
    /// index; when no block carries that index it is read as a position.
    fn focused_position(&self) -> Option<usize> {
        let focus = self.focus?;
        self.blocks
            .iter()
            .position(|block| block.index == focus)
            .or_else(|| (focus < self.blocks.len()).then_some(focus))
    }
}

fn as_u16(v: &Value, key: &str) -> Option<u16> {
    v.get(key)
        .and_then(Value::as_u64)
        .map(|n| n.min(u16::MAX as u64) as u16)
}

fn as_usize(v: &Value, key: &str) -> Option<usize> {
    v.get(key).and_then(Value::as_u64).map(|n| n as usize)
}

/// A rect needs a width and a height; x and y default to the origin.
fn parse_rect(v: &Value) -> Option<Rect> {
    let rect = v.get("rect")?;
    let w = as_u16(rect, "w")?;
    let h = as_u16(rect, "h")?;
    if w == 0 || h == 0 {
        return None;
    }
    Some(Rect::new(
        as_u16(rect, "x").unwrap_or(0),
        as_u16(rect, "y").unwrap_or(0),
        w,
        h,
    ))
}

/// A range is `[start, end]` or `{"start":..,"end":..}`.
fn parse_range(v: &Value) -> Option<(usize, usize)> {
    let range = v.get("range")?;
    if let Some(list) = range.as_array() {
        let start = list.first()?.as_u64()? as usize;
        let end = list.get(1)?.as_u64()? as usize;
        return Some((start, end));
    }
    Some((as_usize(range, "start")?, as_usize(range, "end")?))
}

fn block_from_value(position: usize, v: &Value) -> BlockSpec {
    let mut spans = Vec::new();
    if let Some(list) = v.get("spans").and_then(Value::as_array) {
        for span in list {
            if let Some(text) = span.get("text").and_then(Value::as_str) {
                spans.push(SpanSpec {
                    text: text.to_string(),
                    style: span
                        .get("style")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                });
            }
        }
    } else if let Some(text) = v.get("text").and_then(Value::as_str) {
        // A block may carry one plain text and style instead of spans.
        spans.push(SpanSpec {
            text: text.to_string(),
            style: v
                .get("style")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        });
    }
    BlockSpec {
        index: as_usize(v, "index").unwrap_or(position),
        kind: v
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("text")
            .to_string(),
        rect: parse_rect(v),
        spans,
        range: parse_range(v),
    }
}

/// One colour name, shared by the foreground and the background.
fn color(name: &str) -> Option<Color> {
    Some(match name {
        "black" => Color::Black,
        "red" => Color::Red,
        "green" => Color::Green,
        "yellow" => Color::Yellow,
        "blue" => Color::Blue,
        "magenta" => Color::Magenta,
        "cyan" => Color::Cyan,
        "gray" | "grey" => Color::Gray,
        "darkgray" | "dark-grey" | "dark_gray" => Color::DarkGray,
        "white" => Color::White,
        "lightred" => Color::LightRed,
        "lightgreen" => Color::LightGreen,
        "lightyellow" => Color::LightYellow,
        "lightblue" => Color::LightBlue,
        "lightmagenta" => Color::LightMagenta,
        "lightcyan" => Color::LightCyan,
        "reset" => Color::Reset,
        _ => return None,
    })
}

/// One ANSI colour number (30..=37, 90..=97 and their background) as a colour.
fn ansi(n: u16, bright: bool) -> Color {
    match (n, bright) {
        (0, false) => Color::Black,
        (1, false) => Color::Red,
        (2, false) => Color::Green,
        (3, false) => Color::Yellow,
        (4, false) => Color::Blue,
        (5, false) => Color::Magenta,
        (6, false) => Color::Cyan,
        (7, false) => Color::Gray,
        (0, true) => Color::DarkGray,
        (1, true) => Color::LightRed,
        (2, true) => Color::LightGreen,
        (3, true) => Color::LightYellow,
        (4, true) => Color::LightBlue,
        (5, true) => Color::LightMagenta,
        (6, true) => Color::LightCyan,
        (7, true) => Color::White,
        _ => Color::Reset,
    }
}

/// One SGR number applied to a style, the way a terminal would read it.
fn apply_sgr(style: Style, code: u16) -> Style {
    match code {
        0 => Style::new(),
        1 => style.add_modifier(Modifier::BOLD),
        2 => style.add_modifier(Modifier::DIM),
        3 => style.add_modifier(Modifier::ITALIC),
        4 => style.add_modifier(Modifier::UNDERLINED),
        5 => style.add_modifier(Modifier::SLOW_BLINK),
        7 => style.add_modifier(Modifier::REVERSED),
        9 => style.add_modifier(Modifier::CROSSED_OUT),
        22 => style.remove_modifier(Modifier::BOLD | Modifier::DIM),
        23 => style.remove_modifier(Modifier::ITALIC),
        24 => style.remove_modifier(Modifier::UNDERLINED),
        25 => style.remove_modifier(Modifier::SLOW_BLINK),
        27 => style.remove_modifier(Modifier::REVERSED),
        29 => style.remove_modifier(Modifier::CROSSED_OUT),
        30..=37 => style.fg(ansi(code - 30, false)),
        39 => style.fg(Color::Reset),
        40..=47 => style.bg(ansi(code - 40, false)),
        49 => style.bg(Color::Reset),
        90..=97 => style.fg(ansi(code - 90, true)),
        100..=107 => style.bg(ansi(code - 100, true)),
        _ => style,
    }
}

/// A span style: words ("bold red", "italic on-blue") or SGR numbers ("1;31").
fn parse_style(text: &str) -> Style {
    let mut style = Style::new();
    for token in text.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        if token.is_empty() {
            continue;
        }
        if let Ok(code) = token.parse::<u16>() {
            style = apply_sgr(style, code);
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if let Some(name) = lower.strip_prefix("fg:") {
            if let Some(c) = color(name) {
                style = style.fg(c);
            }
        } else if let Some(name) = lower
            .strip_prefix("on-")
            .or_else(|| lower.strip_prefix("bg:"))
        {
            if let Some(c) = color(name) {
                style = style.bg(c);
            }
        } else if let Some(c) = color(&lower) {
            style = style.fg(c);
        } else {
            style = match lower.as_str() {
                "bold" | "b" => style.add_modifier(Modifier::BOLD),
                "dim" => style.add_modifier(Modifier::DIM),
                "italic" | "i" => style.add_modifier(Modifier::ITALIC),
                "underline" | "underlined" | "u" => style.add_modifier(Modifier::UNDERLINED),
                "blink" => style.add_modifier(Modifier::SLOW_BLINK),
                "reverse" | "reversed" => style.add_modifier(Modifier::REVERSED),
                "crossed" | "strikethrough" => style.add_modifier(Modifier::CROSSED_OUT),
                _ => style,
            };
        }
    }
    style
}

/// Place every block: a rect is honoured inside the area, a block without one
/// is given a share of the area by Layout.
fn place_blocks(blocks: &[BlockSpec], area: Rect) -> Vec<Option<Rect>> {
    let mut placed = vec![None; blocks.len()];
    let mut rectless = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        match block.rect {
            Some(rect) => {
                let wanted = Rect::new(
                    area.x.saturating_add(rect.x),
                    area.y.saturating_add(rect.y),
                    rect.width,
                    rect.height,
                )
                .intersection(area);
                if !wanted.is_empty() {
                    placed[i] = Some(wanted);
                }
            }
            None => rectless.push(i),
        }
    }
    if !rectless.is_empty() && !area.is_empty() {
        let constraints: Vec<Constraint> = rectless.iter().map(|_| Constraint::Min(3)).collect();
        let chunks = Layout::vertical(constraints).split(area);
        for (slot, &i) in rectless.iter().enumerate() {
            if !chunks[slot].is_empty() {
                placed[i] = Some(chunks[slot]);
            }
        }
    }
    placed
}

/// The status line when the page sends none.
fn derived_status(page: &Page) -> String {
    match page.focused_position() {
        Some(i) => {
            let block = &page.blocks[i];
            let range = block
                .range
                .map(|(start, end)| format!(" · {start}..{end}"))
                .unwrap_or_default();
            format!(
                "{} #{}{} · block {}/{}",
                block.kind,
                block.index,
                range,
                i + 1,
                page.blocks.len()
            )
        }
        None => format!("{} blocks", page.blocks.len()),
    }
}

/// Draw one page with real widgets: ratatui does the layout, the borders, the
/// clipping, the wrapping and the scroll position.
fn render(f: &mut Frame, page: &Page) {
    let area = f.area();
    let page_area = Rect::new(
        area.x,
        area.y,
        page.w.unwrap_or(area.width).min(area.width),
        page.h.unwrap_or(area.height).min(area.height),
    );
    if page_area.is_empty() {
        return;
    }

    // Chrome: a tabs row of block kinds, the content, a status row.
    let [tabs_area, content_area, status_area] = if page_area.height >= 3 {
        Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(page_area)
    } else {
        [Rect::ZERO, page_area, Rect::ZERO]
    };

    if !tabs_area.is_empty() {
        let titles: Vec<Line> = page
            .blocks
            .iter()
            .map(|block| Line::from(block.kind.clone()))
            .collect();
        let tabs = Tabs::new(titles)
            .select(page.focused_position())
            .divider("│")
            .padding(" ", " ")
            .style(Style::new().fg(Color::Gray))
            .highlight_style(Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD));
        f.render_widget(tabs, tabs_area);
    }

    for (i, (block, slot)) in page.blocks.iter().zip(place_blocks(&page.blocks, content_area)).enumerate() {
        let Some(block_area) = slot else {
            continue;
        };
        if block_area.is_empty() {
            continue;
        }
        let focused = page.focused_position() == Some(i);
        let border_style = if focused {
            Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(Color::DarkGray)
        };
        let mut title = format!(" {} ", block.kind);
        if let Some((start, end)) = block.range {
            title.push_str(&format!("[{start}..{end}] "));
        }
        let frame = Block::default()
            .borders(Borders::ALL)
            .border_type(if focused {
                BorderType::Rounded
            } else {
                BorderType::Plain
            })
            .border_style(border_style)
            .title(Line::from(title).style(border_style));
        let line = Line::from(
            block
                .spans
                .iter()
                .map(|span| Span::styled(span.text.clone(), parse_style(&span.style)))
                .collect::<Vec<_>>(),
        );
        let paragraph = Paragraph::new(Text::from(vec![line]))
            .block(frame)
            .wrap(Wrap { trim: false });
        f.render_widget(paragraph, block_area);
    }

    if !status_area.is_empty() {
        let [text_area, gauge_area] = if status_area.width >= 28 {
            Layout::horizontal([Constraint::Min(0), Constraint::Length(16)]).areas(status_area)
        } else {
            [status_area, Rect::ZERO]
        };
        let status = page.status.clone().unwrap_or_else(|| derived_status(page));
        let line = Paragraph::new(status)
            .style(Style::new().fg(Color::Gray).add_modifier(Modifier::DIM));
        f.render_widget(line, text_area);
        if !gauge_area.is_empty() && !page.blocks.is_empty() {
            let count = page.blocks.len();
            let position = page.focused_position().unwrap_or(0);
            let ratio = if count > 1 {
                position as f64 / (count - 1) as f64
            } else {
                1.0
            };
            let gauge = Gauge::default()
                .gauge_style(Style::new().fg(Color::Cyan).bg(Color::DarkGray))
                .ratio(ratio.clamp(0.0, 1.0))
                .label(format!("{}/{}", position + 1, count));
            f.render_widget(gauge, gauge_area);
        }
    }
}

fn draw_page<B: Backend>(terminal: &mut Terminal<B>, page: &Page) -> Result<(), B::Error> {
    terminal.draw(|f| render(f, page))?;
    Ok(())
}

fn main() -> io::Result<()> {
    let interactive = io::stdout().is_terminal();
    let fallback = if interactive {
        crossterm::terminal::size().unwrap_or((80, 24))
    } else {
        (80, 24)
    };
    let mut terminal: Option<Terminal<CrosstermBackend<io::Stdout>>> = None;
    let mut current: Option<(u16, u16)> = None;
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let page = Page::from_value(&value);
        let wanted = (
            page.w.unwrap_or(fallback.0).max(1),
            page.h.unwrap_or(fallback.1).max(1),
        );
        if terminal.is_none() {
            let viewport = Viewport::Fixed(Rect::new(0, 0, wanted.0, wanted.1));
            let backend = CrosstermBackend::new(io::stdout());
            terminal = Some(Terminal::with_options(
                backend,
                TerminalOptions { viewport },
            )?);
            current = Some(wanted);
        } else if current != Some(wanted) {
            let t = terminal.as_mut().expect("the terminal exists");
            t.resize(Rect::new(0, 0, wanted.0, wanted.1))?;
            current = Some(wanted);
        }
        let t = terminal.as_mut().expect("the terminal exists");
        if let Err(error) = draw_page(t, &page) {
            // A reader that closed the pipe early is not an error.
            if error.kind() == io::ErrorKind::BrokenPipe {
                return Ok(());
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    const THREE: &str = r#"{"w":40,"h":12,"focus":1,"blocks":[
        {"index":0,"kind":"title","rect":{"x":0,"y":0,"w":40,"h":3},
         "spans":[{"text":"Hello","style":"bold"}]},
        {"index":1,"kind":"paragraph","rect":{"x":0,"y":3,"w":40,"h":3},
         "spans":[{"text":"World","style":"red"}]},
        {"index":2,"kind":"code","rect":{"x":0,"y":6,"w":40,"h":3}}],
        "status":"ready"}"#;

    fn draw(line: &str, w: u16, h: u16) -> Terminal<TestBackend> {
        let page = Page::from_value(&serde_json::from_str(line).unwrap());
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        draw_page(&mut terminal, &page).unwrap();
        terminal
    }

    #[test]
    fn three_blocks_draw_borders_at_their_rects() {
        let terminal = draw(THREE, 40, 12);
        let buffer = terminal.backend().buffer();
        // The tabs row is row 0, so content starts at row 1: rect y 0, 3, 6
        // become rows 1, 4, 7.
        assert_eq!(buffer[(0, 1)].symbol(), "┌");
        assert_eq!(buffer[(39, 1)].symbol(), "┐");
        assert_eq!(buffer[(0, 3)].symbol(), "└");
        assert_eq!(buffer[(39, 3)].symbol(), "┘");
        assert_eq!(buffer[(0, 4)].symbol(), "╭");
        assert_eq!(buffer[(39, 4)].symbol(), "╮");
        assert_eq!(buffer[(0, 6)].symbol(), "╰");
        assert_eq!(buffer[(39, 6)].symbol(), "╯");
        assert_eq!(buffer[(0, 7)].symbol(), "┌");
        assert_eq!(buffer[(39, 7)].symbol(), "┐");
    }

    #[test]
    fn the_focused_block_has_its_own_border_style() {
        let terminal = draw(THREE, 40, 12);
        let buffer = terminal.backend().buffer();
        let focused = buffer[(0, 4)].style();
        let plain = buffer[(0, 1)].style();
        assert_eq!(focused.fg, Some(Color::Cyan));
        assert_eq!(focused.add_modifier, Modifier::BOLD);
        assert_eq!(plain.fg, Some(Color::DarkGray));
        assert_eq!(plain.add_modifier, Modifier::empty());
        assert_eq!(buffer[(0, 4)].symbol(), "╭");
        assert_eq!(buffer[(0, 1)].symbol(), "┌");
    }

    #[test]
    fn focus_is_a_block_index_not_only_a_position() {
        let terminal = draw(
            r#"{"w":20,"h":8,"focus":30,"blocks":[
                {"index":10,"kind":"a"},{"index":20,"kind":"b"},{"index":30,"kind":"c"}]}"#,
            20,
            8,
        );
        let buffer = terminal.backend().buffer();
        // Three rectless blocks share the content area: 6 rows, 2 each.
        assert_eq!(buffer[(0, 1)].symbol(), "┌");
        assert_eq!(buffer[(0, 5)].symbol(), "╭");
    }

    #[test]
    fn a_span_style_reaches_its_cells() {
        let terminal = draw(
            r#"{"w":20,"h":6,"focus":0,"blocks":[{"index":0,"kind":"text",
                "rect":{"x":0,"y":0,"w":20,"h":3},
                "spans":[{"text":"Hi","style":"bold red"}]}]}"#,
            20,
            6,
        );
        let buffer = terminal.backend().buffer();
        // Inner origin: border at (0,1), so text starts at (1,2).
        assert_eq!(buffer[(1, 2)].symbol(), "H");
        assert_eq!(buffer[(1, 2)].style().fg, Some(Color::Red));
        assert_eq!(buffer[(1, 2)].style().add_modifier, Modifier::BOLD);
        assert_eq!(buffer[(2, 2)].symbol(), "i");
        assert_eq!(buffer[(2, 2)].style().fg, Some(Color::Red));
    }

    #[test]
    fn a_long_line_is_wrapped_and_clipped_by_ratatui() {
        let terminal = draw(
            r#"{"w":20,"h":10,"focus":0,"blocks":[{"index":0,"kind":"code",
                "rect":{"x":0,"y":0,"w":10,"h":4},
                "spans":[{"text":"abcdefghijklmnopqrstuvwxyz","style":""}]}]}"#,
            20,
            10,
        );
        let buffer = terminal.backend().buffer();
        // Inner width is 8: the long word wraps on its own...
        assert_eq!(buffer[(1, 2)].symbol(), "a");
        assert_eq!(buffer[(8, 2)].symbol(), "h");
        assert_eq!(buffer[(1, 3)].symbol(), "i");
        assert_eq!(buffer[(8, 3)].symbol(), "p");
        // ...and the inner height is 2: the rest is clipped, borders intact.
        assert_eq!(buffer[(9, 2)].symbol(), "│");
        assert_eq!(buffer[(0, 2)].symbol(), "│");
        assert_eq!(buffer[(1, 4)].symbol(), "─");
    }

    #[test]
    fn a_block_without_a_rect_is_placed_by_layout() {
        let terminal = draw(
            r#"{"w":20,"h":8,"blocks":[{"kind":"text","spans":[{"text":"x"}]}]}"#,
            20,
            8,
        );
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 1)].symbol(), "┌");
        assert_eq!(buffer[(19, 1)].symbol(), "┐");
        assert_eq!(buffer[(0, 6)].symbol(), "└");
        assert_eq!(buffer[(1, 2)].symbol(), "x");
    }

    #[test]
    fn an_empty_page_renders_cleanly() {
        let terminal = draw(r#"{"w":20,"h":5}"#, 20, 5);
        let buffer = terminal.backend().buffer();
        for y in 0..4 {
            for x in 0..20 {
                assert_eq!(buffer[(x, y)].symbol(), " ", "cell ({x},{y})");
            }
        }
        // Only the derived status line says anything.
        assert_eq!(buffer[(0, 4)].symbol(), "0");
        assert_eq!(buffer[(1, 4)].symbol(), " ");
    }
}
