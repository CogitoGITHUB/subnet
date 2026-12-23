//! A conversation as a runfile document.
//!
//! The transcript of an agent conversation is written as runfile blocks -
//! prompt, answer, thought, tool and permission - so one document holds the
//! whole exchange: it can be saved, indexed and read back by every UI that
//! renders runfile. The block types are the ones the ai plan names; runfile
//! grows them in its own package, and this module writes and reads them
//! without depending on that package's reader.

/// What a transcript block holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// What the user asked.
    Prompt,
    /// What the agent answered.
    Answer,
    /// What the agent reasoned.
    Thought,
    /// A tool call, and the change it proposed.
    Tool,
    /// A question the agent asked before acting.
    Permission,
}

impl Kind {
    /// The block name in the runfile document.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Prompt => "prompt",
            Kind::Answer => "answer",
            Kind::Thought => "thought",
            Kind::Tool => "tool",
            Kind::Permission => "permission",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "prompt" => Some(Kind::Prompt),
            "answer" => Some(Kind::Answer),
            "thought" => Some(Kind::Thought),
            "tool" => Some(Kind::Tool),
            "permission" => Some(Kind::Permission),
            _ => None,
        }
    }
}

/// One block of the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    pub text: String,
    /// The block's field lines, in the order they are written.
    pub fields: Vec<(String, String)>,
}

impl Block {
    pub fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            fields: Vec::new(),
        }
    }

    /// The block with one field set, replacing an earlier value.
    pub fn with_field(mut self, name: &str, value: impl Into<String>) -> Self {
        self.set_field(name, value);
        self
    }

    pub fn set_field(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        match self.fields.iter_mut().find(|(key, _)| key == name) {
            Some((_, old)) => *old = value,
            None => self.fields.push((name.to_string(), value)),
        }
    }

    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// A conversation, its blocks in order and the tokens it used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transcript {
    blocks: Vec<Block>,
    tokens_in: u64,
    tokens_out: u64,
}

impl Transcript {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn blocks_mut(&mut self) -> &mut [Block] {
        &mut self.blocks
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub fn tokens_in(&self) -> u64 {
        self.tokens_in
    }

    pub fn tokens_out(&self) -> u64 {
        self.tokens_out
    }

    /// The tokens used, both ways.
    pub fn tokens(&self) -> u64 {
        self.tokens_in + self.tokens_out
    }

    /// Counts the tokens the agent reported.
    pub fn add_usage(&mut self, input: u64, output: u64) {
        self.tokens_in = input;
        self.tokens_out = output;
    }

    /// A rough token count of the text, for a client that reports none:
    /// about four characters to a token.
    pub fn estimate_tokens(text: &str) -> u64 {
        ((text.chars().count() as u64) + 3) / 4
    }

    /// Starts a block.
    pub fn push(&mut self, kind: Kind, text: impl Into<String>) -> usize {
        self.blocks.push(Block::new(kind, text));
        self.blocks.len() - 1
    }

    /// Adds to the last block of this kind, or starts one: a streamed answer
    /// arrives in chunks, and they are one block.
    pub fn append(&mut self, kind: Kind, chunk: &str) -> usize {
        match self.blocks.iter_mut().rposition(|block| block.kind == kind) {
            Some(index) => {
                self.blocks[index].text.push_str(chunk);
                index
            }
            None => self.push(kind, chunk),
        }
    }

    /// The last block of this kind.
    pub fn last_of(&self, kind: Kind) -> Option<&Block> {
        self.blocks.iter().rev().find(|block| block.kind == kind)
    }

    /// The block with this field value, changed in place.
    pub fn block_with_field_mut(&mut self, name: &str, value: &str) -> Option<&mut Block> {
        self.blocks
            .iter_mut()
            .find(|block| block.field(name) == Some(value))
    }

    /// The conversation as a runfile document.
    pub fn to_runfile(&self) -> String {
        let mut out = String::new();
        out.push_str("title start\nkind: ai\ntags: ai transcript\n");
        if self.tokens_in != 0 || self.tokens_out != 0 {
            out.push_str(&format!("tokens-in: {}\n", self.tokens_in));
            out.push_str(&format!("tokens-out: {}\n", self.tokens_out));
        }
        out.push_str("An AI conversation\ntitle end\n");
        for block in &self.blocks {
            let name = block.kind.name();
            out.push_str(name);
            out.push_str(" start\n");
            for (key, value) in &block.fields {
                out.push_str(key);
                out.push_str(": ");
                out.push_str(value);
                out.push('\n');
            }
            out.push_str(&block.text);
            if !block.text.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(name);
            out.push_str(" end\n");
        }
        out
    }

    /// Reads a conversation back from a runfile document.
    ///
    /// Unknown blocks are skipped, so a document that also holds other
    /// runfile boxes still reads.
    pub fn parse(text: &str) -> Self {
        let mut transcript = Self::default();
        let lines: Vec<&str> = text.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i].trim_end();
            i += 1;
            let Some((name, rest)) = line.split_once(' ') else {
                continue;
            };
            if rest.trim() != "start" {
                continue;
            }
            let closing = format!("{name} end");
            if name == "title" {
                // The title block carries the document's own fields: the
                // tokens the conversation used are read back from there.
                while i < lines.len() && lines[i].trim_end() != closing {
                    if let Some((key, value)) = field_line(lines[i].trim_end()) {
                        match key.as_str() {
                            "tokens-in" => transcript.tokens_in = value.parse().unwrap_or(0),
                            "tokens-out" => transcript.tokens_out = value.parse().unwrap_or(0),
                            _ => {}
                        }
                    }
                    i += 1;
                }
                if i < lines.len() {
                    i += 1;
                }
                continue;
            }
            let Some(kind) = Kind::from_name(name) else {
                continue;
            };
            let mut fields = Vec::new();
            let mut content = Vec::new();
            let mut in_fields = true;
            while i < lines.len() && lines[i].trim_end() != closing {
                let text = lines[i].trim_end();
                i += 1;
                if in_fields {
                    if let Some((key, value)) = field_line(text) {
                        fields.push((key, value));
                        continue;
                    }
                    in_fields = false;
                }
                content.push(text);
            }
            if i < lines.len() {
                i += 1;
            }
            let mut block = Block::new(kind, content.join("\n"));
            block.fields = fields;
            transcript.blocks.push(block);
        }
        transcript
    }
}

/// One `key: value` field line, if the line is one.
fn field_line(line: &str) -> Option<(String, String)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return None;
    }
    Some((key.to_string(), value.trim_start().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transcript_writes_and_reads_back() {
        let mut transcript = Transcript::new();
        transcript.push(Kind::Prompt, "explain this block");
        transcript.append(Kind::Answer, "it is ");
        transcript.append(Kind::Answer, "a title");
        transcript.push(Kind::Thought, "the name says it");
        transcript.push(Kind::Tool, "edit the page\n-old\n+new");
        let tool = transcript.blocks().len() - 1;
        transcript.blocks_mut()[tool].set_field("id", "t1");
        transcript.blocks_mut()[tool].set_field("status", "completed");
        transcript.push(Kind::Permission, "Allow the edit?");
        transcript.add_usage(10, 20);

        let document = transcript.to_runfile();
        assert!(document.contains("prompt start\n"));
        assert!(document.contains("answer start\nit is a title\nanswer end\n"));
        assert!(document.contains("tool start\nid: t1\nstatus: completed\n"));
        assert!(document.contains("permission end"));

        let read = Transcript::parse(&document);
        assert_eq!(read.blocks(), transcript.blocks());
        assert_eq!(read.tokens(), 30);
    }

    #[test]
    fn parse_skips_unknown_blocks() {
        let document = "\
title start
kind: ai
title end
prompt start
hello
prompt end
other start
ignored
other end
answer start
hi
answer end
";
        let transcript = Transcript::parse(document);
        assert_eq!(transcript.blocks().len(), 2);
        assert_eq!(transcript.blocks()[0].kind, Kind::Prompt);
        assert_eq!(transcript.blocks()[1].kind, Kind::Answer);
    }

    #[test]
    fn chunk_appends_to_the_last_block_of_the_kind() {
        let mut transcript = Transcript::new();
        transcript.append(Kind::Answer, "a");
        transcript.push(Kind::Thought, "hmm");
        transcript.append(Kind::Answer, "b");
        assert_eq!(transcript.blocks().len(), 2);
        assert_eq!(transcript.last_of(Kind::Answer).unwrap().text, "ab");
    }

    #[test]
    fn a_field_is_replaced_not_repeated() {
        let mut block = Block::new(Kind::Tool, "t");
        block.set_field("id", "1");
        block.set_field("id", "2");
        assert_eq!(block.fields, vec![("id".to_string(), "2".to_string())]);
    }

    #[test]
    fn tokens_are_estimated_from_characters() {
        assert_eq!(Transcript::estimate_tokens(""), 0);
        assert_eq!(Transcript::estimate_tokens("abcd"), 1);
        assert_eq!(Transcript::estimate_tokens("abcde"), 2);
    }
}
