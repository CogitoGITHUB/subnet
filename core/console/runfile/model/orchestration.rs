//! One job: the orchestration elements of a parsed tree.
//!
//! The parser knows block names and declarations; the orchestration area knows
//! what an agent, task, session or state means. This file is the one bridge
//! between them: it walks the tree, keeps the four element blocks and hands
//! their declarations over as fields.

use crate::orchestration::document::{Document, Element};
use crate::orchestration::field::{Field, FieldError};
use crate::parser::{Block, Node, Tree};

/// Reads every orchestration element of a parsed tree, in the order it
/// appears, and checks them together.
pub fn document(tree: &Tree) -> Result<Document, FieldError> {
    Document::read(&elements(tree))
}

/// Every orchestration element of a parsed tree, in the order it appears.
pub fn elements(tree: &Tree) -> Vec<Element> {
    let mut out = Vec::new();
    for node in &tree.nodes {
        collect(node, &mut out);
    }
    out
}

fn collect(node: &Node, out: &mut Vec<Element>) {
    let Node::Block(block) = node else {
        return;
    };
    if crate::orchestration::document::BLOCKS.contains(&block.name.as_str()) {
        out.push(Element::new(block.name.as_str(), fields_of(block)));
    }
    for child in &block.children {
        collect(child, out);
    }
}

fn fields_of(block: &Block) -> Vec<Field> {
    block
        .declarations
        .iter()
        .map(|declaration| Field::new(declaration.keyword.as_str(), declaration.value.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use crate::orchestration::state::State;
    use crate::parser::{parse, Tree};

    fn tree(text: &str) -> Tree {
        parse(&Buffer::from_text(text))
    }

    #[test]
    fn a_parsed_file_reads_as_a_document() {
        let text = "title start\nOrchestration\ntitle end\n\
                    session start\nname: work\nlayout: columns\nsession end\n\
                    agent start\nname: writer\nsession: work\nagent end\n";
        let read = document(&tree(text)).unwrap();
        assert_eq!(read.sessions.len(), 1);
        assert_eq!(read.agents.len(), 1);
        assert_eq!(read.agents[0].session, "work");
        assert_eq!(read.agents[0].state, "idle");
    }

    #[test]
    fn a_state_block_written_back_is_read_again() {
        let state = State {
            of: String::from("writer"),
            state: String::from("done"),
            since: Some(String::from("2026-12-17T14:05:00")),
            note: None,
            pane: None,
            session: Some(String::from("work")),
        };
        let text = format!("title start\nOrchestration\ntitle end\n{}", state.render());
        let read = document(&tree(&text)).unwrap();
        assert_eq!(read.states, vec![state]);
    }
}
