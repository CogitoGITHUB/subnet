//! One job: the painted pieces of split panes.
//!
//! A pane is a rectangle on the screen; painting it draws a box around it,
//! with a title in the top rule and the pane's lines inside. The pieces are
//! also put together into a frame: for every row, the lines of the panes that
//! cover it, left to right.
//!
//! Widths and heights are counted in characters, as the terminal counts
//! them, so a line with wide text is cut by characters and not by bytes.
#![allow(dead_code)]

use std::collections::HashMap;

/// A pane's place: its id and the cell it owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rect {
    pub id: String,
    pub left: i64,
    pub top: i64,
    pub width: i64,
    pub height: i64,
}

/// Text cut or padded with spaces to exactly `width` characters.
pub fn fit_plain(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count > width {
        text.chars().take(width).collect()
    } else {
        let mut out = String::with_capacity(text.len() + (width - count));
        out.push_str(text);
        out.extend(std::iter::repeat(' ').take(width - count));
        out
    }
}

/// The box of one pane: a titled top rule, a body row per line, a bottom
/// rule. A focused pane draws heavy corners, rules and edges; an unfocused
/// one draws light ones.
pub fn pane_box(
    title: &str,
    lines: &[String],
    width: usize,
    height: usize,
    focused: bool,
) -> Vec<String> {
    let inner = width.saturating_sub(2).max(1);
    let (corner_left_top, corner_right_top, corner_left_bottom, corner_right_bottom, rule, edge) =
        if focused {
            ("┏", "┓", "┗", "┛", "━", "┃")
        } else {
            ("╭", "╮", "╰", "╯", "─", "│")
        };
    let shown_title: String = if title.chars().count() + 3 > inner {
        title.chars().take(inner.saturating_sub(3)).collect()
    } else {
        title.to_string()
    };
    let used = 3 + shown_title.chars().count();
    let mut out = Vec::with_capacity(height.max(2));
    out.push(format!(
        "{}{} {} {}{}",
        corner_left_top,
        rule,
        shown_title,
        rule.repeat(inner.saturating_sub(used)),
        corner_right_top
    ));
    for i in 0..height.saturating_sub(2) {
        let line = lines.get(i).map(String::as_str).unwrap_or("");
        out.push(format!("{}{}{}", edge, fit_plain(line, inner), edge));
    }
    out.push(format!(
        "{}{}{}",
        corner_left_bottom,
        rule.repeat(inner),
        corner_right_bottom
    ));
    out
}

/// Every row of the frame: the lines of the panes covering that row,
/// concatenated left to right. None when a pane has no box or no such line.
pub fn compose(rects: &[Rect], boxes: &HashMap<String, Vec<String>>, height: usize) -> Option<String> {
    let mut rows = Vec::with_capacity(height);
    for y in 0..height as i64 {
        let mut here: Vec<&Rect> = rects
            .iter()
            .filter(|rect| y >= rect.top && y < rect.top + rect.height)
            .collect();
        here.sort_by_key(|rect| rect.left);
        let mut row = String::new();
        for rect in here {
            let lines = boxes.get(&rect.id)?;
            row.push_str(lines.get((y - rect.top) as usize)?);
        }
        rows.push(row);
    }
    Some(rows.join("\n"))
}

/// A list of lines as a JSON array, the shape the wire carries.
pub fn lines_from_json(text: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(text).unwrap_or_default()
}

/// A list of lines as a JSON array.
pub fn lines_to_json(lines: &[String]) -> String {
    serde_json::to_string(lines).unwrap_or_else(|_| "[]".to_string())
}

/// Rectangles as a JSON array of [id, left, top, width, height].
pub fn rects_from_json(text: &str) -> Vec<Rect> {
    let mut out = Vec::new();
    if let Ok(serde_json::Value::Array(items)) = serde_json::from_str(text) {
        for item in items {
            if let serde_json::Value::Array(fields) = item {
                if fields.len() == 5 {
                    let number = |value: &serde_json::Value| value.as_i64().unwrap_or(0);
                    out.push(Rect {
                        id: fields[0].as_str().unwrap_or("").to_string(),
                        left: number(&fields[1]),
                        top: number(&fields[2]),
                        width: number(&fields[3]),
                        height: number(&fields[4]),
                    });
                }
            }
        }
    }
    out
}

/// Boxes as a JSON object of id to its lines.
pub fn boxes_from_json(text: &str) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    if let Ok(serde_json::Value::Object(members)) = serde_json::from_str(text) {
        for (key, value) in members {
            if let serde_json::Value::Array(lines) = value {
                out.insert(
                    key,
                    lines
                        .iter()
                        .filter_map(|line| line.as_str().map(str::to_string))
                        .collect(),
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(pairs: &[(&str, &[&str])]) -> HashMap<String, Vec<String>> {
        pairs
            .iter()
            .map(|(id, lines)| {
                (
                    id.to_string(),
                    lines.iter().map(|line| line.to_string()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn text_is_cut_or_padded_to_the_width() {
        assert_eq!(fit_plain("abc", 5), "abc  ");
        assert_eq!(fit_plain("abc", 3), "abc");
        assert_eq!(fit_plain("abcdef", 3), "abc");
        assert_eq!(fit_plain("abc", 0), "");
        assert_eq!(fit_plain("", 2), "  ");
        // Characters, not bytes: one wide letter is one column here.
        assert_eq!(fit_plain("héllo", 3), "hél");
        assert_eq!(fit_plain("héllo", 7), "héllo  ");
    }

    #[test]
    fn a_plain_box_has_a_titled_rule_and_a_body() {
        let lines = vec!["abc".to_string()];
        assert_eq!(
            pane_box("hi", &lines, 10, 4, false),
            vec![
                "╭─ hi ───╮",
                "│abc     │",
                "│        │",
                "╰────────╯",
            ]
        );
    }

    #[test]
    fn a_focused_box_is_drawn_heavy() {
        assert_eq!(
            pane_box("x", &[], 8, 3, true),
            vec!["┏━ x ━━┓", "┃      ┃", "┗━━━━━━┛"]
        );
    }

    #[test]
    fn a_long_title_is_cut_to_the_inside() {
        assert_eq!(
            pane_box("abcdef", &[], 6, 2, false),
            vec!["╭─ a ╮", "╰────╯"]
        );
    }

    #[test]
    fn a_box_is_at_least_two_rows() {
        assert_eq!(pane_box("", &[], 4, 0, false), vec!["╭─  ╮", "╰──╯"]);
        assert_eq!(pane_box("", &[], 4, 1, false), vec!["╭─  ╮", "╰──╯"]);
    }

    #[test]
    fn rows_join_the_panes_over_them_left_to_right() {
        let rects = vec![
            Rect { id: "b".to_string(), left: 5, top: 0, width: 5, height: 3 },
            Rect { id: "a".to_string(), left: 0, top: 0, width: 5, height: 3 },
        ];
        let boxes = boxes(&[("a", &["a0", "a1", "a2"]), ("b", &["b0", "b1", "b2"])]);
        assert_eq!(compose(&rects, &boxes, 2), Some("a0b0\na1b1".to_string()));
    }

    #[test]
    fn a_pane_draws_only_on_its_own_rows() {
        let rects = vec![Rect { id: "c".to_string(), left: 0, top: 1, width: 2, height: 1 }];
        let boxes = boxes(&[("c", &["only"])]);
        assert_eq!(compose(&rects, &boxes, 3), Some("\nonly\n".to_string()));
    }

    #[test]
    fn a_missing_box_or_line_is_not_a_frame() {
        let rects = vec![Rect { id: "a".to_string(), left: 0, top: 0, width: 2, height: 1 }];
        assert_eq!(compose(&rects, &boxes(&[]), 1), None);
        assert_eq!(compose(&rects, &boxes(&[("a", &[])]), 1), None);
    }

    #[test]
    fn no_rows_is_no_text() {
        assert_eq!(compose(&[], &boxes(&[]), 0), Some(String::new()));
    }

    #[test]
    fn lines_cross_the_wire_as_json() {
        let lines = vec!["one".to_string(), "".to_string(), "three".to_string()];
        assert_eq!(lines_to_json(&lines), r#"["one","","three"]"#);
        assert_eq!(lines_from_json(&lines_to_json(&lines)), lines);
        assert_eq!(lines_from_json("not json"), Vec::<String>::new());
    }

    #[test]
    fn rects_cross_the_wire_as_json() {
        let rects = rects_from_json(r#"[["a",0,1,4,2],["b",4,1,3,2],["bad"]]"#);
        assert_eq!(
            rects,
            vec![
                Rect { id: "a".to_string(), left: 0, top: 1, width: 4, height: 2 },
                Rect { id: "b".to_string(), left: 4, top: 1, width: 3, height: 2 },
            ]
        );
        assert_eq!(rects_from_json("not json"), Vec::<Rect>::new());
    }

    #[test]
    fn boxes_cross_the_wire_as_json() {
        let read = boxes_from_json(r#"{"a":["x",""],"b":["y"]}"#);
        assert_eq!(read.get("a"), Some(&vec!["x".to_string(), "".to_string()]));
        assert_eq!(read.get("b"), Some(&vec!["y".to_string()]));
        assert_eq!(read.len(), 2);
        assert!(boxes_from_json("not json").is_empty());
    }
}
