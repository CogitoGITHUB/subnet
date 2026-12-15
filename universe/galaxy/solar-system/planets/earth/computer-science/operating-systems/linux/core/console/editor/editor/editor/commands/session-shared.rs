//! One job: a session's place in a file, and the line one answer reads as.
//!
//! Racket keeps the session's boxes -- the point, the selection, the layer,
//! the level, the view top -- because every caller shares and mutates them,
//! and a box is a Racket object no other process can reach. This side owns
//! the values they start from, and the pure answer-line: Racket prints each
//! value with ~a, its own printer, and this side orders the names and joins
//! them, so the line reads exactly as it did before that part moved.

use serde_json::Value;

/// The layer a session starts on.
pub const LAYER_DEFAULT: &str = "visual";

/// The level a session starts at.
pub const LEVEL_DEFAULT: i64 = 2;

/// Where a session starts: at the top of the file, with no selection.
pub const POINT_DEFAULT: i64 = 0;
pub const VIEW_TOP_DEFAULT: i64 = 0;

/// One selection: the end it started at and the end it reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub anchor: i64,
    pub point: i64,
}

/// A selection that has just begun at one place: both ends together.
pub fn start_region(at: i64) -> Region {
    Region {
        anchor: at,
        point: at,
    }
}

/// One session: the file it reads, its journal, and where the reader is.
///
/// The Racket shim keeps the same fields in boxes; this is the value they
/// start from, and the one place the defaults are written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub file: String,
    pub journal: String,
    pub point: i64,
    pub selection: Option<Region>,
    pub layer: String,
    pub level: i64,
    pub view_top: i64,
}

impl Session {
    /// A session on one file and its journal, at the defaults.
    pub fn new(file: &str, journal: &str) -> Session {
        Session {
            file: file.to_string(),
            journal: journal.to_string(),
            point: POINT_DEFAULT,
            selection: None,
            layer: LAYER_DEFAULT.to_string(),
            level: LEVEL_DEFAULT,
            view_top: VIEW_TOP_DEFAULT,
        }
    }

    pub fn the_layer(&self) -> String {
        self.layer.clone()
    }

    pub fn set_layer(&mut self, layer: &str) -> String {
        self.layer = layer.to_string();
        self.layer.clone()
    }

    pub fn the_level(&self) -> i64 {
        self.level
    }

    pub fn set_level(&mut self, level: i64) -> i64 {
        self.level = level;
        self.level
    }

    pub fn the_view_top(&self) -> i64 {
        self.view_top
    }

    /// The view never starts above the first line.
    pub fn set_view_top(&mut self, line: i64) -> i64 {
        self.view_top = line.max(0);
        self.view_top
    }

    pub fn the_point(&self) -> i64 {
        self.point
    }

    pub fn move_to(&mut self, at: i64) -> i64 {
        self.point = at;
        at
    }

    pub fn the_selection(&self) -> Option<Region> {
        self.selection
    }

    pub fn select_from(&mut self, at: i64) -> i64 {
        self.selection = Some(start_region(at));
        at
    }

    pub fn select_off(&mut self) -> Option<Region> {
        self.selection = None;
        None
    }
}

/// The text of one answer: the text when it answered, nothing when it refused.
pub fn session_text(ok: bool, text: Option<&str>) -> String {
    if ok {
        text.unwrap_or("").to_string()
    } else {
        String::new()
    }
}

/// Two names in order. A symbol and a string compare as their strings, so the
/// caller sends both as text.
pub fn name_less(a: &str, b: &str) -> bool {
    a < b
}

/// One answer as a line: its names in order as name=value, or FAIL and why.
///
/// The values are already the text ~a wrote; this only orders and joins them.
pub fn answer_line(ok: bool, data: &[(String, String)], refused: &str) -> String {
    if !ok {
        return format!("FAIL {}", refused);
    }
    let mut pairs: Vec<&(String, String)> = data.iter().collect();
    pairs.sort_by(|a, b| {
        if name_less(&a.0, &b.0) {
            std::cmp::Ordering::Less
        } else if name_less(&b.0, &a.0) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    pairs
        .iter()
        .map(|(name, value)| format!("{}={}", name, value))
        .collect::<Vec<String>>()
        .join(" ")
}

/// The name/value pairs the Racket side wrote as JSON, in the order it sent.
///
/// A row that is not an object with text members is left out, the way a
/// missing field reads as empty text.
pub fn pairs_from_json(text: &str) -> Vec<(String, String)> {
    let parsed: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(_) => return Vec::new(),
    };
    let rows = match parsed {
        Value::Array(rows) => rows,
        _ => return Vec::new(),
    };
    let mut pairs = Vec::new();
    for row in rows {
        if let Value::Object(members) = row {
            let name = members
                .get("key")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let value = members
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            pairs.push((name, value));
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_string(), value.to_string())
    }

    #[test]
    fn a_session_starts_at_the_defaults() {
        let session = Session::new("a.run", "a.journal");
        assert_eq!(session.file, "a.run");
        assert_eq!(session.journal, "a.journal");
        assert_eq!(session.the_point(), 0);
        assert_eq!(session.the_selection(), None);
        assert_eq!(session.the_layer(), "visual");
        assert_eq!(session.the_level(), 2);
        assert_eq!(session.the_view_top(), 0);
    }

    #[test]
    fn the_layer_and_level_are_set_and_answered() {
        let mut session = Session::new("a.run", "a.journal");
        assert_eq!(session.set_layer("structural"), "structural");
        assert_eq!(session.the_layer(), "structural");
        assert_eq!(session.set_level(3), 3);
        assert_eq!(session.the_level(), 3);
    }

    #[test]
    fn the_view_top_never_goes_above_the_first_line() {
        let mut session = Session::new("a.run", "a.journal");
        assert_eq!(session.set_view_top(7), 7);
        assert_eq!(session.the_view_top(), 7);
        assert_eq!(session.set_view_top(-4), 0);
        assert_eq!(session.the_view_top(), 0);
        assert_eq!(session.set_view_top(0), 0);
    }

    #[test]
    fn moving_and_selecting_keep_the_point() {
        let mut session = Session::new("a.run", "a.journal");
        assert_eq!(session.move_to(12), 12);
        assert_eq!(session.the_point(), 12);
        assert_eq!(session.select_from(9), 9);
        assert_eq!(
            session.the_selection(),
            Some(Region {
                anchor: 9,
                point: 9
            })
        );
        assert_eq!(session.select_off(), None);
        assert_eq!(session.the_selection(), None);
    }

    #[test]
    fn the_session_text_is_the_answer_or_nothing() {
        assert_eq!(session_text(true, Some("hello")), "hello");
        assert_eq!(session_text(true, None), "");
        assert_eq!(session_text(false, Some("ignored")), "");
    }

    #[test]
    fn names_order_as_strings() {
        assert!(name_less("a", "b"));
        assert!(name_less("1", "10"));
        assert!(!name_less("b", "a"));
        assert!(!name_less("a", "a"));
    }

    #[test]
    fn an_answer_line_orders_its_names_and_joins_them() {
        let data = vec![pair("lines", "3"), pair("bytes", "12"), pair("text", "hi")];
        assert_eq!(answer_line(true, &data, "no"), "bytes=12 lines=3 text=hi");
    }

    #[test]
    fn an_empty_answer_is_an_empty_line() {
        assert_eq!(answer_line(true, &[], "no"), "");
    }

    #[test]
    fn a_refused_answer_names_why() {
        let data = vec![pair("what", "the file is gone")];
        assert_eq!(
            answer_line(false, &data, "the file is gone"),
            "FAIL the file is gone"
        );
        assert_eq!(answer_line(false, &[], "the hot path refused"), "FAIL the hot path refused");
    }

    #[test]
    fn pairs_read_back_from_the_json_racket_wrote() {
        let text = r#"[{"key":"a","value":"1"},{"key":"b","value":"two words"}]"#;
        assert_eq!(
            pairs_from_json(text),
            vec![pair("a", "1"), pair("b", "two words")]
        );
        assert_eq!(pairs_from_json("[]"), Vec::<(String, String)>::new());
        assert_eq!(pairs_from_json("not json"), Vec::<(String, String)>::new());
        assert_eq!(pairs_from_json(r#"{"key":"a"}"#), Vec::<(String, String)>::new());
        assert_eq!(
            pairs_from_json(r#"[{"key":"a"},{"value":"b"},3]"#),
            vec![pair("a", ""), pair("", "b")]
        );
    }
}
