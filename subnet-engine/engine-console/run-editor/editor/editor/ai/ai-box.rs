//! The boxes the ai command draws.
//!
//! The chrome is the console's: the corners and edges come from the editor's
//! box lines (`tui/float/box-shared.rs`), and the colours are the style
//! engine's roles (`tui/style/style.rs`), so the AI box looks like the other
//! boxes of the console. A box is a title, a body of lines, and a footer of
//! status lines above the prompt line.

use self::box_shared::{body_line, edge_line};
use self::style as style_engine;

#[path = "../tui/float/box-shared.rs"]
mod box_shared;
#[path = "../tui/style/style.rs"]
mod style;

/// One line of a box with the style role it is drawn in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoxLine {
    pub role: &'static str,
    pub text: String,
}

impl BoxLine {
    pub fn new(role: &'static str, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
        }
    }
}

/// A box ready to be drawn.
#[derive(Clone, Debug, Default)]
pub struct BoxModel {
    /// The name in the top edge.
    pub title: String,
    /// The name at the right of the top edge.
    pub right: String,
    /// The conversation, top to bottom.
    pub body: Vec<BoxLine>,
    /// The status lines between the body and the prompt.
    pub status: Vec<BoxLine>,
    /// The prompt line, when the box takes input.
    pub input: Option<BoxLine>,
    /// Whether the box has the focus: a thick frame when it does.
    pub focused: bool,
}

impl BoxModel {
    /// The corners of the frame: thick when focused, rounded when not.
    fn corners(&self) -> (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str) {
        if self.focused {
            ("┏", "┓", "┗", "┛", "━", "┃")
        } else {
            ("╭", "╮", "╰", "╯", "─", "│")
        }
    }

    /// The number of lines the box needs below the top edge.
    fn lower_lines(&self) -> usize {
        self.status.len() + usize::from(self.input.is_some()) + 2
    }

    /// The visible lines of the body, scrolled from the bottom.
    fn visible_body(&self, height: usize, scroll: usize) -> &[BoxLine] {
        let room = height.saturating_sub(self.lower_lines() + 1).max(1);
        if self.body.len() <= room {
            return &self.body;
        }
        let bottom = self.body.len() - scroll.min(self.body.len() - room);
        &self.body[bottom - room..bottom]
    }

    /// The box drawn, without colours: the shape a test or a plain terminal
    /// sees.
    pub fn draw_plain(&self, width: usize, height: usize, scroll: usize) -> Vec<String> {
        self.render(width, height, scroll, false)
    }

    /// The box drawn with the style engine's colours.
    pub fn draw(&self, width: usize, height: usize, scroll: usize) -> Vec<String> {
        self.render(width, height, scroll, true)
    }

    fn render(&self, width: usize, height: usize, scroll: usize, colour: bool) -> Vec<String> {
        let mut out = Vec::new();
        if width < 4 || height < 2 {
            return out;
        }
        let (top_left, top_right, bottom_left, bottom_right, horizontal, vertical) = self.corners();
        // The edge helpers take plain corners; the box's own corners and its
        // own weight are put back over the ones they chose.
        let mut edge = edge_line("─", "─", &self.title, &self.right, width);
        if self.focused {
            edge = edge.replace('─', "━");
        }
        let edge = format!(
            "{}{}{}",
            top_left,
            edge.chars().skip(1).take(width.saturating_sub(2)).collect::<String>(),
            top_right
        );
        out.push(paint("dim", &edge, colour));

        for line in self.visible_body(height, scroll) {
            out.push(paint(
                line.role,
                &framed(&line.text, width, vertical),
                colour,
            ));
        }

        if !self.status.is_empty() || self.input.is_some() {
            let (left, right) = if self.focused { ("┣", "┫") } else { ("├", "┤") };
            let rule = format!(
                "{left}{}{right}",
                horizontal.repeat(width.saturating_sub(2))
            );
            out.push(paint("dim", &rule, colour));
        }
        for line in &self.status {
            out.push(paint(
                line.role,
                &framed(&line.text, width, vertical),
                colour,
            ));
        }
        if let Some(input) = &self.input {
            out.push(paint(
                input.role,
                &framed(&input.text, width, vertical),
                colour,
            ));
        }

        let bottom = format!(
            "{}{}{}",
            bottom_left,
            horizontal.repeat(width.saturating_sub(2)),
            bottom_right
        );
        out.push(paint("dim", &bottom, colour));
        // The body is cut to the height: the frame is always both edges.
        if out.len() > height {
            out.truncate(height);
            let last = out.len() - 1;
            out[last] = paint("dim", &bottom, colour);
        }
        out
    }
}

/// A body line with its own vertical edges: the frame's sides, not the
/// thin ones `body_line` always draws.
fn framed(text: &str, width: usize, vertical: &str) -> String {
    let line = body_line(text, width);
    let side = vertical.chars().next().unwrap_or('│');
    let mut chars: Vec<char> = line.chars().collect();
    if chars.len() >= 2 {
        let last = chars.len() - 1;
        chars[0] = side;
        chars[last] = side;
    }
    chars.into_iter().collect()
}

/// The text in a role's colour, when colour is on and the role has one.
fn paint(role: &str, text: &str, colour: bool) -> String {
    if !colour {
        return text.to_string();
    }
    let sgr = style_engine::sgr(role);
    if sgr.is_empty() {
        text.to_string()
    } else {
        format!("{sgr}{text}{}", style_engine::RESET)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> BoxModel {
        BoxModel {
            title: "ai".to_string(),
            right: "model".to_string(),
            body: vec![
                BoxLine::new("text", "> explain this"),
                BoxLine::new("text", "it is a title block"),
            ],
            status: vec![BoxLine::new("dim", "opencode · 12 tokens · idle")],
            input: Some(BoxLine::new("text", "> ")),
            focused: true,
        }
    }

    #[test]
    fn a_box_has_both_edges_and_the_status_and_input() {
        let drawn = sample().draw_plain(40, 10, 0);
        assert_eq!(drawn.len(), 7);
        assert!(drawn[0].starts_with('┏'));
        assert!(drawn[0].contains("ai"));
        assert!(drawn[0].contains("model"));
        assert!(drawn[0].ends_with('┓'));
        assert!(drawn[1].starts_with('┃'));
        assert_eq!(drawn[3], format!("┣{}┫", "━".repeat(38)));
        assert!(drawn[4].contains("opencode"));
        assert!(drawn[5].contains("> "));
        assert!(drawn[6].starts_with('┗'));
        assert!(drawn[6].ends_with('┛'));
        for line in &drawn {
            assert_eq!(line.chars().count(), 40);
        }
    }

    #[test]
    fn an_unfocused_box_is_rounded() {
        let mut model = sample();
        model.focused = false;
        let drawn = model.draw_plain(20, 8, 0);
        assert!(drawn[0].starts_with('╭'));
        assert!(drawn[0].ends_with('╮'));
    }

    #[test]
    fn scrolling_moves_up_from_the_tail() {
        let mut model = sample();
        model.body = (1..=10)
            .map(|n| BoxLine::new("text", format!("line {n}")))
            .collect();
        model.status.clear();
        model.input = None;
        let tail = model.draw_plain(30, 6, 0);
        assert!(tail[3].contains("line 10"));
        let up = model.draw_plain(30, 6, 3);
        assert!(up[3].contains("line 7"));
        let top = model.draw_plain(30, 6, 100);
        assert!(top[1].contains("line 1"));
    }

    #[test]
    fn a_tiny_box_draws_nothing() {
        assert!(sample().draw_plain(3, 10, 0).is_empty());
        assert!(sample().draw_plain(10, 1, 0).is_empty());
    }

    #[test]
    fn colours_are_the_style_engine_roles() {
        let plain = sample().draw_plain(40, 10, 0);
        let drawn = sample().draw(40, 10, 0);
        assert_eq!(plain.len(), drawn.len());
        // The escapes carry no text: stripping them gives the plain lines.
        for (coloured, plain) in drawn.iter().zip(&plain) {
            assert_eq!(strip(coloured), *plain);
        }
        let sgr = style_engine::sgr("text");
        if !sgr.is_empty() {
            assert!(drawn[1].starts_with(&sgr));
        }
    }

    /// The text without its SGR escapes.
    fn strip(text: &str) -> String {
        let mut out = String::new();
        let mut chars = text.chars();
        while let Some(ch) = chars.next() {
            if ch == '\u{1b}' {
                for next in chars.by_ref() {
                    if next == 'm' {
                        break;
                    }
                }
            } else {
                out.push(ch);
            }
        }
        out
    }
}
