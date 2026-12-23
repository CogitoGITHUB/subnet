// ai.rs -- the file type "ai": a conversation with an agent, kept as a runfile.
// Why: a saved conversation is a document like any other -- the index finds it, the
// dashboard counts it, and every UI renders the same blocks instead of inventing its own.
// Called by: filetypes.rs (found by scanning filetypes/types/).

/// A file type: its name, a short description, and the block kinds a page of it may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileType {
    pub name: &'static str,
    pub description: &'static str,
    pub elements: &'static [&'static str],
}

impl FileType {
    /// Build a file type from its name, description and allowed block kinds.
    pub const fn new(
        name: &'static str,
        description: &'static str,
        elements: &'static [&'static str],
    ) -> Self {
        Self {
            name,
            description,
            elements,
        }
    }

    /// Whether a page of this type may use a block.
    pub fn allows(&self, block: &str) -> bool {
        self.elements.contains(&block)
    }
}

/// The sections an ai page may hold, in this order.
pub const THE_SECTIONS: &[&str] = &["Prompt", "Answer"];

/// The ai type: one conversation, its prompts, answers, thoughts, tools and
/// permission asks.
pub const THE_TYPE: FileType = FileType::new(
    "ai",
    "a conversation with an AI agent: prompts, answers, thoughts, tools, permissions",
    &[
        "title",
        "prompt",
        "answer",
        "thought",
        "tool",
        "permission",
        "comment",
        "code",
        "paragraph",
    ],
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filetypes::filetypes::AI_BLOCKS;

    #[test]
    fn the_ai_type_takes_every_ai_block() {
        assert_eq!(THE_TYPE.name, "ai");
        for name in AI_BLOCKS {
            assert!(THE_TYPE.allows(name), "the ai type is missing {name}");
        }
    }

    #[test]
    fn a_plain_block_is_still_allowed() {
        assert!(THE_TYPE.allows("title"));
        assert!(THE_TYPE.allows("paragraph"));
        assert!(!THE_TYPE.allows("chapter"));
    }

    #[test]
    fn an_ai_page_parses_without_errors() {
        let page = "title start\nkind: ai\nA conversation\ntitle end\n\n\
                    prompt start\nwrite hello.txt\nprompt end\n\n\
                    thought start\nI will write it\nthought end\n\n\
                    tool start\nname: write\nstatus: completed\nwritten\ntool end\n\n\
                    permission start\nrequest: write hello.txt\ndecision: allow-once\npermission end\n\n\
                    answer start\ndone\nanswer end\n";
        let buffer = crate::buffer::Buffer::from_text(page);
        let tree = crate::parser::parse(&buffer);
        assert!(tree.errors().is_empty(), "errors: {:?}", tree.errors());
        assert!(tree.round_trips(&buffer));
    }
}
