//! One job: the bundle a send carries to an agent.
//!
//! A bundle is a header (boundary, program, project, target), the reason for
//! the send, and the references taken from the session: the file, the
//! position, the address and the selection. Building it decides whether a
//! send can happen at all (a send needs a why), and the lines and text are
//! what the sender shows and what the adapter hands to the agent.
//!
//! The Racket side keeps the struct every caller matches on and asks this
//! side for the answers, one request per call. A reference value crosses as
//! the text ~a showed, so a number keeps its printed form, and the Racket
//! side still hands the caller its own value back.

use serde_json::Value;

/// The boundary version this bundle speaks.
pub const BOUNDARY_VERSION: &str = "1";

/// The header that names where a bundle goes.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    pub boundary: String,
    pub program: String,
    pub project: String,
    pub target: String,
}

/// One thing the bundle points at, as a one-entry map with its key.
#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    pub key: String,
    pub value: String,
}

/// The header and the references: the document a bundle is.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub header: Header,
    pub references: Vec<Reference>,
}

/// A bundle: where it goes, what it points at, and why it was sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Bundle {
    pub header: Header,
    pub selection: Option<String>,
    pub file: Option<String>,
    pub position: Option<String>,
    pub address: Option<String>,
    pub why: String,
}

impl Bundle {
    /// The target named in the header, or the empty string.
    pub fn target(&self) -> String {
        self.header.target.clone()
    }

    /// The references, in the order the document lists them: file, position,
    /// address, selection. An empty string is a reference (it is not #f); a
    /// missing one is not.
    pub fn references(&self) -> Vec<Reference> {
        let mut references = Vec::new();
        if let Some(file) = &self.file {
            references.push(Reference {
                key: "path".to_string(),
                value: file.clone(),
            });
        }
        if let Some(position) = &self.position {
            references.push(Reference {
                key: "position".to_string(),
                value: position.clone(),
            });
        }
        if let Some(address) = &self.address {
            references.push(Reference {
                key: "address".to_string(),
                value: address.clone(),
            });
        }
        if let Some(selection) = &self.selection {
            references.push(Reference {
                key: "selection".to_string(),
                value: selection.clone(),
            });
        }
        references
    }

    /// The document: the header and the references.
    pub fn document(&self) -> Document {
        Document {
            header: self.header.clone(),
            references: self.references(),
        }
    }

    /// The bundle as the lines a sender shows: the header line, the why line,
    /// and one line per reference with its keys sorted.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!(
                "boundary: {}  program: {}  project: {}  target: {}",
                self.header.boundary, self.header.program, self.header.project, self.header.target
            ),
            format!("why: {}", self.why),
        ];
        for reference in self.references() {
            // A reference holds one key; sorting keeps the rule for any hash.
            let mut keys = vec![reference.key.clone()];
            keys.sort();
            let fields: Vec<String> = keys
                .into_iter()
                .map(|key| format!("{}: {}", key, reference.value))
                .collect();
            lines.push(fields.join("  "));
        }
        lines
    }

    /// The lines joined by newlines: the bundle as one text.
    pub fn text(&self) -> String {
        self.lines().join("\n")
    }
}

/// Make a bundle, or #f when the why is blank: a send needs a why.
/// The why is kept as given, not trimmed.
#[allow(clippy::too_many_arguments)]
pub fn make_bundle(
    program: &str,
    project: &str,
    target: &str,
    selection: Option<String>,
    file: Option<String>,
    position: Option<String>,
    address: Option<String>,
    why: &str,
) -> Option<Bundle> {
    if why.trim().is_empty() {
        return None;
    }
    Some(Bundle {
        header: Header {
            boundary: BOUNDARY_VERSION.to_string(),
            program: program.to_string(),
            project: project.to_string(),
            target: target.to_string(),
        },
        selection,
        file,
        position,
        address,
        why: why.to_string(),
    })
}

/// A bundle from the JSON the Racket side writes: the header, each optional
/// as its text or null, and the why.
pub fn from_json(text: &str) -> Option<Bundle> {
    let value: Value = serde_json::from_str(text).ok()?;
    let object = value.as_object()?;
    let header = object.get("header")?.as_object()?;
    let field = |name: &str| {
        header
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let optional = |name: &str| match object.get(name) {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(other) => Some(other.to_string()),
    };
    Some(Bundle {
        header: Header {
            boundary: field("boundary"),
            program: field("program"),
            project: field("project"),
            target: field("target"),
        },
        selection: optional("selection"),
        file: optional("file"),
        position: optional("position"),
        address: optional("address"),
        why: object
            .get("why")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    })
}

/// Make a bundle from the JSON the Racket side writes, or #f when the why is
/// blank.
pub fn make_from_json(text: &str) -> Option<Bundle> {
    let bundle = from_json(text)?;
    make_bundle(
        &bundle.header.program,
        &bundle.header.project,
        &bundle.header.target,
        bundle.selection,
        bundle.file,
        bundle.position,
        bundle.address,
        &bundle.why,
    )
}

fn references_json(references: &[Reference]) -> String {
    let rows: Vec<Value> = references
        .iter()
        .map(|reference| {
            let mut row = serde_json::Map::new();
            row.insert(reference.key.clone(), Value::String(reference.value.clone()));
            Value::Object(row)
        })
        .collect();
    Value::Array(rows).to_string()
}

fn lines_json(lines: &[String]) -> String {
    Value::Array(lines.iter().cloned().map(Value::String).collect()).to_string()
}

/// Answer one request from the Racket shim: the what names the question, and
/// the bundle is the JSON the shim wrote.
pub fn answer(what: &str, text: &str) -> Vec<(String, String)> {
    match what {
        "make" => vec![(
            "valid".to_string(),
            if make_from_json(text).is_some() {
                "1"
            } else {
                "0"
            }
            .to_string(),
        )],
        "target" => vec![(
            "target".to_string(),
            from_json(text).map(|bundle| bundle.target()).unwrap_or_default(),
        )],
        "document" => vec![(
            "references".to_string(),
            from_json(text)
                .map(|bundle| references_json(&bundle.references()))
                .unwrap_or_else(|| "[]".to_string()),
        )],
        "lines" => match from_json(text) {
            Some(bundle) => vec![
                ("lines".to_string(), lines_json(&bundle.lines())),
                ("text".to_string(), bundle.text()),
            ],
            None => vec![
                ("lines".to_string(), "[]".to_string()),
                ("text".to_string(), String::new()),
            ],
        },
        "text" => vec![(
            "text".to_string(),
            from_json(text).map(|bundle| bundle.text()).unwrap_or_default(),
        )],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some(text: &str) -> Option<String> {
        Some(text.to_string())
    }

    fn made() -> Bundle {
        make_bundle(
            "editor",
            "console",
            "opencode",
            some("the selection"),
            some("/tmp/a.run"),
            some("42"),
            None,
            "fixing the page",
        )
        .expect("a send with a why makes a bundle")
    }

    #[test]
    fn a_send_needs_a_why() {
        assert_eq!(
            make_bundle("e", "c", "o", None, None, None, None, ""),
            None
        );
        assert_eq!(
            make_bundle("e", "c", "o", None, None, None, None, "   "),
            None
        );
        assert_eq!(
            make_bundle("e", "c", "o", None, None, None, None, " \t\n "),
            None
        );
        assert_eq!(
            make_bundle("e", "c", "o", None, None, None, None, "why"),
            Some(Bundle {
                header: Header {
                    boundary: "1".to_string(),
                    program: "e".to_string(),
                    project: "c".to_string(),
                    target: "o".to_string(),
                },
                selection: None,
                file: None,
                position: None,
                address: None,
                why: "why".to_string(),
            })
        );
    }

    #[test]
    fn the_why_is_kept_untrimmed() {
        let bundle = make_bundle("e", "c", "o", None, None, None, None, "  why  ").unwrap();
        assert_eq!(bundle.why, "  why  ");
        assert_eq!(bundle.lines()[1], "why:   why  ");
    }

    #[test]
    fn the_target_comes_from_the_header() {
        assert_eq!(made().target(), "opencode");
        let nameless = Bundle {
            header: Header {
                boundary: "1".to_string(),
                program: "e".to_string(),
                project: "c".to_string(),
                target: String::new(),
            },
            selection: None,
            file: None,
            position: None,
            address: None,
            why: "why".to_string(),
        };
        assert_eq!(nameless.target(), "");
    }

    #[test]
    fn references_keep_the_document_order_and_skip_the_missing() {
        let references = made().references();
        assert_eq!(
            references,
            vec![
                Reference {
                    key: "path".to_string(),
                    value: "/tmp/a.run".to_string()
                },
                Reference {
                    key: "position".to_string(),
                    value: "42".to_string()
                },
                Reference {
                    key: "selection".to_string(),
                    value: "the selection".to_string()
                },
            ]
        );
    }

    #[test]
    fn an_empty_string_is_a_reference_but_a_missing_one_is_not() {
        let bundle = Bundle {
            header: Header {
                boundary: "1".to_string(),
                program: "e".to_string(),
                project: "c".to_string(),
                target: "o".to_string(),
            },
            selection: some(""),
            file: some(""),
            position: None,
            address: None,
            why: "why".to_string(),
        };
        let references = bundle.references();
        assert_eq!(references.len(), 2);
        assert_eq!(references[0].key, "path");
        assert_eq!(references[0].value, "");
        assert_eq!(references[1].key, "selection");
        assert_eq!(references[1].value, "");
    }

    #[test]
    fn the_document_is_the_header_and_the_references() {
        let document = made().document();
        assert_eq!(document.header, made().header);
        assert_eq!(document.references, made().references());
    }

    #[test]
    fn the_lines_are_the_header_the_why_and_each_reference() {
        assert_eq!(
            made().lines(),
            vec![
                "boundary: 1  program: editor  project: console  target: opencode",
                "why: fixing the page",
                "path: /tmp/a.run",
                "position: 42",
                "selection: the selection",
            ]
        );
    }

    #[test]
    fn the_text_joins_the_lines() {
        assert_eq!(
            made().text(),
            "boundary: 1  program: editor  project: console  target: opencode\n\
             why: fixing the page\n\
             path: /tmp/a.run\n\
             position: 42\n\
             selection: the selection"
        );
    }

    #[test]
    fn json_keeps_the_optionals_apart() {
        let text = r#"{"header":{"boundary":"1","program":"e","project":"c","target":"o"},
                       "selection":"","file":null,"position":"7","address":"a","why":"w"}"#;
        let bundle = from_json(text).expect("the text is a bundle");
        assert_eq!(bundle.header.target, "o");
        assert_eq!(bundle.selection, some(""));
        assert_eq!(bundle.file, None);
        assert_eq!(bundle.position, some("7"));
        assert_eq!(bundle.address, some("a"));
        assert_eq!(bundle.why, "w");
    }

    #[test]
    fn json_without_a_header_is_not_a_bundle() {
        assert_eq!(from_json("{}"), None);
        assert_eq!(from_json("not json"), None);
        assert_eq!(from_json(r#"{"header":{"target":"o"},"why":"w"}"#).is_some(), true);
    }

    #[test]
    fn the_make_answer_says_whether_the_send_can_happen() {
        let with_why = r#"{"header":{"boundary":"1","program":"e","project":"c","target":"o"},"selection":null,"file":null,"position":null,"address":null,"why":"w"}"#;
        let no_why = r#"{"header":{"boundary":"1","program":"e","project":"c","target":"o"},"selection":null,"file":null,"position":null,"address":null,"why":" "}"#;
        assert_eq!(answer("make", with_why), vec![("valid".to_string(), "1".to_string())]);
        assert_eq!(answer("make", no_why), vec![("valid".to_string(), "0".to_string())]);
    }

    #[test]
    fn the_answers_carry_the_text_the_shim_reads() {
        let text = r#"{"header":{"boundary":"1","program":"e","project":"c","target":"o"},"selection":null,"file":"/f","position":"3","address":null,"why":"w"}"#;
        assert_eq!(answer("target", text), vec![("target".to_string(), "o".to_string())]);
        assert_eq!(
            answer("document", text),
            vec![(
                "references".to_string(),
                r#"[{"path":"/f"},{"position":"3"}]"#.to_string()
            )]
        );
        let lines = answer("lines", text);
        assert_eq!(
            lines.iter().find(|(key, _)| key == "lines").unwrap().1,
            r#"["boundary: 1  program: e  project: c  target: o","why: w","path: /f","position: 3"]"#
        );
        assert_eq!(
            lines.iter().find(|(key, _)| key == "text").unwrap().1,
            "boundary: 1  program: e  project: c  target: o\nwhy: w\npath: /f\nposition: 3"
        );
        assert_eq!(
            answer("text", text),
            vec![(
                "text".to_string(),
                "boundary: 1  program: e  project: c  target: o\nwhy: w\npath: /f\nposition: 3"
                    .to_string()
            )]
        );
    }

    #[test]
    fn a_bad_json_answers_empty_not_a_panic() {
        assert_eq!(answer("target", "bad"), vec![("target".to_string(), String::new())]);
        assert_eq!(
            answer("document", "bad"),
            vec![("references".to_string(), "[]".to_string())]
        );
        assert_eq!(answer("unknown", "bad"), Vec::<(String, String)>::new());
    }
}
