//! One job: read a RUNFILE-DOCUMENT page into the parts the editor draws.
//!
//! The page is the text the runfile crate writes: a first line naming the
//! format, then file, node block, decl and error lines, and a last end line.
//! A field splits on spaces, a quoted field keeps its spaces, and a doubled
//! quote inside quotes is one quote.
//!
//! The numbers (line, offset, depth) cross the seam as the text the page
//! wrote, not as a Rust integer: the Racket side reads them with
//! string->number, so a page that wrote a rational, a radix or a complex
//! number keeps exactly the number Racket made of it before this moved.
//! The same is true of a refusal: it carries the first line, and the Racket
//! side prints it with ~s, Racket's own string printer.

#[derive(Debug, Clone, PartialEq)]
pub struct Decl {
    pub keyword: String,
    pub value: String,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub name: String,
    pub start_line: String,
    pub start: String,
    pub end_line: String,
    pub end: String,
    pub depth: String,
    pub decls: Vec<Decl>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub kind: String,
    pub line: String,
    pub offset: String,
    pub opener_line: String,
    pub what: String,
    pub what_to_do: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Page {
    Read {
        file: String,
        version: u32,
        blocks: Vec<Block>,
        faults: Vec<Fault>,
    },
    Refused {
        first_line: String,
    },
}

/// fields-of: one line as its fields. Spaces separate fields, quotes group
/// them, and a quote inside quotes is written twice.
pub fn fields_of(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut fields: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut i = 0;
    while i < len {
        let c = chars[i];
        if in_quotes {
            if c == '"' {
                if i + 1 < len && chars[i + 1] == '"' {
                    current.push('"');
                    i += 2;
                } else {
                    i += 1;
                    in_quotes = false;
                }
            } else {
                current.push(c);
                i += 1;
            }
        } else if c == '"' {
            i += 1;
            in_quotes = true;
        } else if c == ' ' {
            if !current.is_empty() {
                fields.push(std::mem::take(&mut current));
            }
            i += 1;
        } else {
            current.push(c);
            i += 1;
        }
    }
    if !current.is_empty() {
        fields.push(current);
    }
    fields
}

/// The lines of a page, split the way racket/string's string-split does with
/// "\n": one separator is trimmed from each end, then the text splits, and an
/// all-empty result is the empty list.
fn page_lines(text: &str) -> Vec<String> {
    let mut rest = text;
    if let Some(after) = rest.strip_prefix('\n') {
        rest = after;
    }
    if let Some(before) = rest.strip_suffix('\n') {
        rest = before;
    }
    let parts: Vec<String> = rest.split('\n').map(str::to_string).collect();
    if parts.len() == 1 && parts[0].is_empty() {
        Vec::new()
    } else {
        parts
    }
}

fn at(fields: &[String], index: usize) -> String {
    fields.get(index).cloned().unwrap_or_default()
}

/// read-page: the document text as a page, or the refusal that names its
/// first line.
pub fn read_page(text: &str) -> Page {
    let lines = page_lines(text);
    let first = lines.first().cloned().unwrap_or_default();
    if first != "RUNFILE-DOCUMENT 1" {
        return Page::Refused { first_line: first };
    }
    let mut file = String::new();
    let mut blocks: Vec<Block> = Vec::new();
    let mut faults: Vec<Fault> = Vec::new();
    for line in &lines[1..] {
        let fields = fields_of(line);
        let tag = at(&fields, 0);
        if fields.len() >= 2 && tag == "file" {
            file = at(&fields, 1);
        } else if fields.len() >= 8 && tag == "node" && at(&fields, 1) == "block" {
            blocks.push(Block {
                name: at(&fields, 2),
                start_line: at(&fields, 3),
                start: at(&fields, 4),
                end_line: at(&fields, 5),
                end: at(&fields, 6),
                depth: at(&fields, 7),
                decls: Vec::new(),
            });
        } else if fields.len() >= 5 && tag == "decl" && !blocks.is_empty() {
            if let Some(top) = blocks.last_mut() {
                top.decls.push(Decl {
                    keyword: at(&fields, 1),
                    value: at(&fields, 2),
                    line: at(&fields, 3),
                });
            }
        } else if fields.len() >= 7 && tag == "error" {
            faults.push(Fault {
                kind: at(&fields, 1),
                line: at(&fields, 2),
                offset: at(&fields, 3),
                opener_line: at(&fields, 4),
                what: at(&fields, 5),
                what_to_do: at(&fields, 6),
            });
        }
    }
    Page::Read {
        file,
        version: 1,
        blocks,
        faults,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        fields_of(line).into_iter().map(|f| f.to_string()).collect()
    }

    fn decl(keyword: &str, value: &str, line: &str) -> Decl {
        Decl {
            keyword: keyword.to_string(),
            value: value.to_string(),
            line: line.to_string(),
        }
    }

    fn block(name: &str, fields: [&str; 5], decls: Vec<Decl>) -> Block {
        Block {
            name: name.to_string(),
            start_line: fields[0].to_string(),
            start: fields[1].to_string(),
            end_line: fields[2].to_string(),
            end: fields[3].to_string(),
            depth: fields[4].to_string(),
            decls,
        }
    }

    fn fault(fields: [&str; 6]) -> Fault {
        Fault {
            kind: fields[0].to_string(),
            line: fields[1].to_string(),
            offset: fields[2].to_string(),
            opener_line: fields[3].to_string(),
            what: fields[4].to_string(),
            what_to_do: fields[5].to_string(),
        }
    }

    #[test]
    fn a_line_splits_on_spaces() {
        assert_eq!(words(""), Vec::<String>::new());
        assert_eq!(words("a"), vec!["a"]);
        assert_eq!(words("a b"), vec!["a", "b"]);
        assert_eq!(words(" a  b "), vec!["a", "b"]);
        assert_eq!(words("é ☃"), vec!["é", "☃"]);
    }

    #[test]
    fn quotes_group_and_double() {
        assert_eq!(words("\"a b\" c"), vec!["a b", "c"]);
        assert_eq!(words("a \"b\"\"c\" d"), vec!["a", "b\"c", "d"]);
        assert_eq!(words("ab\"c d\""), vec!["abc d"]);
        assert_eq!(words("\"\""), Vec::<String>::new());
        assert_eq!(words("\"\" x"), vec!["x"]);
        assert_eq!(words("\"x"), vec!["x"]);
    }

    #[test]
    fn page_lines_match_racket_string_split() {
        assert_eq!(page_lines(""), Vec::<String>::new());
        assert_eq!(page_lines("\n"), Vec::<String>::new());
        assert_eq!(page_lines("\n\n"), Vec::<String>::new());
        assert_eq!(page_lines("a\n"), vec!["a"]);
        assert_eq!(page_lines("\na"), vec!["a"]);
        assert_eq!(page_lines("\n\na"), vec!["", "a"]);
        assert_eq!(page_lines("a\n\nb"), vec!["a", "", "b"]);
        assert_eq!(page_lines("a\n\n\n"), vec!["a", "", ""]);
        assert_eq!(page_lines("\n\n\n"), vec!["", ""]);
    }

    #[test]
    fn an_empty_page_is_refused_by_its_first_line() {
        assert_eq!(
            read_page(""),
            Page::Refused {
                first_line: String::new()
            }
        );
        assert_eq!(
            read_page("bad"),
            Page::Refused {
                first_line: "bad".to_string()
            }
        );
        assert_eq!(
            read_page("\n\nRUNFILE-DOCUMENT 1"),
            Page::Refused {
                first_line: String::new()
            }
        );
    }

    #[test]
    fn a_header_alone_is_an_empty_page() {
        let empty = Page::Read {
            file: String::new(),
            version: 1,
            blocks: Vec::new(),
            faults: Vec::new(),
        };
        assert_eq!(read_page("RUNFILE-DOCUMENT 1"), empty);
        assert_eq!(read_page("RUNFILE-DOCUMENT 1\n"), empty);
        assert_eq!(read_page("RUNFILE-DOCUMENT 1\n\n"), empty);
    }

    #[test]
    fn the_last_file_line_wins() {
        let page = read_page("RUNFILE-DOCUMENT 1\nfile \"a.run\"\nfile b.run\nend");
        match page {
            Page::Read { file, .. } => assert_eq!(file, "b.run"),
            Page::Refused { .. } => panic!("the page should read"),
        }
    }

    #[test]
    fn blocks_keep_their_order_and_decls_join_the_latest() {
        let page = read_page(
            "RUNFILE-DOCUMENT 1\n\
             node block title 1 0 3 20 0\n\
             decl kind \"x\" 2 5\n\
             decl other y 4 9\n\
             node block para 2 5 3 15 1\n\
             decl inner z 6 7\n\
             end",
        );
        match page {
            Page::Read { blocks, .. } => {
                assert_eq!(
                    blocks,
                    vec![
                        block(
                            "title",
                            ["1", "0", "3", "20", "0"],
                            vec![decl("kind", "x", "2"), decl("other", "y", "4")]
                        ),
                        block(
                            "para",
                            ["2", "5", "3", "15", "1"],
                            vec![decl("inner", "z", "6")]
                        )
                    ]
                );
            }
            Page::Refused { .. } => panic!("the page should read"),
        }
    }

    #[test]
    fn a_decl_before_a_block_is_dropped() {
        let page = read_page("RUNFILE-DOCUMENT 1\ndecl kind x 1 2\nnode block a 1 0 1 1 0\nend");
        match page {
            Page::Read { blocks, .. } => {
                assert_eq!(blocks, vec![block("a", ["1", "0", "1", "1", "0"], vec![])])
            }
            Page::Refused { .. } => panic!("the page should read"),
        }
    }

    #[test]
    fn short_lines_are_ignored_and_extra_fields_are_not() {
        let page = read_page(
            "RUNFILE-DOCUMENT 1\n\
             node block short 1 0 1 1\n\
             node other a 1 0 1 1 0\n\
             node block long 1 0 1 1 0 extra\n\
             error e 1 2 3 \"what\"\n\
             error e 1 2 3 \"what\" \"do\" more\n\
             end",
        );
        match page {
            Page::Read { blocks, faults, .. } => {
                assert_eq!(
                    blocks,
                    vec![block("long", ["1", "0", "1", "1", "0"], vec![])]
                );
                assert_eq!(faults, vec![fault(["e", "1", "2", "3", "what", "do"])]);
            }
            Page::Refused { .. } => panic!("the page should read"),
        }
    }
}
