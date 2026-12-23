//! Keys from the terminal byte stream, and the one-line messages a pane can be fed.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Newline,
    Backspace,
    Delete,
    Esc,
    Tab,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    CtrlC,
    CtrlD,
    CtrlL,
    CtrlJ,
    /// Text that arrived between bracketed-paste markers.
    Paste(String),
    Unknown,
}

enum Parsed {
    /// A key and how many bytes it used.
    Key(Key, usize),
    /// Not enough bytes yet; keep them and wait for more.
    Incomplete,
    /// Consume `usize` bytes and emit nothing useful.
    Skip(usize),
}

/// A stateless byte counter in front of the parser: a sequence may be split
/// across reads, so unfinished bytes stay in the buffer.
pub struct Parser {
    buf: Vec<u8>,
}

impl Parser {
    pub fn new() -> Self {
        Parser { buf: Vec::new() }
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Key> {
        self.buf.extend_from_slice(bytes);
        let mut keys = Vec::new();
        loop {
            match parse_one(&self.buf) {
                Parsed::Key(key, used) => {
                    self.buf.drain(..used);
                    keys.push(key);
                },
                Parsed::Skip(n) => {
                    self.buf.drain(..n);
                },
                Parsed::Incomplete => break,
            }
        }
        keys
    }

    /// Called when no more bytes arrive for a while: a lone ESC is the Esc key.
    pub fn flush(&mut self) -> Vec<Key> {
        if self.buf.len() == 1 && self.buf[0] == 0x1b {
            self.buf.clear();
            return vec![Key::Esc];
        }
        Vec::new()
    }
}

fn is_final(b: u8) -> bool {
    (0x40..=0x7e).contains(&b)
}

fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}

fn parse_one(buf: &[u8]) -> Parsed {
    let first = match buf.first() {
        Some(b) => *b,
        None => return Parsed::Incomplete,
    };
    if first == 0x1b {
        return parse_escape(buf);
    }
    match first {
        0x03 => Parsed::Key(Key::CtrlC, 1),
        0x04 => Parsed::Key(Key::CtrlD, 1),
        0x09 => Parsed::Key(Key::Tab, 1),
        0x0a => Parsed::Key(Key::CtrlJ, 1),
        0x0c => Parsed::Key(Key::CtrlL, 1),
        0x0d => Parsed::Key(Key::Enter, 1),
        0x08 | 0x7f => Parsed::Key(Key::Backspace, 1),
        b if b < 0x20 => Parsed::Skip(1),
        _ => {
            let len = utf8_len(first);
            if buf.len() < len {
                return Parsed::Incomplete;
            }
            match std::str::from_utf8(&buf[..len]) {
                Ok(s) => match s.chars().next() {
                    Some(c) => Parsed::Key(Key::Char(c), len),
                    None => Parsed::Skip(len),
                },
                Err(_) => Parsed::Skip(len),
            }
        },
    }
}

fn parse_escape(buf: &[u8]) -> Parsed {
    if buf.len() == 1 {
        return Parsed::Incomplete;
    }
    if buf[1] == b'[' {
        // CSI: find the final byte.
        for (i, b) in buf.iter().enumerate().skip(2) {
            if is_final(*b) {
                let seq = &buf[2..=i];
                if seq == b"200~" {
                    // bracketed paste: wait for the closing marker
                    let rest = &buf[i + 1..];
                    return match find(rest, b"\x1b[201~") {
                        Some(end) => {
                            let text = String::from_utf8_lossy(&rest[..end]).into_owned();
                            // prefix (i + 1) + text + closing marker (6)
                            Parsed::Key(Key::Paste(text), i + 1 + end + 6)
                        },
                        None => Parsed::Incomplete,
                    };
                }
                let key = match seq {
                    b"A" => Key::Up,
                    b"B" => Key::Down,
                    b"C" => Key::Right,
                    b"D" => Key::Left,
                    b"H" => Key::Home,
                    b"F" => Key::End,
                    b"5~" => Key::PageUp,
                    b"6~" => Key::PageDown,
                    b"1~" => Key::Home,
                    b"4~" => Key::End,
                    b"3~" => Key::Delete,
                    _ => Key::Unknown,
                };
                return Parsed::Key(key, i + 1);
            }
        }
        return Parsed::Incomplete;
    }
    if buf[1] == b'\r' {
        return Parsed::Key(Key::Newline, 2); // Alt-Enter
    }
    if buf[1] == 0x7f {
        return Parsed::Key(Key::Backspace, 2);
    }
    // Alt-<char>: report the char itself.
    let len = utf8_len(buf[1]);
    if buf.len() < 1 + len {
        return Parsed::Incomplete;
    }
    match std::str::from_utf8(&buf[1..1 + len]) {
        Ok(s) => match s.chars().next() {
            Some(c) => Parsed::Key(Key::Char(c), 1 + len),
            None => Parsed::Skip(1 + len),
        },
        Err(_) => Parsed::Skip(1 + len),
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// What a line sent to an AI pane means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Attach the file at this path as context.
    File(PathBuf),
    /// Attach this literal text as context.
    Text(String),
    /// Send this text as a prompt.
    Prompt(String),
}

/// The marker every delivered message starts with, so a pane can tell a pipe
/// from something the user typed or pasted.
pub const MESSAGE_PREFIX: &str = "zai:";

/// `zai:file:<path>`, `zai:text:<text>`, anything else is a prompt.
/// Unknown `zai:` messages are ignored rather than sent to the agent.
pub fn parse_message(line: &str) -> Option<Message> {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(path) = line.strip_prefix("zai:file:") {
        Some(Message::File(PathBuf::from(path)))
    } else if let Some(text) = line.strip_prefix("zai:text:") {
        Some(Message::Text(text.to_string()))
    } else if line.starts_with(MESSAGE_PREFIX) {
        None
    } else {
        Some(Message::Prompt(line.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &[u8]) -> Vec<Key> {
        let mut parser = Parser::new();
        parser.feed(bytes)
    }

    #[test]
    fn plain_text_is_chars() {
        assert_eq!(keys(b"hi"), vec![Key::Char('h'), Key::Char('i')]);
    }

    #[test]
    fn enter_and_alt_enter_differ() {
        assert_eq!(keys(b"\r"), vec![Key::Enter]);
        assert_eq!(keys(b"\x1b\r"), vec![Key::Newline]);
        assert_eq!(keys(b"\n"), vec![Key::CtrlJ]);
    }

    #[test]
    fn arrows_and_pages() {
        assert_eq!(
            keys(b"\x1b[A\x1b[B\x1b[5~\x1b[6~"),
            vec![Key::Up, Key::Down, Key::PageUp, Key::PageDown]
        );
    }

    #[test]
    fn a_split_escape_sequence_waits() {
        let mut parser = Parser::new();
        assert!(parser.feed(b"\x1b[").is_empty());
        assert_eq!(parser.feed(b"A"), vec![Key::Up]);
    }

    #[test]
    fn a_lone_escape_flushes_as_esc() {
        let mut parser = Parser::new();
        assert!(parser.feed(b"\x1b").is_empty());
        assert_eq!(parser.flush(), vec![Key::Esc]);
    }

    #[test]
    fn bracketed_paste_is_one_key() {
        assert_eq!(
            keys(b"\x1b[200~hello\nworld\x1b[201~"),
            vec![Key::Paste("hello\nworld".to_string())]
        );
    }

    #[test]
    fn messages() {
        assert_eq!(
            parse_message("zai:file:/tmp/x"),
            Some(Message::File(PathBuf::from("/tmp/x")))
        );
        assert_eq!(
            parse_message("zai:text:hi"),
            Some(Message::Text("hi".to_string()))
        );
        assert_eq!(
            parse_message("fix this"),
            Some(Message::Prompt("fix this".to_string()))
        );
        assert_eq!(parse_message("zai:unknown:1"), None);
    }
}
