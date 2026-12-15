use crate::buffer::Buffer;
use crate::database_record::Record;
use crate::database_store::Store;
use crate::parser::{parse, Node};

const KIND: &str = "link";

fn collect_links(
    nodes: &[Node],
    buffer: &Buffer,
    source: &str,
    parent: &str,
    out: &mut Vec<Record>,
) {
    for node in nodes {
        if let Node::Block(block) = node {
            let mut inner = parent.to_string();
            if block.name == "link" {
                let get = |key: &str| {
                    block
                        .declarations
                        .iter()
                        .find(|d| d.keyword == key)
                        .map(|d| d.value.trim().to_string())
                        .unwrap_or_default()
                };
                let name = get("name");
                let end = buffer.line_at(block.span.end.saturating_sub(1));
                let key = format!("{}:{}", source, block.line);
                out.push(
                    Record::new(KIND, &key, source)
                        .with_field("name", &name)
                        .with_field("face", &get("face"))
.with_field("relation", &{ let r = get("relation"); if r.is_empty() { "reference".to_string() } else { r } })
.with_field("mode", &{ let m = get("mode"); if m.is_empty() { "link".to_string() } else { m } })
                        .with_field("target", &get("target"))
                        .with_field("line", &block.line.to_string())
                        .with_field("end-line", &end.to_string())
                        .with_field("parent", parent),
                );
                inner = name;
            }
            collect_links(&block.children, buffer, source, &inner, out);
        }
    }
}

pub fn link_records(source: &str, text: &str) -> Vec<Record> {
    let buffer = Buffer::from_text(text);
    let tree = parse(&buffer);
    let mut out: Vec<Record> = Vec::new();
    collect_links(&tree.nodes, &buffer, source, "", &mut out);
    out
}

pub fn index_links(store: &mut Store, source: &str, text: &str) -> Result<(), String> {
    store.replace_source(source, KIND, link_records(source, text))
}

pub fn forget_links(store: &mut Store, source: &str) -> Result<(), String> {
    store.replace_source(source, KIND, Vec::new())
}

/// Where a link target leads: the file, the line and what the target is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPlace {
    pub source: String,
    pub line: u32,
    pub scope: String,
}

/// What a target names, from the database. A track step leads to its
/// reference line and is "step"; a named block is "chapter" when it is a
/// chapter and "block" otherwise; a file is "book" for a book page and
/// "page" for any other. A target that names nothing resolves to None.
pub fn resolve_target(store: &Store, target: &str) -> Option<LinkPlace> {
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    for r in store.of_kind("track-item") {
        if r.field("target") == Some(target) {
            return Some(LinkPlace {
                source: r.source.clone(),
                line: r.field("line").and_then(|l| l.parse().ok()).unwrap_or(1),
                scope: "step".to_string(),
            });
        }
    }
    for r in store.of_kind("name") {
        if r.field("name") == Some(target) {
            let scope = if r.field("block") == Some("chapter") { "chapter" } else { "block" };
            return Some(LinkPlace {
                source: r.source.clone(),
                line: r.field("line").and_then(|l| l.parse().ok()).unwrap_or(1),
                scope: scope.to_string(),
            });
        }
    }
    for r in store.of_kind("file") {
        let last = r.key.rsplit('/').next().unwrap_or("");
        if r.key == target || last == target {
            let scope = if r.field("kind") == Some("book") { "book" } else { "page" };
            return Some(LinkPlace { source: r.key.clone(), line: 1, scope: scope.to_string() });
        }
    }
    None
}

pub fn broken_links(store: &Store) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for r in store.of_kind("link") {
        let t = r.field("target").unwrap_or("").trim().to_string();
        if t.is_empty() || resolve_target(store, &t).is_none() {
            out.push((r.key.clone(), t));
        }
    }
    out.sort();
    out
}

pub fn backlinks_of(store: &Store, target: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for r in store.of_kind("link") {
        if r.field("target").unwrap_or("").trim() == target {
            out.push((r.key.clone(), r.field("relation").unwrap_or("reference").to_string()));
        }
    }
    out.sort();
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let mut s = Store::new();
        s.put(Record::new("file", "book.run", "book.run").with_field("kind", "book"));
        s.put(
            Record::new("name", "book.run:3", "book.run")
                .with_field("name", "the idea")
                .with_field("block", "chapter")
                .with_field("line", "3"),
        );
        s.put(
            Record::new("track-item", "day.run:1", "day.run")
                .with_field("target", "water")
                .with_field("line", "8"),
        );
        s.put(Record::new("link", "book.run:9", "book.run").with_field("target", "water"));
        s
    }

    #[test]
    fn a_target_is_a_book_a_chapter_a_step_or_a_block() {
        let s = store();
        let book = resolve_target(&s, "book.run").unwrap();
        assert_eq!((book.scope.as_str(), book.line), ("book", 1));
        let chapter = resolve_target(&s, "the idea").unwrap();
        assert_eq!((chapter.scope.as_str(), chapter.line), ("chapter", 3));
        let step = resolve_target(&s, "water").unwrap();
        assert_eq!((step.source.as_str(), step.scope.as_str(), step.line), ("day.run", "step", 8));
        assert!(resolve_target(&s, "nowhere").is_none());
    }

    #[test]
    fn a_step_target_is_not_a_broken_link() {
        let s = store();
        assert!(broken_links(&s).is_empty());
    }

    #[test]
    fn a_link_to_nothing_is_broken() {
        let mut s = store();
        s.put(Record::new("link", "book.run:12", "book.run").with_field("target", "nowhere"));
        assert_eq!(
            broken_links(&s),
            vec![("book.run:12".to_string(), "nowhere".to_string())]
        );
    }
}
