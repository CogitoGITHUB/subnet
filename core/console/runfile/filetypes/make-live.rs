//! make-live.rs -- writes one starter page per file type into types/.
//!
//! Why: a starter page generated from the type cannot drift from the type, and it explains the type in plain words.
//! Called by: a person, from "runfile system/".

use std::fs;
use std::io;
use std::path::Path;
use std::sync::LazyLock;

use crate::filetypes::filetypes::{
    contracts_of, file_type_name, load_file_types, required_sections_of, FileType, Value,
};

/// Build a vector of owned lines from string-like expressions.
macro_rules! lines {
    ($($line:expr),* $(,)?) => {
        vec![$($line.to_string()),*]
    };
}

/// Join several line vectors into one, in the order given.
macro_rules! cat {
    ($($part:expr),* $(,)?) => {{
        let mut joined: Vec<String> = Vec::new();
        $(
            joined.extend($part);
        )*
        joined
    }};
}

/// Build a paragraph from strings (lines) and block vectors, in the order given.
macro_rules! para {
    ($($part:expr),* $(,)?) => {
        para(vec![$(Part::from($part)),*])
    };
}

/// One entry of a type text: a paragraph, or a code block with its language.
#[derive(Clone, Copy, Debug)]
pub enum Item {
    /// A paragraph of text.
    Para(&'static str),
    /// A code block: the language and the code text.
    Code(&'static str, &'static str),
}

/// One key of one type: its name and its entries.
type Entry = (&'static str, &'static [Item]);

/// One type: its name and its entries.
type TypeText = (&'static str, &'static [Entry]);

/// The folder the starter pages are written to.
pub const LIVE_DIR: &str = "../types";

/// The text each type shows. Per type: "title", "intro" and one entry per section title.
/// An entry is a list; a string in it is a paragraph, a code item is a code block.
pub const TEXTS: &[TypeText] = &[
    (
        "decision",
        &[
            (
                "title",
                &[Item::Para("Decision page: record one choice and why")],
            ),
            (
                "intro",
                &[Item::Para(
                    "Use a decision page when you choose between options and want the reason to survive. Fill each section below and replace this text with your own.",
                )],
            ),
            (
                "Context",
                &[Item::Para(
                    "Say what forces the choice now: the problem, the limits, and what happens if nothing changes. Write it so a stranger understands it a year from now. Keep it short and factual.",
                )],
            ),
            (
                "Options",
                &[Item::Para(
                    "List the realistic ways to solve it, one sentence each, and say which you rejected and why. A rejected option written down stops the same argument from coming back.",
                )],
            ),
            (
                "Decision",
                &[Item::Para(
                    "State the one choice you made, in a sentence someone can act on. No hedging and no list of maybes.",
                )],
            ),
            (
                "Consequences",
                &[Item::Para(
                    "Say what becomes easier, and above all what becomes harder, because of this choice. This is the part you will be glad to have in a year.",
                )],
            ),
        ],
    ),
    (
        "plan",
        &[
            (
                "title",
                &[Item::Para("Plan page: a goal, the steps, and when it is done")],
            ),
            (
                "intro",
                &[Item::Para(
                    "Use a plan page for work that has an end. It forces you to say what finished means, so the plan cannot be silently dropped.",
                )],
            ),
            (
                "Goal",
                &[Item::Para(
                    "Write the outcome as one sentence, not an activity. Say what will be true when you are finished, for example a result someone could look at.",
                )],
            ),
            (
                "Steps",
                &[
                    Item::Para(
                        "Write each step as one action that can be finished and checked, one paragraph per step.",
                    ),
                    Item::Para(
                        "Put the steps in the order you will do them. If a step needs two actions, split it.",
                    ),
                ],
            ),
            (
                "Done when",
                &[Item::Para(
                    "Write the test that proves the goal is reached, so someone else could run it without asking you.",
                )],
            ),
            (
                "Open questions",
                &[Item::Para(
                    "List what you do not know yet, and who can answer each question. Remove a question once it is answered.",
                )],
            ),
        ],
    ),
    (
        "research",
        &[
            (
                "title",
                &[Item::Para(
                    "Research page: a question, how you tested it, what you found",
                )],
            ),
            (
                "intro",
                &[Item::Para(
                    "Use a research page when you investigate one question and want a reader to find the method and the results without reading everything. Replace each section text with your own.",
                )],
            ),
            (
                "Abstract",
                &[Item::Para(
                    "Summarise the whole page in a few sentences: the question, the method, the result and one limit. Write it last. A reader who stops here should still know what you found.",
                )],
            ),
            (
                "Introduction",
                &[Item::Para(
                    "Say what the question is and why it matters. Name what is already known and what is missing, so the reader sees where your work fits.",
                )],
            ),
            (
                "Methods",
                &[Item::Para(
                    "Describe what you did so a reader could repeat it from this text alone: the material, the steps and the tools. Put commands or code in a code block.",
                )],
            ),
            (
                "Results",
                &[Item::Para(
                    "Report what you found, without opinion. Every claim must point to evidence such as a number, a quote or a file. Leave the meaning for the next section.",
                )],
            ),
            (
                "Discussion",
                &[Item::Para(
                    "Say what the results mean, what they do not show, and what to test next. Be honest about limits and about anything that surprised you.",
                )],
            ),
            (
                "References",
                &[Item::Para(
                    "List every source you cited, one per line, with enough detail to find it again. A source in the text must appear here.",
                )],
            ),
        ],
    ),
    (
        "module",
        &[
            (
                "title",
                &[Item::Para(
                    "Module page: a piece of code, explained before it is shown",
                )],
            ),
            (
                "intro",
                &[Item::Para(
                    "Use a module page to document one piece of code so it can be understood without running it. Say what it is for first, then show it.",
                )],
            ),
            (
                "Purpose",
                &[Item::Para(
                    "Say what problem this code solves and what it leaves out. Keep it short. If you cannot state the purpose in a few sentences, the module is doing too much.",
                )],
            ),
            (
                "Code",
                &[
                    Item::Para(
                        "The code goes in a code block, with its language written under the start line. Below is a tiny example.",
                    ),
                    Item::Code(
                        "racket",
                        "(define (greet name)\n  (string-append \"hello \" name))",
                    ),
                ],
            ),
        ],
    ),
    (
        "note",
        &[
            ("title", &[Item::Para("Note page: one idea in a few paragraphs")]),
            (
                "intro",
                &[
                    Item::Para(
                        "Use a note page to capture one idea. It has a title and paragraphs, and it cannot hold sections, so it stays small. If the idea grows, move it to a bigger page type.",
                    ),
                    Item::Para(
                        "Write the idea so a reader could restate it in one sentence, and keep each paragraph to one point.",
                    ),
                ],
            ),
        ],
    ),
    (
        "journal",
        &[
            (
                "title",
                &[Item::Para("Journal page: dated entries in plain prose")],
            ),
            (
                "intro",
                &[Item::Para(
                    "Use a journal page to write what happened and what you learned, one section per day or topic. Put the date or the topic in each section title.",
                )],
            ),
            (
                "First section",
                &[Item::Para(
                    "Write what happened, what you decided and what you learned, in plain sentences. Do not tidy it. A later reader needs the facts and the reason more than good style.",
                )],
            ),
        ],
    ),
    (
        "todo",
        &[
            ("title", &[Item::Para("Todo page: tasks grouped in sections")]),
            (
                "intro",
                &[Item::Para(
                    "Use a todo page for tasks. Each task is one short paragraph, and sections group them by theme.",
                )],
            ),
            (
                "First section",
                &[
                    Item::Para(
                        "Write one task per paragraph, as one action that can be finished and checked.",
                    ),
                    Item::Para(
                        "Keep it under forty words. If a task needs more, split it into two tasks.",
                    ),
                ],
            ),
        ],
    ),
    (
        "book",
        &[
            (
                "title",
                &[Item::Para("Book page: a chapter of sections and prose")],
            ),
            (
                "intro",
                &[Item::Para(
                    "Use a book page for long writing: a chapter, a guide or an essay. The title names the chapter and each section covers one part of it.",
                )],
            ),
            (
                "First section",
                &[Item::Para(
                    "A section develops one idea over a few paragraphs. Keep each paragraph to a single point a reader could restate, and start a new section when the idea changes.",
                )],
            ),
        ],
    ),
    (
        "default",
        &[
            (
                "title",
                &[Item::Para("Default page: any block, when no other type fits")],
            ),
            (
                "intro",
                &[Item::Para(
                    "The default type allows every block and has no required sections. Use it for pages that do not fit a type, and pick a stricter type when one does.",
                )],
            ),
            (
                "First section",
                &[
                    Item::Para(
                        "A section groups blocks under one title. This one holds a paragraph and a code block, with the language written under the start line.",
                    ),
                    Item::Code("racket", "(display \"hello\")"),
                ],
            ),
        ],
    ),
];

/// The text used when a type has no entry for a key.
const WRITE_HERE: &[Item] = &[Item::Para("Write here.")];

/// title_of finds the title of a type as a string.
pub fn title_of(type_name: &str) -> &'static str {
    text_of(type_name, "title")
        .iter()
        .find_map(|item| match item {
            Item::Para(text) => Some(*text),
            Item::Code(..) => None,
        })
        .unwrap_or("A new page")
}

/// text_of finds the entries of one key of one type, or a plain filler when there are none.
pub fn text_of(type_name: &str, key: &str) -> &'static [Item] {
    TEXTS
        .iter()
        .find(|(name, _)| *name == type_name)
        .and_then(|(_, entries)| entries.iter().find(|(entry_key, _)| *entry_key == key))
        .map(|(_, items)| *items)
        .unwrap_or(WRITE_HERE)
}

/// allowed? answers whether a type may use a block name.
pub fn allowed(t: &dyn FileType, name: &str) -> bool {
    match t.allowed_blocks() {
        None => true,
        Some(names) => names
            .iter()
            .any(|allowed_name| allowed_name.as_str() == name),
    }
}

/// blk builds the lines of one block: its start line, its inner lines and its end line.
pub fn blk(name: &str, mut inner: Vec<String>) -> Vec<String> {
    let mut block = vec![format!("{name} start")];
    block.append(&mut inner);
    block.push(format!("{name} end"));
    block
}

/// block_text writes one block: its start line, its body lines and its end line, then a
/// blank line.
pub fn block_text(name: &str, lines: &[String]) -> String {
    let mut text = format!("{name} start\n");
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(name);
    text.push_str(" end\n\n");
    text
}

/// section_text writes one section: its title block, then the blocks inside it (already
/// text).
pub fn section_text(title: &str, body: &str) -> String {
    let mut text = String::from("chapter start\n");
    text.push_str(&block_text("title", &[title.to_string()]));
    text.push_str(body);
    text.push_str("chapter end\n\n");
    text
}

/// item_text writes one entry: a paragraph for a string, a code block for a code item, and
/// nothing when the type does not allow that block.
pub fn item_text(t: &dyn FileType, item: &Item) -> String {
    match item {
        Item::Para(paragraph) => {
            if allowed(t, "paragraph") {
                block_text("paragraph", &[paragraph.to_string()])
            } else {
                String::new()
            }
        }
        Item::Code(language, code) => {
            if allowed(t, "code") {
                let mut code_lines = lines![format!("language: {language}")];
                code_lines.extend(code.split('\n').map(str::to_string));
                block_text("code", &code_lines)
            } else {
                String::new()
            }
        }
    }
}

/// items_text writes a list of entries one after the other.
pub fn items_text(t: &dyn FileType, items: &[Item]) -> String {
    let mut text = String::new();
    for item in items {
        text.push_str(&item_text(t, item));
    }
    text
}

/// sections_for writes the sections of a starter page: one for each title the type requires,
/// one generic section when it requires none, and nothing when sections are not allowed.
pub fn sections_for(t: &dyn FileType) -> String {
    let name = file_type_name(t);
    let titles = required_sections_of(name).unwrap_or_default();
    let mut text = String::new();
    if !allowed(t, "chapter") {
        return text;
    }
    if titles.is_empty() {
        text.push_str(&section_text(
            "First section",
            &items_text(t, text_of(name, "First section")),
        ));
    } else {
        for title in &titles {
            text.push_str(&section_text(title, &items_text(t, text_of(name, title))));
        }
    }
    text
}

/// starter_page_plain builds the text of one type starter page from what the type allows.
pub fn starter_page_plain(t: &dyn FileType) -> String {
    let name = file_type_name(t);
    let mut text = block_text(
        "title",
        &lines![
            format!("kind: {name}"),
            format!("tags: {name}"),
            title_of(name)
        ],
    );
    text.push_str(&items_text(t, text_of(name, "intro")));
    text.push_str(&sections_for(t));
    if allowed(t, "comment") {
        text.push_str(&block_text("comment", &[t.description().to_string()]));
    }
    text
}

/// stack joins blocks (each a list of lines) with one blank line between them.
pub fn stack<I>(blocks: I) -> Vec<String>
where
    I: IntoIterator<Item = Vec<String>>,
{
    let mut lines: Vec<String> = Vec::new();
    for (index, block) in blocks.into_iter().enumerate() {
        if index > 0 {
            lines.push(String::new());
        }
        lines.extend(block);
    }
    lines
}

/// The showcase page for comments attached to blocks and for todo marks.
pub static SHOWCASE_COMMENT: LazyLock<String> = LazyLock::new(|| {
    let page_lines = cat![
        blk(
            "title",
            lines![
                "kind: default",
                "tags: comment todo",
                "Comments and todo marks on blocks"
            ]
        ),
        lines![""],
        blk(
            "paragraph",
            lines![
                "This page shows two features. A comment can be attached to one block or to several blocks at once. A todo mark puts the word TODO down the left edge of any block."
            ]
        ),
        lines![""],
        blk(
            "chapter",
            cat![
                blk("title", lines!["A comment on one block"]),
                lines![""],
                blk(
                    "paragraph",
                    cat![
                        lines![
                            "Install the tool on a clean machine and run the checker on one page."
                        ],
                        blk(
                            "comment",
                            lines![
                                "This comment sits inside the paragraph it belongs to. The viewer draws it as its own box inside that block, so you see at once what it is about."
                            ]
                        ),
                    ]
                ),
            ]
        ),
        lines![""],
        blk(
            "chapter",
            cat![
                blk("title", lines!["A comment on two blocks"]),
                lines![""],
                blk(
                    "comment",
                    cat![
                        lines![
                            "One comment for both paragraphs below. Write the note first, then put the blocks it covers inside the comment."
                        ],
                        lines![""],
                        blk("paragraph", lines!["First block covered by the comment."]),
                        lines![""],
                        blk(
                            "paragraph",
                            lines!["Second block covered by the same comment."]
                        ),
                    ]
                ),
            ]
        ),
        lines![""],
        blk(
            "chapter",
            cat![
                blk("title", lines!["A todo mark"]),
                lines![""],
                blk(
                    "paragraph",
                    cat![
                        lines![
                            "todo: write the install guide and test it on a clean machine before Friday",
                            "Install the tool on a clean machine and run the checker on one page."
                        ],
                        blk(
                            "comment",
                            lines![
                                "The word todo, a colon and a description under the start line puts TODO in the top-right corner and hangs the description under the box. Start the description with done when the task is finished."
                            ]
                        ),
                    ]
                ),
                lines![""],
                blk(
                    "paragraph",
                    lines![
                        "todo: done viewer fixed, names now sit on the left",
                        "Fix the viewer so block names sit on the left."
                    ]
                ),
            ]
        ),
    ];
    page_lines.join("\n")
});

/// The hand-written todo starter page: marks, comments on one and on two blocks, and an answer.
pub static TODO_PAGE: LazyLock<String> = LazyLock::new(|| {
    let mut text = stack([
        blk(
            "title",
            lines![
                "kind: todo",
                "tags: todo viewer",
                "Todo page: tasks with marks, notes and answers"
            ],
        ),
        blk(
            "paragraph",
            lines![
                "Use a todo page for tasks. Each task is one short paragraph. A todo line under its start line marks it open or done, and sections group tasks by theme."
            ],
        ),
        blk(
            "chapter",
            stack([
                blk("title", lines!["Open tasks"]),
                blk(
                    "paragraph",
                    cat![
                        lines![
                            "todo: write the install guide and test it on a clean machine before Friday",
                            "Install the tool on a clean machine and run the checker on one page."
                        ],
                        blk(
                            "answer",
                            lines![
                                "for: qadd5fe",
                                "asked: Is this one action that can be finished and checked?",
                                "Yes. One install and one check, finished when the checker prints clean."
                            ]
                        ),
                    ],
                ),
                blk(
                    "paragraph",
                    cat![
                        lines![
                            "todo: waiting for Anna to name the second operating system",
                            "Test the install on a second operating system."
                        ],
                        blk(
                            "comment",
                            lines![
                                "Anna may have a spare laptop. Ask her again on Monday. A comment inside a block belongs to that block."
                            ]
                        ),
                    ],
                ),
            ]),
        ),
        blk(
            "chapter",
            stack([
                blk("title", lines!["Done"]),
                blk(
                    "comment",
                    cat![
                        lines![
                            "These two tasks came from the same review, so one comment covers both. Put the blocks inside the comment."
                        ],
                        lines![""],
                        blk(
                            "paragraph",
                            lines![
                                "todo: done viewer fixed, block names now sit on the left",
                                "Move the block names to the left edge."
                            ]
                        ),
                        lines![""],
                        blk(
                            "paragraph",
                            lines![
                                "todo: done contracts now show on every page",
                                "Show the contracts without a flag."
                            ]
                        ),
                    ],
                ),
            ]),
        ),
        blk(
            "chapter",
            stack([
                blk("title", lines!["Ideas"]),
                blk(
                    "paragraph",
                    lines![
                        "A task with no todo line is just a note. Keep each task under forty words, and split it when it needs more."
                    ],
                ),
                blk(
                    "comment",
                    lines![
                        "The questions under each block come from the todo type. Fill them in with an answer block; the answer is matched to its question by ID, so reordering questions never breaks it."
                    ],
                ),
            ]),
        ),
    ])
    .join("\n");
    text.push('\n');
    text
});

/// One part of a paragraph: a line of text, or nested block lines.
pub enum Part {
    /// A single line of text.
    Line(String),
    /// Lines of a nested block.
    Block(Vec<String>),
}

impl From<&str> for Part {
    fn from(line: &str) -> Self {
        Part::Line(line.to_string())
    }
}

impl From<String> for Part {
    fn from(line: String) -> Self {
        Part::Line(line)
    }
}

impl From<Vec<String>> for Part {
    fn from(block: Vec<String>) -> Self {
        Part::Block(block)
    }
}

/// The head of a contract value: `question` or `rule`, when it is a list.
fn contract_kind(contract: &Value) -> Option<&str> {
    match contract {
        Value::List(items) => match items.first() {
            Some(Value::Symbol(word)) => Some(word),
            _ => None,
        },
        _ => None,
    }
}

/// One field of a contract value, by position, as text.
fn contract_field(contract: &Value, index: usize) -> Option<&str> {
    match contract {
        Value::List(items) => match items.get(index) {
            Some(Value::String(text)) | Some(Value::Symbol(text)) => Some(text),
            _ => None,
        },
        _ => None,
    }
}

/// ans builds an answer block for the question of a type whose text holds frag, with its ID and saved text.
pub fn ans(file_type: &str, frag: &str, text: &str) -> Vec<String> {
    let question = contracts_of(file_type, None)
        .unwrap_or_default()
        .into_iter()
        .find(|contract| {
            contract_kind(contract) == Some("question")
                && contract_field(contract, 3).is_some_and(|question| question.contains(frag))
        });
    match question {
        Some(contract) => {
            let id = contract_field(&contract, 4).unwrap_or_default();
            let asked = contract_field(&contract, 3).unwrap_or_default();
            blk(
                "answer",
                lines![format!("for: {id}"), format!("asked: {asked}"), text],
            )
        }
        None => Vec::new(),
    }
}

/// para builds a paragraph from strings (lines) and lists (nested blocks), in the order given.
pub fn para<I, P>(parts: I) -> Vec<String>
where
    I: IntoIterator<Item = P>,
    P: Into<Part>,
{
    blk(
        "paragraph",
        parts
            .into_iter()
            .flat_map(|part| match part.into() {
                Part::Line(line) => vec![line],
                Part::Block(lines) => lines,
            })
            .collect(),
    )
}

/// sec builds a section from its title and the blocks inside it.
pub fn sec<I>(title: &str, kids: I) -> Vec<String>
where
    I: IntoIterator<Item = Vec<String>>,
{
    let blocks = std::iter::once(blk("title", lines![title])).chain(kids);
    blk("chapter", stack(blocks))
}

/// note builds a comment from lines of text.
pub fn note<I, S>(text_lines: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    blk("comment", text_lines.into_iter().map(Into::into).collect())
}

/// cover builds one comment that wraps several blocks after its own text.
pub fn cover<I>(text: &str, kids: I) -> Vec<String>
where
    I: IntoIterator<Item = Vec<String>>,
{
    let mut comment_lines = lines![text];
    for kid in kids {
        comment_lines.push(String::new());
        comment_lines.extend(kid);
    }
    blk("comment", comment_lines)
}

/// ttl builds the file title block with its kind and tags.
pub fn ttl(kind: &str, tags: &str, text: &str) -> Vec<String> {
    blk(
        "title",
        lines![format!("kind: {kind}"), format!("tags: {tags}"), text],
    )
}

/// page joins blocks into the text of a whole page.
pub fn page<I>(blocks: I) -> String
where
    I: IntoIterator<Item = Vec<String>>,
{
    let mut text = stack(blocks).join("\n");
    text.push('\n');
    text
}

/// The decision starter page.
pub fn decision_page() -> String {
    page([
        ttl(
            "decision",
            "decision notes",
            "Decision page: keep every note as a plain text file",
        ),
        para![
            "Use a decision page when you choose between options and want the reason to survive. This one is a worked example, so replace its text with your own."
        ],
        sec(
            "Context",
            [
                para![
                    "Notes were spread over three apps, each with its own format. Searching meant opening every app, and an export could lose structure.",
                    ans(
                        "decision",
                        "What forces",
                        "Searching and exporting were already failing, and the pile grows every week."
                    )
                ],
                note([
                    "Keep the context short and factual. A stranger should understand it a year from now.",
                ]),
            ],
        ),
        sec(
            "Options",
            [
                para![
                    "Stay with the three apps. Move everything to one plain text format. Use a database.",
                    ans(
                        "decision",
                        "Which option was rejected",
                        "The database was rejected, because no plain editor opens it and grep cannot read it."
                    )
                ],
                para![
                    "todo: ask whether pictures need a fourth option",
                    "Pictures and tables fit none of these options yet."
                ],
            ],
        ),
        sec(
            "Decision",
            [para![
                "Write every note as a plain text file in one folder, and read it with any editor.",
                ans(
                    "decision",
                    "Is it one choice",
                    "Yes. One folder and one format, with no exceptions."
                )
            ]],
        ),
        sec(
            "Consequences",
            [
                para![
                    "Search and diffs become simple and nothing is locked in. Pictures and tables need their own answer later.",
                    ans(
                        "decision",
                        "What gets harder",
                        "Pictures and tables, and any tool that expects a database."
                    )
                ],
                para![
                    "todo: done folder created and the first fifty notes moved",
                    "The move started the same week."
                ],
            ],
        ),
    ])
}

/// The plan starter page.
pub fn plan_page() -> String {
    page([
        ttl("plan", "plan release", "Plan page: ship the first public release"),
        para![
            "Use a plan page for work that has an end. It forces you to say what finished means, so the plan cannot be silently dropped."
        ],
        sec(
            "Goal",
            [para![
                "A person can install the tool on a clean machine and check one page in under five minutes.",
                ans("plan", "Can the goal", "Yes. One outcome that someone can time.")
            ]],
        ),
        sec(
            "Steps",
            [
                para![
                    "todo: done guide written",
                    "Write the install guide in plain steps.",
                    ans(
                        "plan",
                        "Is each step",
                        "Yes. One action, finished when the guide exists."
                    )
                ],
                para![
                    "todo: waiting for a clean machine",
                    "Run the guide on a clean machine and note every place it fails."
                ],
                para!["Fix what the clean run showed, then run it again."],
                note([
                    "A comment inside a block belongs to that block. Use it for a reminder that is not part of the step.",
                ]),
            ],
        ),
        sec(
            "Done when",
            [para![
                "The guide works on a clean machine without help, and the archive is public.",
                ans(
                    "plan",
                    "Could someone check",
                    "Yes. Run the guide, then open the public link."
                )
            ]],
        ),
        sec(
            "Open questions",
            [para![
                "todo: ask Anna by Monday",
                "Who tests on a second operating system, and by what date?",
                ans(
                    "plan",
                    "Who can answer",
                    "Anna, and nobody else has a second machine."
                )
            ]],
        ),
    ])
}

/// The research starter page.
pub fn research_page() -> String {
    page([
        ttl(
            "research",
            "research notes",
            "Research page: does plain text make notes easier to find",
        ),
        para![
            "Use a research page when you investigate one question and want a reader to find the method and the results at once."
        ],
        sec(
            "Abstract",
            [para![
                "We ask whether plain text files help a person find an old note faster than a note app does. Twenty notes were searched by hand and by grep on one machine. Grep found every note and the app missed some. The test was small and used one person.",
                ans(
                    "research",
                    "Does it state",
                    "Yes. It names the question, the method, the result and one limit."
                )
            ]],
        ),
        sec(
            "Introduction",
            [para![
                "People keep notes for years and then cannot find them. If the storage format decides how fast a note is found, choosing it well saves time every day.",
                ans(
                    "research",
                    "why the question matters",
                    "Yes. The cost is paid every day, for years."
                )
            ]],
        ),
        sec(
            "Methods",
            [
                para![
                    "The same twenty notes were stored twice, as text files and in an app. For each note a search phrase was written first, then both stores were searched with it.",
                    ans(
                        "research",
                        "Could a reader repeat",
                        "Yes, with the phrase list and the command below."
                    )
                ],
                blk("code", lines!["language: bash", "grep -rl meeting notes/"]),
                note([
                    "A command goes in a code block so a reader can copy it. Always write the language under the start line.",
                ]),
            ],
        ),
        sec(
            "Results",
            [para![
                "Grep returned all twenty notes. The app returned seventeen and ranked four of them below the first page.",
                ans(
                    "research",
                    "Does every claim",
                    "Yes. Each count comes from the search log."
                )
            ]],
        ),
        sec(
            "Discussion",
            [
                para![
                    "Plain text looks better for finding notes, but one person and twenty notes show little. A larger test with several people is needed.",
                    ans(
                        "research",
                        "do these results not show",
                        "They do not show how it scales, or whether other people would find the same."
                    )
                ],
                para![
                    "todo: find three people to repeat the test",
                    "A repeat with other people would settle the limit above."
                ],
            ],
        ),
        sec(
            "References",
            [para![
                "No sources are cited yet. List each source here as one line.",
                ans(
                    "research",
                    "Does every source",
                    "Not yet. The list is empty because the text cites nothing."
                )
            ]],
        ),
    ])
}

/// The module starter page.
pub fn module_page() -> String {
    page([
        ttl(
            "module",
            "module example",
            "Module page: a tiny function explained before its code",
        ),
        para![
            "Use a module page to document one piece of code so it can be understood without running it. Say what it is for first, then show it."
        ],
        sec(
            "Purpose",
            [
                para![
                    "Add one to a number. It does not read input, print anything or check that the input is a number.",
                    ans(
                        "module",
                        "What problem",
                        "It gives the other code one named step for adding one, and nothing more."
                    )
                ],
                para![
                    "todo: decide whether it should refuse a text input",
                    "The page leaves that out on purpose."
                ],
            ],
        ),
        sec(
            "Code",
            [
                para![
                    "The code goes in a code block, with its language written under the start line."
                ],
                blk(
                    "code",
                    lines!["language: racket", "(define (add-one n)", "  (+ n 1))"],
                ),
                note([
                    "A code body is opaque, so a question about code cannot be answered inside it. A person answers it here, beside the code.",
                ]),
            ],
        ),
    ])
}

/// The note starter page.
pub fn note_page() -> String {
    page([
        ttl("note", "note idea", "Note page: one idea, said once"),
        para![
            "Use a note page to capture one idea. It holds a title and paragraphs only, so it stays small. When the idea grows, move it to a type that has sections.",
            ans(
                "note",
                "Is this one idea",
                "Yes. One idea: a note stays small because it cannot grow sections."
            )
        ],
        para![
            "todo: link this idea to the page that uses it",
            "Keep each paragraph to one point a reader could restate in a sentence."
        ],
        note(["A note may hold a comment and a code block as well. Here is a code block."]),
        blk(
            "code",
            lines!["language: text", "one idea, a few paragraphs, no sections"],
        ),
    ])
}

/// The journal starter page.
pub fn journal_page() -> String {
    page([
        ttl(
            "journal",
            "journal workshop",
            "Journal page: a week in the workshop",
        ),
        sec(
            "Monday: the viewer day",
            [para![
                "Moved the block names to the left so the centre is free for the text. Then fixed the todo mark, so the word sits in the wall of the box. Next I want the contracts visible on every page.",
                ans(
                    "journal",
                    "What happened",
                    "The viewer changed. I decided to keep the letters in the wall and hang the description under the box."
                )
            ]],
        ),
        sec(
            "Tuesday: contracts and answers",
            [para![
                "todo: write the other starter pages",
                "Questions now have permanent IDs, so an answer can never end up under the wrong question. Reordering questions no longer breaks a file.",
                ans(
                    "journal",
                    "What happened",
                    "Answers match by ID. I learned that the checker was counting nested lines, and fixed it."
                )
            ]],
        ),
    ])
}

/// The book starter page.
pub fn book_page() -> String {
    page([
        ttl(
            "book",
            "book chapter",
            "Book page: a chapter on how notes become pages",
        ),
        para![
            "Use a book page for long writing: a chapter, a guide or an essay. The title names the chapter and each section covers one part of it."
        ],
        sec(
            "The idea",
            [
                para![
                    "A note is only useful when it can be found and understood later. A named block tells a reader and a script what each piece of text is.",
                    ans(
                        "book",
                        "Does this paragraph hold one idea",
                        "Yes. Named blocks make a note findable and readable."
                    )
                ],
                note([
                    "A comment can sit in a block, or wrap several blocks as in the next section.",
                ]),
            ],
        ),
        sec(
            "The method",
            [
                cover(
                    "These two paragraphs describe one method, so one comment covers both.",
                    [
                        para!["Write the page, then run the checker until it prints clean."],
                        para![
                            "todo: add a short example page",
                            "Read the checker output from the top, because later errors often disappear."
                        ],
                    ],
                ),
                blk("code", lines!["language: bash", "run check page.run"]),
            ],
        ),
    ])
}

/// The default starter page.
pub fn default_page() -> String {
    page([
        ttl(
            "default",
            "default example",
            "Default page: every block in one place",
        ),
        para![
            "The default type allows every block and has no required sections. Use it when no other type fits, and pick a stricter type when one does."
        ],
        sec(
            "Blocks",
            [
                para![
                    "A section groups blocks under one title. This one shows a paragraph, a comment, a code block and a todo mark.",
                    ans(
                        "default",
                        "Does the paragraph make one point",
                        "Yes. It lists what a section can hold."
                    )
                ],
                para![
                    "todo: done add a section inside a section",
                    "Sections nest, so a part can have parts of its own."
                ],
                blk("code", lines!["language: racket", "(display hello)"]),
                note(["The default type asks that every code block names its language."]),
            ],
        ),
        sec(
            "Nested",
            [sec(
                "A section inside a section",
                [para![
                    "A section can hold sections, and the viewer numbers them for you."
                ]],
            )],
        ),
    ])
}

/// starter_page uses a hand-written page for each type that has one and the generated one for the rest.
pub fn starter_page(t: &dyn FileType) -> String {
    match file_type_name(t) {
        "todo" => (*TODO_PAGE).clone(),
        "decision" => decision_page(),
        "plan" => plan_page(),
        "research" => research_page(),
        "module" => module_page(),
        "note" => note_page(),
        "journal" => journal_page(),
        "book" => book_page(),
        "default" => default_page(),
        _ => starter_page_plain(t),
    }
}

/// main writes a starter page for every type that loads.
pub fn main() -> io::Result<()> {
    fs::create_dir_all(LIVE_DIR)?;
    for (name, t) in load_file_types()? {
        let file = Path::new(LIVE_DIR).join(format!("{name}.run"));
        fs::write(&file, starter_page(t.as_ref()))?;
        println!("wrote {}", file.display());
    }
    let showcase_file = Path::new(LIVE_DIR).join("comment.run");
    fs::write(&showcase_file, format!("{}\n", *SHOWCASE_COMMENT))?;
    println!("wrote {}", showcase_file.display());
    Ok(())
}
