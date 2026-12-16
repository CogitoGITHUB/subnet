use crate::buffer::Buffer;
use crate::database_record::Record;
use crate::database_store::Store;
use crate::parser::{parse, Node};

const KIND: &str = "reference";

/// The page kind, from the title block, so a track's reference blocks
/// (its steps) are not read as citations.
fn page_kind(nodes: &[Node]) -> String {
    for node in nodes {
        if let Node::Block(block) = node {
            if block.name == "title" {
                for d in &block.declarations {
                    if d.keyword == "kind" {
                        return d.value.trim().split_whitespace().next().unwrap_or("").to_string();
                    }
                }
            }
        }
    }
    String::new()
}

fn collect(nodes: &[Node], source: &str, out: &mut Vec<Record>) {
    for node in nodes {
        if let Node::Block(block) = node {
            if block.name == "reference" {
                let get = |key: &str| {
                    block
                        .declarations
                        .iter()
                        .find(|d| d.keyword == key)
                        .map(|d| d.value.trim().to_string())
                        .unwrap_or_default()
                };
                let key = format!("{}:{}", source, block.line);
                out.push(
                    Record::new(KIND, &key, source)
                        .with_field("target", &get("target"))
                        .with_field("name", &get("name"))
                        .with_field("caption", &get("caption"))
                        .with_field("line", &block.line.to_string()),
                );
            }
            collect(&block.children, source, out);
        }
    }
}

pub fn reference_records(source: &str, text: &str) -> Vec<Record> {
    let buffer = Buffer::from_text(text);
    let tree = parse(&buffer);
    if page_kind(&tree.nodes) == "track" {
        return Vec::new();
    }
    let mut out: Vec<Record> = Vec::new();
    collect(&tree.nodes, source, &mut out);
    out
}

pub fn index_references(store: &mut Store, source: &str, text: &str) -> Result<(), String> {
    store.replace_source(source, KIND, reference_records(source, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_block_is_a_record() {
        let text = "reference start\nname: racket-guide\ntarget: https://docs.racket-lang.org\ncaption: The Racket Guide\nreference end\n";
        let records = reference_records("page.run", text);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].field("name"), Some("racket-guide"));
        assert_eq!(records[0].field("caption"), Some("The Racket Guide"));
        assert_eq!(records[0].field("line"), Some("1"));
    }

    #[test]
    fn no_reference_no_record() {
        assert!(reference_records("page.run", "paragraph start\nplain\nparagraph end\n").is_empty());
    }

    #[test]
    fn a_track_step_is_not_a_citation() {
        let text = "title start\nkind: track\nDay\ntitle end\nreference start\ntarget: water\nreference end\n";
        assert!(reference_records("day.run", text).is_empty());
    }
}
