//! Drawing: box chrome in the console's style, colours from the style engine.
//!
//! The chrome mirrors console-screen's `box_frame.rs`: rounded corners for an
//! unfocused box, thick ones for the focused box, a title in the top edge and
//! an optional label on its right.

use crate::app::{App, TurnKind};
use crate::style::{self, Color};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Clone)]
struct Row {
    text: String,
    color: Color,
}

impl Row {
    fn plain(text: impl Into<String>) -> Self {
        Row {
            text: text.into(),
            color: style::roles().text,
        }
    }
}

pub fn render(app: &App, width: u16, height: u16) -> Vec<String> {
    let width = width as usize;
    let height = height as usize;
    if width < 8 || height < 4 {
        return Vec::new();
    }
    let roles = style::roles();
    let inner = width.saturating_sub(2);

    let input_wrapped = wrap(&app.input, inner.saturating_sub(2));
    let input_rows = input_wrapped.len().clamp(1, 4);
    let input_h = input_rows + 2;

    let permission_h = app
        .permission
        .as_ref()
        .map(|p| wrap(&p.question, inner.saturating_sub(2)).len() + 3)
        .unwrap_or(0);

    let status_h = 1;
    let output_h = height
        .saturating_sub(input_h + permission_h + status_h)
        .max(2);

    let mut lines = Vec::with_capacity(height);

    // The conversation.
    let output = output_lines(app, inner);
    let visible = output_h.saturating_sub(2);
    let max_scroll = output.len().saturating_sub(visible);
    let from_bottom = app.scroll.min(max_scroll);
    let end = output.len() - from_bottom;
    let start = end.saturating_sub(visible);
    let mut body: Vec<Row> = output[start..end].to_vec();
    while body.len() < visible {
        body.push(Row::plain(""));
    }
    let status = app.status();
    lines.extend(frame(
        "ai",
        Some(&format!("{} · {}", status.agent, status.mode)),
        &body,
        width,
        false,
        roles.dim,
        roles.text,
    ));

    // The permission question, when the agent waits for an answer.
    if let Some(permission) = app.permission.as_ref() {
        let mut rows: Vec<Row> = wrap(&permission.question, inner.saturating_sub(2))
            .into_iter()
            .map(|text| Row {
                text,
                color: roles.text,
            })
            .collect();
        let options = permission
            .options
            .iter()
            .enumerate()
            .map(|(i, option)| format!("[{}] {}", i + 1, option))
            .collect::<Vec<_>>()
            .join("  ");
        rows.push(Row {
            text: options,
            color: roles.dim,
        });
        while rows.len() < permission_h.saturating_sub(2) {
            rows.push(Row::plain(""));
        }
        lines.extend(frame(
            "permission",
            None,
            &rows,
            width,
            true,
            roles.error,
            roles.error,
        ));
    }

    // The prompt.
    let mut rows: Vec<Row> = if app.input.is_empty() {
        vec![Row {
            text: "type a prompt · enter sends · alt-enter newline".to_string(),
            color: roles.dim,
        }]
    } else {
        input_wrapped
            .into_iter()
            .map(|text| Row {
                text,
                color: roles.text,
            })
            .collect()
    };
    while rows.len() < input_rows {
        rows.push(Row::plain(""));
    }
    if let Some(last) = rows.last_mut() {
        last.text.push('▌');
    }
    lines.extend(frame(
        "prompt", None, &rows, width, true, roles.dim, roles.text,
    ));

    // The status line.
    let elapsed = app.elapsed().as_secs();
    let model = status.model.as_deref().unwrap_or("-");
    let tokens = app
        .usage
        .tokens
        .map(|t| t.to_string())
        .unwrap_or_else(|| "-".to_string());
    let cost = app
        .usage
        .cost
        .map(|c| format!("{:.4}", c))
        .unwrap_or_else(|| "-".to_string());
    let line = format!(
        " {} · model {} · tokens {} · cost {} · {}:{:02}",
        status.agent,
        model,
        tokens,
        cost,
        elapsed / 60,
        elapsed % 60
    );
    lines.push(style::paint(roles.dim, &fit(&line, width)));

    lines.truncate(height);
    lines
}

fn output_lines(app: &App, width: usize) -> Vec<Row> {
    let roles = style::roles();
    let mut rows = Vec::new();
    for turn in &app.turns {
        let (prefix, color) = match turn.kind {
            TurnKind::User => ("› ", roles.text),
            TurnKind::Assistant => ("", roles.text),
            TurnKind::Thought => ("· ", roles.dim),
            TurnKind::Tool => ("⚙ ", roles.dim),
            TurnKind::Context => ("¶ ", roles.dim),
            TurnKind::Error => ("! ", roles.error),
            TurnKind::Permission => ("? ", roles.error),
        };
        let text = format!("{}{}", prefix, turn.text);
        for line in wrap(&text, width.saturating_sub(2)) {
            rows.push(Row { text: line, color });
        }
    }
    rows
}

fn frame(
    title: &str,
    right: Option<&str>,
    rows: &[Row],
    width: usize,
    focused: bool,
    border: Color,
    title_color: Color,
) -> Vec<String> {
    let (tl, tr, bl, br, hz, vt) = if focused {
        ("┏", "┓", "┗", "┛", "━", "┃")
    } else {
        ("╭", "╮", "╰", "╯", "─", "│")
    };
    let inner = width.saturating_sub(2);
    let mut lines = Vec::with_capacity(rows.len() + 2);

    let title_raw = if title.is_empty() {
        String::new()
    } else {
        format!(" {} ", title)
    };
    let right_s = right.map(|r| format!(" {} ", r)).unwrap_or_default();
    let right_w = display_width(&right_s);
    let title_s = truncate(&title_raw, inner.saturating_sub(right_w + 2));
    let used = display_width(&title_s) + right_w;
    let fill = inner.saturating_sub(used + 2);
    lines.push(format!(
        "{}{}{}{}{}{}{}",
        style::paint(border, tl),
        style::paint(border, hz),
        style::paint(title_color, &title_s),
        style::paint(border, &hz.repeat(fill)),
        style::paint(border, &right_s),
        style::paint(border, hz),
        style::paint(border, tr),
    ));

    for row in rows {
        let text = fit(&row.text, inner);
        lines.push(format!(
            "{}{}{}",
            style::paint(border, vt),
            style::paint(row.color, &text),
            style::paint(border, vt),
        ));
    }

    lines.push(format!(
        "{}{}{}",
        style::paint(border, bl),
        style::paint(border, &hz.repeat(inner)),
        style::paint(border, br),
    ));
    lines
}

fn display_width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

fn fit(s: &str, width: usize) -> String {
    let mut out = truncate(s, width);
    let used = display_width(&out);
    out.extend(std::iter::repeat_n(' ', width - used));
    out
}

fn truncate(s: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let c = if c == '\t' { ' ' } else { c };
        let w = UnicodeWidthChar::width(c).unwrap_or(0);
        if used + w > width {
            break;
        }
        out.push(c);
        used += w;
    }
    out
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut line = String::new();
        let mut used = 0;
        for word in paragraph.split(' ') {
            let word_w = display_width(word);
            if used > 0 && used + 1 + word_w > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            if used > 0 {
                line.push(' ');
                used += 1;
            }
            if word_w > width {
                for c in word.chars() {
                    let w = UnicodeWidthChar::width(c).unwrap_or(0);
                    if used + w > width {
                        lines.push(std::mem::take(&mut line));
                        used = 0;
                    }
                    line.push(c);
                    used += w;
                }
            } else {
                line.push_str(word);
                used += word_w;
            }
        }
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::EchoAgent;
    use crate::app::App;

    fn strip(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                for c in chars.by_ref() {
                    if c == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn wrap_breaks_on_width() {
        assert_eq!(wrap("one two three", 7), vec!["one two", "three"]);
    }

    #[test]
    fn wrap_hard_breaks_a_long_word() {
        assert_eq!(wrap("abcdefgh", 3), vec!["abc", "def", "gh"]);
    }

    #[test]
    fn wrap_keeps_explicit_newlines() {
        assert_eq!(wrap("a\nb", 10), vec!["a", "b"]);
    }

    #[test]
    fn fit_is_exact_width() {
        assert_eq!(fit("abc", 5), "abc  ");
        assert_eq!(fit("abcdef", 3), "abc");
    }

    #[test]
    fn a_box_is_as_wide_as_asked() {
        let lines = frame(
            "t",
            Some("r"),
            &[Row::plain("body")],
            20,
            false,
            Color::Ansi(90),
            Color::Ansi(37),
        );
        assert_eq!(lines.len(), 3);
        for line in &lines {
            assert_eq!(display_width(&strip(line)), 20);
        }
    }

    #[test]
    fn render_survives_a_tiny_terminal() {
        let app = App::new(Box::new(EchoAgent::new()));
        assert!(render(&app, 4, 2).is_empty());
        assert!(!render(&app, 40, 12).is_empty());
    }
}
