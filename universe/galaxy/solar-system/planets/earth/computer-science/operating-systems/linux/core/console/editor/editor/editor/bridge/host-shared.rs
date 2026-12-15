//! Shared host helpers for file-backed documents.
//!
//! Hot-path requests are handled in-process. Documents are read from disk with
//! `std::fs`, protocol answers are ordinary Rust structs, and decoded pages are
//! ordinary Rust values.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

const PAGE_PREFIX: &str = "page:";

/// A page that could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRefusal {
    text: String,
}

impl PageRefusal {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for PageRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// The data carried by a protocol answer.
pub type AnswerData = HashMap<String, String>;

/// A hot-path protocol answer.
#[derive(Debug, Clone, Default)]
pub struct Answer {
    ok: bool,
    data: AnswerData,
}

impl Answer {
    pub fn new(ok: bool, data: AnswerData) -> Self {
        Self { ok, data }
    }

    pub fn ok(&self) -> bool {
        self.ok
    }

    pub fn data(&self) -> &AnswerData {
        &self.data
    }
}

/// A decoded document page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Page {
    text: String,
}

impl Page {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

/// The value returned by [`read_page`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadPage {
    Page(Page),
    Other(String),
}

impl fmt::Display for ReadPage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page(_) => f.write_str("page"),
            Self::Other(value) => f.write_str(value),
        }
    }
}

/// Arguments sent with a hot-path request.
pub type RequestParams = HashMap<String, String>;

fn error_data(kind: &str, what: impl Into<String>, what_to_do: &str) -> AnswerData {
    let mut data = AnswerData::new();
    data.insert("kind".to_owned(), kind.to_owned());
    data.insert("what".to_owned(), what.into());
    data.insert("what_to_do".to_owned(), what_to_do.to_owned());
    data
}

fn error_answer(kind: &str, what: impl Into<String>, what_to_do: &str) -> Answer {
    Answer::new(false, error_data(kind, what, what_to_do))
}

fn read_file_text(params: &RequestParams) -> Result<String, String> {
    let file = params
        .get("file")
        .ok_or_else(|| "missing \"file\" parameter".to_owned())?;
    std::fs::read_to_string(file).map_err(|error| format!("{file}: {error}"))
}

/// Handles a hot-path request and returns its answer.
fn ask_hot(request: &str, params: RequestParams) -> Answer {
    match request {
        "runfile" => match read_file_text(&params) {
            Ok(text) => {
                let mut document = String::from(PAGE_PREFIX);
                document.push_str(&text);
                let mut data = AnswerData::new();
                data.insert("document".to_owned(), document);
                Answer::new(true, data)
            }
            Err(error) => error_answer(
                "io",
                error,
                "check that the document exists and is readable",
            ),
        },
        "runfile-render" => match read_file_text(&params) {
            Ok(text) => {
                let mut data = AnswerData::new();
                data.insert("text".to_owned(), text);
                Answer::new(true, data)
            }
            Err(error) => error_answer(
                "io",
                error,
                "check that the document exists and is readable",
            ),
        },
        "runfile-view" => match read_file_text(&params) {
            Ok(text) => {
                let width = params
                    .get("width")
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap_or(0);
                let mode = params.get("mode").map(String::as_str).unwrap_or("write");
                let mut data = AnswerData::new();
                data.insert("text".to_owned(), view_text(&text, width, mode));
                Answer::new(true, data)
            }
            Err(error) => error_answer(
                "io",
                error,
                "check that the document exists and is readable",
            ),
        },
        other => error_answer(
            "request",
            format!("unknown hot-path request: {other}"),
            "use runfile, runfile-render or runfile-view",
        ),
    }
}

/// Decodes a document value into a page or another value.
fn read_page(document: &str) -> ReadPage {
    match document.strip_prefix(PAGE_PREFIX) {
        Some(text) => ReadPage::Page(Page::new(text)),
        None => ReadPage::Other(document.to_owned()),
    }
}

fn request_params(file: &Path, journal: &Path) -> RequestParams {
    let mut params = RequestParams::new();
    params.insert("file".to_owned(), file.to_string_lossy().into_owned());
    params.insert("journal".to_owned(), journal.to_string_lossy().into_owned());
    params
}

pub fn answer_data(answer: &Answer, name: &str) -> String {
    answer.data().get(name).cloned().unwrap_or_default()
}

pub fn page_of(file: &Path, journal: &Path) -> Result<Page, PageRefusal> {
    let answer = ask_hot("runfile", request_params(file, journal));
    if answer.ok() {
        let got = read_page(&answer_data(&answer, "document"));
        match got {
            ReadPage::Page(page) => Ok(page),
            other => Err(PageRefusal::new(format!(
                "the page cannot be read: {other}"
            ))),
        }
    } else {
        Err(PageRefusal::new(format!(
            "{}: {} — {}",
            answer_data(&answer, "kind"),
            answer_data(&answer, "what"),
            answer_data(&answer, "what_to_do")
        )))
    }
}

pub fn render_of(file: &Path, journal: &Path) -> String {
    let answer = ask_hot("runfile-render", request_params(file, journal));
    if answer.ok() {
        answer_data(&answer, "text")
    } else {
        format!(
            "{}: {} — {}",
            answer_data(&answer, "kind"),
            answer_data(&answer, "what"),
            answer_data(&answer, "what_to_do")
        )
    }
}

pub fn page_answer_p(answer: &ReadPage) -> bool {
    matches!(answer, ReadPage::Page(_))
}

pub fn view_of(file: &Path, journal: &Path, width: u32, mode: Option<&str>) -> String {
    let mode = mode.unwrap_or("write");
    let mut params = request_params(file, journal);
    params.insert("width".to_owned(), width.to_string());
    params.insert("mode".to_owned(), mode.to_owned());

    let answer = ask_hot("runfile-view", params);
    if answer.ok() {
        answer_data(&answer, "text")
    } else {
        format!(
            "{}: {} — {}",
            answer_data(&answer, "kind"),
            answer_data(&answer, "what"),
            answer_data(&answer, "what_to_do")
        )
    }
}

fn view_text(text: &str, width: usize, mode: &str) -> String {
    match mode {
        "read" => text.to_owned(),
        _ => wrap_text(text, width),
    }
}

fn wrap_text(text: &str, width: usize) -> String {
    if width == 0 {
        return text.to_owned();
    }

    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }

        let mut column = 0;
        for ch in line.chars() {
            if column == width {
                out.push('\n');
                column = 0;
            }
            out.push(ch);
            column += 1;
        }
    }
    out
}
