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

/// Every mark declaration, one record per mark, with the block it sits on.
pub fn mark_records(source: &str, text: &str) -> Vec<Record> {
    let buffer = Buffer::from_text(text);
    let tree = parse(&buffer);
    let mut out: Vec<Record> = Vec::new();
    collect(&tree.nodes, source, "", &mut out);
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
}
