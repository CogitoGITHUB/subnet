//! One job: reading one declaration of an orchestration element, with the
//! default it takes when it is missing and the refusal it earns when it is
//! wrong.
//!
//! An element body arrives here as its [`Field`]s, already split from their
//! lines by the runfile parser. Nothing here reads a file: the notation keeps
//! one reader, and this module only decides what a field's value must be.

use std::fmt;

/// One declaration line of an element body: the keyword and its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub keyword: String,
    pub value: String,
}

impl Field {
    /// Builds a field from its keyword and its value as written.
    pub fn new(keyword: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            keyword: keyword.into(),
            value: value.into(),
        }
    }
}

/// A refused field read: which element, which field, and what is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub element: String,
    pub keyword: String,
    pub message: String,
}

impl FieldError {
    /// Builds a refusal for one field of one element.
    pub fn new(element: &str, keyword: &str, message: impl Into<String>) -> Self {
        Self {
            element: element.to_string(),
            keyword: keyword.to_string(),
            message: message.into(),
        }
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.keyword.is_empty() {
            write!(f, "{}: {}", self.element, self.message)
        } else {
            write!(f, "{}: {}: {}", self.element, self.keyword, self.message)
        }
    }
}

impl std::error::Error for FieldError {}

/// The value of one field as written, trimmed. `None` when the body has no
/// such field.
pub fn value_of<'a>(fields: &'a [Field], keyword: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|field| field.keyword == keyword)
        .map(|field| field.value.trim())
}

fn count_of(fields: &[Field], keyword: &str) -> usize {
    fields
        .iter()
        .filter(|field| field.keyword == keyword)
        .count()
}

/// Refuses a field written twice: the first value would win silently.
pub fn once(fields: &[Field], element: &str, keyword: &str) -> Result<(), FieldError> {
    if count_of(fields, keyword) > 1 {
        return Err(FieldError::new(
            element,
            keyword,
            "is written more than once; keep one",
        ));
    }
    Ok(())
}

/// Refuses every field whose keyword is not in `allowed`, so a mistyped field
/// name cannot be silently ignored.
///
/// `tags` and `todo` are hints any block may carry and no element owns, so
/// they are always let through.
pub fn only(fields: &[Field], element: &str, allowed: &[&str]) -> Result<(), FieldError> {
    for field in fields {
        if field.keyword == "tags" || field.keyword == "todo" {
            continue;
        }
        if !allowed.contains(&field.keyword.as_str()) {
            return Err(FieldError::new(
                element,
                &field.keyword,
                format!(
                    "is not a field of {element}; use one of ({})",
                    allowed.join(" ")
                ),
            ));
        }
    }
    Ok(())
}

/// A field that must hold a word. The default is used only when the field is
/// absent; a present but empty field is an error, never the default.
pub fn word(
    fields: &[Field],
    element: &str,
    keyword: &str,
    default: &str,
) -> Result<String, FieldError> {
    once(fields, element, keyword)?;
    match value_of(fields, keyword) {
        None => Ok(default.to_string()),
        Some("") => Err(FieldError::new(
            element,
            keyword,
            "is empty; write a value or drop the line",
        )),
        Some(value) => Ok(value.to_string()),
    }
}

/// A field that must hold a word and has no default.
pub fn required_word(fields: &[Field], element: &str, keyword: &str) -> Result<String, FieldError> {
    once(fields, element, keyword)?;
    match value_of(fields, keyword) {
        None => Err(FieldError::new(
            element,
            keyword,
            "is missing; every element of this kind needs it",
        )),
        Some("") => Err(FieldError::new(element, keyword, "is empty; write a value")),
        Some(value) => Ok(value.to_string()),
    }
}

/// A field that may be absent, such as an optional command.
pub fn optional_word(
    fields: &[Field],
    element: &str,
    keyword: &str,
) -> Result<Option<String>, FieldError> {
    once(fields, element, keyword)?;
    match value_of(fields, keyword) {
        None => Ok(None),
        Some("") => Err(FieldError::new(
            element,
            keyword,
            "is empty; write a value or drop the line",
        )),
        Some(value) => Ok(Some(value.to_string())),
    }
}

/// True when `value` has the shape of a name: letters, digits, dash,
/// underscore or dot, and no leading or trailing dash or dot.
pub fn is_name(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && !value.starts_with('.')
        && !value.ends_with('-')
        && !value.ends_with('.')
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Refuses a value that is not a name, so a handle stays one word the
/// orchestrator can match.
pub fn name_of(element: &str, keyword: &str, value: &str) -> Result<(), FieldError> {
    if is_name(value) {
        return Ok(());
    }
    Err(FieldError::new(
        element,
        keyword,
        format!(
            "is {value:?}; a name is letters, digits, dash, underscore or dot, \
             not starting or ending with a dash or dot"
        ),
    ))
}

/// A field that must hold a name, with a default.
pub fn literal(
    fields: &[Field],
    element: &str,
    keyword: &str,
    default: &str,
) -> Result<String, FieldError> {
    let value = word(fields, element, keyword, default)?;
    name_of(element, keyword, &value)?;
    Ok(value)
}

/// A field that must hold a name and has no default.
pub fn required_literal(
    fields: &[Field],
    element: &str,
    keyword: &str,
) -> Result<String, FieldError> {
    let value = required_word(fields, element, keyword)?;
    name_of(element, keyword, &value)?;
    Ok(value)
}

/// A name field that may be absent.
pub fn optional_literal(
    fields: &[Field],
    element: &str,
    keyword: &str,
) -> Result<Option<String>, FieldError> {
    match optional_word(fields, element, keyword)? {
        None => Ok(None),
        Some(value) => {
            name_of(element, keyword, &value)?;
            Ok(Some(value))
        }
    }
}

/// A field holding zero or more names, separated by commas so one name may
/// hold spaces (`write the docs, read the plan`). Absent is none; present but
/// empty is an error.
pub fn names(fields: &[Field], element: &str, keyword: &str) -> Result<Vec<String>, FieldError> {
    once(fields, element, keyword)?;
    match value_of(fields, keyword) {
        None => Ok(Vec::new()),
        Some("") => Err(FieldError::new(
            element,
            keyword,
            "is empty; write one name or drop the line",
        )),
        Some(value) => {
            let mut out = Vec::new();
            for part in value.split(',') {
                let name = part.trim();
                if name.is_empty() {
                    return Err(FieldError::new(
                        element,
                        keyword,
                        "has an empty name between commas",
                    ));
                }
                out.push(name.to_string());
            }
            Ok(out)
        }
    }
}

/// Refuses a value that is not one of `allowed`.
pub fn check_one_of(
    element: &str,
    keyword: &str,
    value: &str,
    allowed: &[&str],
) -> Result<(), FieldError> {
    if allowed.contains(&value) {
        return Ok(());
    }
    Err(FieldError::new(
        element,
        keyword,
        format!("is {value:?}; use one of ({})", allowed.join(" ")),
    ))
}

/// A field that must hold one of `allowed`, with a default.
pub fn one_of(
    fields: &[Field],
    element: &str,
    keyword: &str,
    default: &str,
    allowed: &[&str],
) -> Result<String, FieldError> {
    let value = word(fields, element, keyword, default)?;
    check_one_of(element, keyword, &value, allowed)?;
    Ok(value)
}

/// A field that must hold one of `allowed` and has no default.
pub fn required_one_of(
    fields: &[Field],
    element: &str,
    keyword: &str,
    allowed: &[&str],
) -> Result<String, FieldError> {
    let value = required_word(fields, element, keyword)?;
    check_one_of(element, keyword, &value, allowed)?;
    Ok(value)
}

/// A yes/no field, written `yes` or `no` (also `true`/`false`, `on`/`off`).
pub fn flag(
    fields: &[Field],
    element: &str,
    keyword: &str,
    default: bool,
) -> Result<bool, FieldError> {
    let value = word(fields, element, keyword, if default { "yes" } else { "no" })?;
    match value.as_str() {
        "yes" | "true" | "on" => Ok(true),
        "no" | "false" | "off" => Ok(false),
        other => Err(FieldError::new(
            element,
            keyword,
            format!("is {other:?}; write yes or no"),
        )),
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
    fn a_missing_field_takes_its_default() {
        let body = fields(&[]);
        assert_eq!(word(&body, "agent", "pane", "main").unwrap(), "main");
        assert_eq!(flag(&body, "session", "keep", false).unwrap(), false);
    }

    #[test]
    fn an_empty_field_is_never_the_default() {
        let body = fields(&[("pane", "")]);
        let error = word(&body, "agent", "pane", "main").unwrap_err();
        assert_eq!(error.keyword, "pane");
        assert!(error.message.contains("empty"));
    }

    #[test]
    fn a_field_written_twice_is_refused() {
        let body = fields(&[("workdir", "a"), ("workdir", "b")]);
        let error = word(&body, "agent", "workdir", ".").unwrap_err();
        assert!(error.message.contains("more than once"));
    }

    #[test]
    fn only_lists_the_fields_an_element_owns() {
        let body = fields(&[("workdir", "a"), ("workdr", "b")]);
        let error = only(&body, "agent", &["name", "workdir"]).unwrap_err();
        assert_eq!(error.keyword, "workdr");
        assert!(error.message.contains("use one of (name workdir)"));
    }

    #[test]
    fn tags_and_todo_are_let_through_anywhere() {
        let body = fields(&[("tags", "one two"), ("todo", "open")]);
        assert!(only(&body, "agent", &["name"]).is_ok());
    }

    #[test]
    fn one_of_names_the_allowed_values() {
        let body = fields(&[("state", "sleeping")]);
        let error = one_of(&body, "agent", "state", "idle", &["idle", "running"]).unwrap_err();
        assert!(error.message.contains("idle running"));
    }

    #[test]
    fn a_flag_reads_yes_and_no() {
        let body = fields(&[("keep", "yes")]);
        assert!(flag(&body, "session", "keep", false).unwrap());
        let body = fields(&[("keep", "maybe")]);
        assert!(flag(&body, "session", "keep", false).is_err());
    }

    #[test]
    fn a_name_is_one_word_without_a_leading_dash() {
        assert!(is_name("build"));
        assert!(is_name("agent-2.worker"));
        assert!(!is_name(""));
        assert!(!is_name("-build"));
        assert!(!is_name("two words"));
    }

    #[test]
    fn names_splits_on_commas_and_keeps_spaces_inside_one_name() {
        let body = fields(&[("depends-on", "read the plan, write")]);
        assert_eq!(
            names(&body, "task", "depends-on").unwrap(),
            ["read the plan", "write"]
        );
    }

    #[test]
    fn a_display_names_element_and_field() {
        let error = FieldError::new("agent", "state", "is wrong");
        assert_eq!(error.to_string(), "agent: state: is wrong");
    }
}
