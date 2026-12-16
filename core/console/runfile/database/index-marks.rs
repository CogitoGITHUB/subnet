use crate::buffer::Buffer;
use crate::database_record::Record;
use crate::database_store::Store;
use crate::parser::{parse, Node};

const KIND: &str = "mark";

fn declaration(block: &crate::parser::Block, key: &str) -> String {
    block
        .declarations
        .iter()
        .find(|d| d.keyword == key)
        .map(|d| d.value.trim().to_string())
        .unwrap_or_default()
}

fn collect(nodes: &[Node], source: &str, parent: &str, out: &mut Vec<Record>) {
    for node in nodes {
        if let Node::Block(block) = node {
            let name = declaration(block, "name");
            let inner = if name.is_empty() {
                format!("{}-{}", block.name, block.line)
            } else {
                name
            };
            let marks = declaration(block, "mark");
            for one in marks.split(',').map(str::trim).filter(|m| !m.is_empty()) {
                let key = format!("{}:{}:{}", source, block.line, one);
                out.push(
                    Record::new(KIND, &key, source)
                        .with_field("mark", one)
                        .with_field("block", &block.name)
                        .with_field("name", &inner)
                        .with_field("parent", parent)
                        .with_field("line", &block.line.to_string()),
                );
            }
            collect(&block.children, source, &inner, out);
        }
    }
}

/// One inline mark: (kind, value, 1-based column) from mark: kind "value".
fn inline_marks(line: &str) -> Vec<(String, String, usize)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out: Vec<(String, String, usize)> = Vec::new();
    let mut at = 0usize;
    while at + 4 < chars.len() {
        let word: String = chars[at..(at + 5).min(chars.len())].iter().collect();
        let before_word = at == 0 || !chars[at - 1].is_alphanumeric();
        let at_line_start = chars[..at].iter().all(|c| c.is_whitespace());
        if !before_word || at_line_start || !word.starts_with("mark:") {
            at += 1;
            continue;
        }
        let after_colon = at + 5;
        if after_colon < chars.len() && !chars[after_colon].is_whitespace() {
            at += 1;
            continue;
        }
        let mut i = after_colon;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        let kind_start = i;
        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '-') {
            i += 1;
        }
        let kind: String = chars[kind_start..i].iter().collect();
        while i < chars.len() && chars[i] == ' ' {
            i += 1;
        }
        if kind.is_empty() || i >= chars.len() || chars[i] != '"' {
            at += 1;
            continue;
        }
        i += 1;
        let value_start = i;
        while i < chars.len() && chars[i] != '"' {
            i += 1;
        }
        if i >= chars.len() {
            at += 1;
            continue;
        }
        let value: String = chars[value_start..i].iter().collect();
        if !value.trim().is_empty() {
            out.push((kind, value, at + 1));
        }
        at = i + 1;
    }
    out
}

/// Inline marks of the whole text, one record per mark found in a sentence.
pub fn inline_mark_records(source: &str, text: &str) -> Vec<Record> {
    let mut out: Vec<Record> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        for (kind, value, column) in inline_marks(line) {
            let key = format!("{}:{}:{}:{}", source, n + 1, column, kind);
            out.push(
                Record::new(KIND, &key, source)
                    .with_field("mark", &kind)
                    .with_field("value", &value)
                    .with_field("where", "inline")
                    .with_field("line", &(n + 1).to_string())
                    .with_field("column", &column.to_string()),
            );
        }
    }
    out
}

/// Every mark declaration, one record per mark, with the block it sits on,
/// and every inline mark in a sentence.
pub fn mark_records(source: &str, text: &str) -> Vec<Record> {
    let buffer = Buffer::from_text(text);
    let tree = parse(&buffer);
    let mut out: Vec<Record> = Vec::new();
    collect(&tree.nodes, source, "", &mut out);
    out.extend(inline_mark_records(source, text));
    out
}

pub fn index_marks(store: &mut Store, source: &str, text: &str) -> Result<(), String> {
    store.replace_source(source, KIND, mark_records(source, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_record_per_mark() {
        let text = "paragraph start\nmark: rule, step\nparagraph end\n";
        let records = mark_records("page.run", text);
        let marks: Vec<&str> = records.iter().map(|r| r.field("mark").unwrap()).collect();
        assert_eq!(marks, vec!["rule", "step"]);
    }

    #[test]
    fn no_mark_no_record() {
        let text = "paragraph start\nplain text\nparagraph end\n";
        assert!(mark_records("page.run", text).is_empty());
    }

    #[test]
    fn an_inline_mark_is_keyword_kind_and_value() {
        let text = "paragraph start\nname: p1\nLight is the mark: term \"photosynthesis\" of plants.\nparagraph end\n";
        let records = mark_records("page.run", text);
        let inline: Vec<&Record> =
            records.iter().filter(|r| r.field("where") == Some("inline")).collect();
        assert_eq!(inline.len(), 1);
        assert_eq!(inline[0].field("mark"), Some("term"));
        assert_eq!(inline[0].field("value"), Some("photosynthesis"));
        assert_eq!(inline[0].field("line"), Some("3"));
        assert_eq!(inline[0].field("column"), Some("14"));
    }

    #[test]
    fn a_declaration_is_not_an_inline_mark() {
        let text = "paragraph start\nmark: rule, step\nparagraph end\n";
        assert!(inline_mark_records("page.run", text).is_empty());
    }

    #[test]
    fn an_unclosed_or_empty_mark_is_ignored() {
        let text = "a mark: term \"open\nb mark: \"\"\nc bookmark: term \"x\"\n";
        assert!(inline_mark_records("page.run", text).is_empty());
    }
}
