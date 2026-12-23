//! One job: the session element: a terminal session an agent runs in.
//!
//! A session is a named place with a layout, a starting folder and a choice
//! about whether it stays after its agent exits. Agents point at it with their
//! `session` field.

use super::field::{self, Field, FieldError};

/// The layout used when a session names none.
pub const DEFAULT_LAYOUT: &str = "single";

/// The folder used when a session names none.
pub const DEFAULT_CWD: &str = ".";

/// The layouts a session can have.
pub const LAYOUTS: [&str; 4] = ["single", "columns", "rows", "grid"];

/// The fields a session owns, in the order it writes them.
pub const FIELDS: [&str; 4] = ["name", "layout", "cwd", "keep"];

/// One session: its handle, its screen and its folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The handle agents use to name this session.
    pub name: String,
    /// How the screen is split.
    pub layout: String,
    /// The folder it starts in.
    pub cwd: String,
    /// Whether it stays open after its agent exits.
    pub keep: bool,
}

impl Session {
    /// Reads a session from the fields of a `session` block.
    pub fn read(fields: &[Field]) -> Result<Session, FieldError> {
        field::only(fields, "session", &FIELDS)?;
        let name = field::required_literal(fields, "session", "name")?;
        let layout = field::one_of(fields, "session", "layout", DEFAULT_LAYOUT, &LAYOUTS)?;
        let cwd = field::word(fields, "session", "cwd", DEFAULT_CWD)?;
        let keep = field::flag(fields, "session", "keep", false)?;
        Ok(Session {
            name,
            layout,
            cwd,
            keep,
        })
    }

    /// Writes the session back as fields, in one fixed order, so a read after
    /// a write gives the same session.
    pub fn write(&self) -> Vec<Field> {
        vec![
            Field::new("name", self.name.as_str()),
            Field::new("layout", self.layout.as_str()),
            Field::new("cwd", self.cwd.as_str()),
            Field::new("keep", if self.keep { "yes" } else { "no" }),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> Vec<Field> {
        pairs
            .iter()
            .map(|(keyword, value)| Field::new(*keyword, *value))
            .collect()
    }

    #[test]
    fn a_name_is_the_whole_required_part() {
        let session = Session::read(&fields(&[("name", "work")])).unwrap();
        assert_eq!(session.layout, "single");
        assert_eq!(session.cwd, ".");
        assert!(!session.keep);
    }

    #[test]
    fn keep_reads_a_flag() {
        let session = Session::read(&fields(&[("name", "work"), ("keep", "yes")])).unwrap();
        assert!(session.keep);
    }

    #[test]
    fn an_unknown_layout_is_refused() {
        let error = Session::read(&fields(&[("name", "w"), ("layout", "spiral")])).unwrap_err();
        assert_eq!(error.keyword, "layout");
        assert!(error.message.contains("grid"));
    }

    #[test]
    fn a_missing_name_is_refused() {
        let error = Session::read(&fields(&[("layout", "grid")])).unwrap_err();
        assert_eq!(error.keyword, "name");
    }

    #[test]
    fn read_write_read_is_the_same_session() {
        let session = Session::read(&fields(&[
            ("name", "work"),
            ("layout", "columns"),
            ("cwd", "~/subnet/subnet-engine"),
            ("keep", "yes"),
        ]))
        .unwrap();
        let again = Session::read(&session.write()).unwrap();
        assert_eq!(again, session);
    }
}
