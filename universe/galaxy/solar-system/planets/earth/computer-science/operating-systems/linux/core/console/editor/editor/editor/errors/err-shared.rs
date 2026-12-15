//! One job: the error the editor reports, and the exception that carries it.
//!
//! An err keeps five parts: what kind of error it is, who reported it, where
//! it happened, what went wrong and what the user can do about it. The
//! exception wraps one err, and its message is the err's "what", exactly as
//! the Racket struct had it. The Racket side keeps the same two structs in
//! errors/err-shared.rkt for every caller that matches on them; this side
//! keeps the record the hot path writes on the wire.

/// One error the editor reports, with the five parts every caller reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Err {
    pub kind: String,
    pub who: String,
    pub where_: String,
    pub what: String,
    pub what_to_do: String,
}

impl Err {
    /// A whole error at once, each part as text.
    pub fn new(
        kind: impl Into<String>,
        who: impl Into<String>,
        where_: impl Into<String>,
        what: impl Into<String>,
        what_to_do: impl Into<String>,
    ) -> Self {
        Err {
            kind: kind.into(),
            who: who.into(),
            where_: where_.into(),
            what: what.into(),
            what_to_do: what_to_do.into(),
        }
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn who(&self) -> &str {
        &self.who
    }

    pub fn where_(&self) -> &str {
        &self.where_
    }

    pub fn what(&self) -> &str {
        &self.what
    }

    pub fn what_to_do(&self) -> &str {
        &self.what_to_do
    }

    /// The parts the wire carries about an error: its kind, what happened and
    /// what to do. Who and where stay on this side, as they did in Racket.
    pub fn data(&self) -> Vec<(String, String)> {
        vec![
            ("kind".to_string(), self.kind.clone()),
            ("what".to_string(), self.what.clone()),
            ("what_to_do".to_string(), self.what_to_do.clone()),
        ]
    }
}

/// The exception the editor raises: one err, and Racket's fail message is the
/// err's "what".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorError {
    pub err: Err,
}

impl EditorError {
    pub fn new(err: Err) -> Self {
        EditorError { err }
    }

    /// The err this exception carries.
    pub fn err(&self) -> &Err {
        &self.err
    }

    /// The exception's message: what went wrong.
    pub fn message(&self) -> &str {
        &self.err.what
    }

    /// The parts the wire carries about this exception.
    pub fn data(&self) -> Vec<(String, String)> {
        self.err.data()
    }
}

/// The exception for one error, from its parts: what error-of raises.
pub fn error_of(
    kind: impl Into<String>,
    who: impl Into<String>,
    where_: impl Into<String>,
    what: impl Into<String>,
    what_to_do: impl Into<String>,
) -> EditorError {
    EditorError::new(Err::new(kind, who, where_, what, what_to_do))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Err {
        Err::new(
            "err-unknown-op",
            "the meaning side",
            "join/racket-entry.rkt",
            "there is no operation named nope",
            "ask for one of: ping, echo",
        )
    }

    #[test]
    fn an_err_keeps_every_part() {
        let err = sample();
        assert_eq!(err.kind, "err-unknown-op");
        assert_eq!(err.who, "the meaning side");
        assert_eq!(err.where_, "join/racket-entry.rkt");
        assert_eq!(err.what, "there is no operation named nope");
        assert_eq!(err.what_to_do, "ask for one of: ping, echo");
    }

    #[test]
    fn the_accessors_read_the_parts() {
        let err = sample();
        assert_eq!(err.kind(), "err-unknown-op");
        assert_eq!(err.who(), "the meaning side");
        assert_eq!(err.where_(), "join/racket-entry.rkt");
        assert_eq!(err.what(), "there is no operation named nope");
        assert_eq!(err.what_to_do(), "ask for one of: ping, echo");
    }

    #[test]
    fn the_wire_data_is_kind_what_and_what_to_do() {
        assert_eq!(
            sample().data(),
            vec![
                ("kind".to_string(), "err-unknown-op".to_string()),
                (
                    "what".to_string(),
                    "there is no operation named nope".to_string()
                ),
                (
                    "what_to_do".to_string(),
                    "ask for one of: ping, echo".to_string()
                ),
            ]
        );
    }

    #[test]
    fn an_exception_is_named_by_what_went_wrong() {
        let raised = EditorError::new(sample());
        assert_eq!(raised.message(), "there is no operation named nope");
        assert_eq!(raised.err(), &sample());
    }

    #[test]
    fn error_of_wraps_the_whole_record() {
        let raised = error_of("kind", "who", "where", "what", "what to do");
        assert_eq!(
            raised,
            EditorError::new(Err::new("kind", "who", "where", "what", "what to do"))
        );
        assert_eq!(raised.data(), raised.err().data());
    }

    #[test]
    fn text_keeps_its_own_characters() {
        let err = Err::new("k", "w", "hére", "☃ failed", "try again");
        assert_eq!(err.where_(), "hére");
        assert_eq!(err.what(), "☃ failed");
    }
}
