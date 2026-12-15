#![allow(dead_code)]

//! One job: where things are in a page, the Rust side of where-shared.rkt.
//!
//! A page is a file's blocks and faults. A block knows the lines and offsets
//! it spans, how deep it nests and what it declares; a fault knows the line it
//! sits on and what to do about it. From that this module answers the block at
//! an offset, the text of a block, a fault or the whole page, and the nearest
//! block that starts after, before or at an offset.
//!
//! Numbers stay the text the page wrote, as they do in document-shared.rs. A
//! comparison reads that text as the number it names: an integer, a fraction,
//! a decimal with an exponent, or a #x/#o/#b/#d prefix; a text that names no
//! number is 0, as number-of made it. Exact numbers compare exactly, and an
//! inexact one compares by value, as Racket's <=, < and > do.

use std::cmp::Ordering;

use serde_json::Value;

use crate::document_shared::{Block, Decl, Fault, Page};

// ---------------------------------------------------------------- numbers

/// A number the page wrote: an exact ratio, or an inexact float.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Number {
    Exact { num: i128, den: i128 },
    Inexact(f64),
}

impl Number {
    /// The zero number-of falls back to.
    fn zero() -> Self {
        Number::Exact { num: 0, den: 1 }
    }

    /// A ratio with its sign on the numerator and no common divisor.
    fn exact(num: i128, den: i128) -> Self {
        if den == 0 {
            return Number::Inexact(f64::NAN);
        }
        let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
        let divisor = gcd(num, den);
        Number::Exact {
            num: num / divisor,
            den: den / divisor,
        }
    }

    /// The number as a float, for comparing with an inexact one.
    fn approx(self) -> f64 {
        match self {
            Number::Exact { num, den } => num as f64 / den as f64,
            Number::Inexact(value) => value,
        }
    }

    /// How the two numbers order, or None when one is a NaN.
    fn compare(self, other: Number) -> Option<Ordering> {
        match (self, other) {
            (Number::Exact { num: a, den: b }, Number::Exact { num: c, den: d }) => {
                match (a.checked_mul(d), c.checked_mul(b)) {
                    (Some(left), Some(right)) => Some(left.cmp(&right)),
                    _ => (a as f64 / b as f64).partial_cmp(&(c as f64 / d as f64)),
                }
            }
            _ => self.approx().partial_cmp(&other.approx()),
        }
    }

    fn le(self, other: Number) -> bool {
        matches!(self.compare(other), Some(Ordering::Less | Ordering::Equal))
    }

    fn lt(self, other: Number) -> bool {
        matches!(self.compare(other), Some(Ordering::Less))
    }

    fn gt(self, other: Number) -> bool {
        matches!(self.compare(other), Some(Ordering::Greater))
    }

    fn same(self, other: Number) -> bool {
        matches!(self.compare(other), Some(Ordering::Equal))
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        let rest = a % b;
        a = b;
        b = rest;
    }
    if a == 0 {
        1
    } else {
        a
    }
}

/// The text as number-of read it: the number it names, else 0.
fn number_of(text: &str) -> Number {
    parse_number(text).unwrap_or_else(Number::zero)
}

fn parse_number(text: &str) -> Option<Number> {
    let (radix, rest) = radix_prefix(text);
    if let Some((numerator, denominator)) = rest.split_once('/') {
        let num = parse_integer(numerator, radix)?;
        let den = parse_integer(denominator, radix)?;
        if den == 0 {
            return None;
        }
        return Some(Number::exact(num, den));
    }
    if let Some(integer) = parse_integer(rest, radix) {
        return Some(Number::exact(integer, 1));
    }
    if radix != 10 {
        return None;
    }
    let (sign, body) = match rest.strip_prefix('-') {
        Some(body) => (-1.0, body),
        None => (1.0, rest.strip_prefix('+').unwrap_or(rest)),
    };
    if body == "inf.0" {
        return Some(Number::Inexact(sign * f64::INFINITY));
    }
    if body == "nan.0" {
        return Some(Number::Inexact(f64::NAN));
    }
    rest.parse::<f64>().ok().map(Number::Inexact)
}

/// A #x, #o, #b or #d prefix and the digits after it.
fn radix_prefix(text: &str) -> (u32, &str) {
    let mut radix = 10;
    let mut rest = text;
    while rest.len() >= 2 && rest.starts_with('#') {
        radix = match rest.as_bytes()[1] {
            b'x' => 16,
            b'o' => 8,
            b'b' => 2,
            b'd' => 10,
            _ => break,
        };
        rest = &rest[2..];
    }
    (radix, rest)
}

fn parse_integer(text: &str, radix: u32) -> Option<i128> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => (-1i128, digits),
        None => (1i128, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty() {
        return None;
    }
    let mut value: i128 = 0;
    for character in digits.chars() {
        let digit = character.to_digit(radix)? as i128;
        value = value.checked_mul(radix as i128)?.checked_add(digit)?;
    }
    Some(sign * value)
}

// ------------------------------------------------------------------ page

fn page_blocks(page: &Page) -> &[Block] {
    match page {
        Page::Read { blocks, .. } => blocks,
        Page::Refused { .. } => &[],
    }
}

fn page_faults(page: &Page) -> &[Fault] {
    match page {
        Page::Read { faults, .. } => faults,
        Page::Refused { .. } => &[],
    }
}

fn page_file(page: &Page) -> &str {
    match page {
        Page::Read { file, .. } => file,
        Page::Refused { .. } => "",
    }
}

fn start_of(block: &Block) -> Number {
    number_of(&block.start)
}

fn end_of(block: &Block) -> Number {
    number_of(&block.end)
}

fn depth_of(block: &Block) -> Number {
    number_of(&block.depth)
}

// ------------------------------------------------------------- choosing

/// The index of the first block that `keep` holds, or of the one `better`
/// prefers over it; a tie keeps the earlier block, as foldl did.
fn pick_best(
    blocks: &[Block],
    keep: impl Fn(&Block) -> bool,
    better: impl Fn(&Block, &Block) -> bool,
) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (index, block) in blocks.iter().enumerate() {
        if !keep(block) {
            continue;
        }
        match best {
            None => best = Some(index),
            Some(current) => {
                if better(block, &blocks[current]) {
                    best = Some(index);
                }
            }
        }
    }
    best
}

/// block-at: the deepest block that holds the offset, or None.
pub fn block_at<'a>(page: &'a Page, offset: &str) -> Option<&'a Block> {
    block_at_index(page, offset).map(|index| &page_blocks(page)[index])
}

pub fn block_at_index(page: &Page, offset: &str) -> Option<usize> {
    let offset = number_of(offset);
    pick_best(
        page_blocks(page),
        |block| start_of(block).le(offset) && offset.lt(end_of(block)),
        |block, best| depth_of(block).gt(depth_of(best)),
    )
}

/// block-start-after: the nearest block that starts after the offset.
pub fn block_start_after<'a>(page: &'a Page, offset: &str) -> Option<&'a Block> {
    block_start_after_index(page, offset).map(|index| &page_blocks(page)[index])
}

pub fn block_start_after_index(page: &Page, offset: &str) -> Option<usize> {
    let offset = number_of(offset);
    pick_best(
        page_blocks(page),
        |block| start_of(block).gt(offset),
        |block, best| start_of(block).lt(start_of(best)),
    )
}

/// block-start-before: the nearest block that starts before the offset.
pub fn block_start_before<'a>(page: &'a Page, offset: &str) -> Option<&'a Block> {
    block_start_before_index(page, offset).map(|index| &page_blocks(page)[index])
}

pub fn block_start_before_index(page: &Page, offset: &str) -> Option<usize> {
    let offset = number_of(offset);
    pick_best(
        page_blocks(page),
        |block| start_of(block).lt(offset),
        |block, best| start_of(block).gt(start_of(best)),
    )
}

/// block-closing: the last block that started at or before the offset.
pub fn block_closing<'a>(page: &'a Page, offset: &str) -> Option<&'a Block> {
    block_closing_index(page, offset).map(|index| &page_blocks(page)[index])
}

pub fn block_closing_index(page: &Page, offset: &str) -> Option<usize> {
    let offset = number_of(offset);
    pick_best(
        page_blocks(page),
        |block| start_of(block).le(offset),
        |block, best| start_of(block).gt(start_of(best)),
    )
}

// ------------------------------------------------------------------ text

fn decls_text(block: &Block) -> String {
    block
        .decls
        .iter()
        .map(|decl| format!("{}: {}", decl.keyword, decl.value))
        .collect::<Vec<String>>()
        .join(", ")
}

/// The spaces two per level of depth; a depth that is no count gives none.
fn indent_of(block: &Block) -> String {
    let levels = match number_of(&block.depth) {
        Number::Exact { num, den } if den == 1 && num >= 0 => num as usize,
        _ => 0,
    };
    " ".repeat(levels.saturating_mul(2))
}

/// block-line: one block as the line the page view shows.
pub fn block_line(block: &Block) -> String {
    let decls = decls_text(block);
    let suffix = if decls.is_empty() {
        String::new()
    } else {
        format!("  [{}]", decls)
    };
    format!(
        "{}{}  lines {}-{}{}",
        indent_of(block),
        block.name,
        block.start_line,
        block.end_line,
        suffix
    )
}

/// blocks-text: the page header and a line for each block.
pub fn blocks_text(page: &Page) -> String {
    let blocks = page_blocks(page);
    let mut lines = vec![format!(
        "the page: {}  blocks: {}  faults: {}",
        page_file(page),
        blocks.len(),
        page_faults(page).len()
    )];
    for block in blocks {
        lines.push(block_line(block));
    }
    lines.join("\n")
}

/// fault-as-text: one fault as the line the page view shows.
pub fn fault_as_text(fault: &Fault) -> String {
    let opener = if number_of(&fault.opener_line).same(Number::zero()) {
        String::new()
    } else {
        format!(" (the block opens at line {})", fault.opener_line)
    };
    format!(
        "line {}: {} — {}{}",
        fault.line, fault.what, fault.what_to_do, opener
    )
}

/// faults-text: the fault count, or that the page is clean.
pub fn faults_text(page: &Page) -> String {
    let faults = page_faults(page);
    let blocks = page_blocks(page);
    if faults.is_empty() {
        return format!("the page is clean: {} blocks, no faults", blocks.len());
    }
    let mut lines = vec![format!(
        "faults: {} of {} blocks",
        faults.len(),
        blocks.len()
    )];
    for fault in faults {
        lines.push(fault_as_text(fault));
    }
    lines.join("\n")
}

// ------------------------------------------------------------------ json

fn rows_of<'a>(value: &'a Value, name: &str) -> &'a [Value] {
    value
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn row_text(row: &[Value], index: usize) -> String {
    match row.get(index) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn decl_from_row(row: &Value) -> Option<Decl> {
    let row = row.as_array()?;
    Some(Decl {
        keyword: row_text(row, 0),
        value: row_text(row, 1),
        line: row_text(row, 2),
    })
}

fn block_from_row(row: &Value) -> Option<Block> {
    let row = row.as_array()?;
    let decls = row
        .get(6)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(decl_from_row).collect())
        .unwrap_or_default();
    Some(Block {
        name: row_text(row, 0),
        start_line: row_text(row, 1),
        start: row_text(row, 2),
        end_line: row_text(row, 3),
        end: row_text(row, 4),
        depth: row_text(row, 5),
        decls,
    })
}

fn fault_from_row(row: &Value) -> Option<Fault> {
    let row = row.as_array()?;
    Some(Fault {
        kind: row_text(row, 0),
        line: row_text(row, 1),
        offset: row_text(row, 2),
        opener_line: row_text(row, 3),
        what: row_text(row, 4),
        what_to_do: row_text(row, 5),
    })
}

fn empty_block() -> Block {
    Block {
        name: String::new(),
        start_line: String::new(),
        start: String::new(),
        end_line: String::new(),
        end: String::new(),
        depth: String::new(),
        decls: Vec::new(),
    }
}

fn empty_fault() -> Fault {
    Fault {
        kind: String::new(),
        line: String::new(),
        offset: String::new(),
        opener_line: String::new(),
        what: String::new(),
        what_to_do: String::new(),
    }
}

/// A page from the JSON the shim sends: the same rows document.rs answers.
pub fn page_from_json(text: &str) -> Page {
    let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    Page::Read {
        file: value
            .get("file")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        version: value.get("version").and_then(Value::as_u64).unwrap_or(1) as u32,
        blocks: rows_of(&value, "blocks")
            .iter()
            .filter_map(block_from_row)
            .collect(),
        faults: rows_of(&value, "faults")
            .iter()
            .filter_map(fault_from_row)
            .collect(),
    }
}

/// One block from its row, or an empty block when the row is not one.
pub fn block_from_json(text: &str) -> Block {
    serde_json::from_str::<Value>(text)
        .ok()
        .as_ref()
        .and_then(block_from_row)
        .unwrap_or_else(empty_block)
}

/// One fault from its row, or an empty fault when the row is not one.
pub fn fault_from_json(text: &str) -> Fault {
    serde_json::from_str::<Value>(text)
        .ok()
        .as_ref()
        .and_then(fault_from_row)
        .unwrap_or_else(empty_fault)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn decl(keyword: &str, value: &str, line: &str) -> Decl {
        Decl {
            keyword: keyword.to_string(),
            value: value.to_string(),
            line: line.to_string(),
        }
    }

    fn block(name: &str, numbers: [&str; 5], decls: Vec<Decl>) -> Block {
        Block {
            name: name.to_string(),
            start_line: numbers[0].to_string(),
            start: numbers[1].to_string(),
            end_line: numbers[2].to_string(),
            end: numbers[3].to_string(),
            depth: numbers[4].to_string(),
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

    fn page(blocks: Vec<Block>, faults: Vec<Fault>) -> Page {
        Page::Read {
            file: "a.run".to_string(),
            version: 1,
            blocks,
            faults,
        }
    }

    #[test]
    fn the_block_at_an_offset_is_the_one_that_holds_it() {
        let page = page(
            vec![
                block("outer", ["1", "0", "10", "40", "0"], vec![]),
                block("inner", ["5", "12", "8", "30", "1"], vec![]),
            ],
            vec![],
        );
        assert_eq!(block_at(&page, "12").map(|b| b.name.as_str()), Some("inner"));
        assert_eq!(block_at(&page, "5").map(|b| b.name.as_str()), Some("outer"));
        assert_eq!(block_at(&page, "0").map(|b| b.name.as_str()), Some("outer"));
        assert_eq!(block_at(&page, "40"), None);
        assert_eq!(block_at(&page, "41"), None);
        assert_eq!(block_at_index(&page, "12"), Some(1));
        assert_eq!(block_at_index(&page, "40"), None);
    }

    #[test]
    fn the_deepest_block_wins_and_a_tie_keeps_the_first() {
        let page = page(
            vec![
                block("first", ["1", "0", "9", "20", "1"], vec![]),
                block("second", ["2", "1", "8", "19", "1"], vec![]),
                block("deep", ["3", "2", "7", "18", "2"], vec![]),
            ],
            vec![],
        );
        assert_eq!(block_at(&page, "3").map(|b| b.name.as_str()), Some("deep"));
        assert_eq!(block_at(&page, "1").map(|b| b.name.as_str()), Some("first"));
    }

    #[test]
    fn a_block_line_says_where_the_block_is() {
        let title = block(
            "title",
            ["1", "0", "3", "20", "1"],
            vec![decl("kind", "x", "2"), decl("other", "y", "4")],
        );
        assert_eq!(block_line(&title), "  title  lines 1-3  [kind: x, other: y]");
        let plain = block("para", ["2", "5", "3", "15", "0"], vec![]);
        assert_eq!(block_line(&plain), "para  lines 2-3");
    }

    #[test]
    fn the_page_text_has_a_header_and_a_line_for_each_block() {
        let page = page(
            vec![
                block("a", ["1", "0", "1", "5", "0"], vec![]),
                block("b", ["2", "6", "2", "9", "1"], vec![]),
            ],
            vec![],
        );
        assert_eq!(
            blocks_text(&page),
            "the page: a.run  blocks: 2  faults: 0\na  lines 1-1\n  b  lines 2-2"
        );
    }

    #[test]
    fn a_fault_says_what_it_is_and_where_to_look() {
        assert_eq!(
            fault_as_text(&fault(["e", "2", "5", "0", "block", "close it"])),
            "line 2: block — close it"
        );
        assert_eq!(
            fault_as_text(&fault(["e", "2", "5", "4", "block", "close it"])),
            "line 2: block — close it (the block opens at line 4)"
        );
    }

    #[test]
    fn a_page_with_no_faults_says_it_is_clean() {
        let clean = page(vec![block("a", ["1", "0", "1", "5", "0"], vec![])], vec![]);
        assert_eq!(faults_text(&clean), "the page is clean: 1 blocks, no faults");
        let broken = page(
            vec![block("a", ["1", "0", "1", "5", "0"], vec![])],
            vec![fault(["e", "2", "5", "0", "block", "close it"])],
        );
        assert_eq!(
            faults_text(&broken),
            "faults: 1 of 1 blocks\nline 2: block — close it"
        );
    }

    #[test]
    fn the_nearest_start_after_and_before() {
        let page = page(
            vec![
                block("one", ["1", "1", "1", "2", "0"], vec![]),
                block("five", ["5", "5", "5", "6", "0"], vec![]),
                block("nine", ["9", "9", "9", "10", "0"], vec![]),
            ],
            vec![],
        );
        assert_eq!(
            block_start_after(&page, "3").map(|b| b.name.as_str()),
            Some("five")
        );
        assert_eq!(
            block_start_after(&page, "0").map(|b| b.name.as_str()),
            Some("one")
        );
        assert_eq!(block_start_after(&page, "9"), None);
        assert_eq!(
            block_start_before(&page, "5").map(|b| b.name.as_str()),
            Some("one")
        );
        assert_eq!(
            block_start_before(&page, "10").map(|b| b.name.as_str()),
            Some("nine")
        );
        assert_eq!(block_start_before(&page, "1"), None);
    }

    #[test]
    fn a_tie_between_starts_keeps_the_first_block() {
        let page = page(
            vec![
                block("first", ["1", "5", "1", "6", "0"], vec![]),
                block("second", ["2", "5", "2", "7", "0"], vec![]),
            ],
            vec![],
        );
        assert_eq!(
            block_start_after(&page, "0").map(|b| b.name.as_str()),
            Some("first")
        );
        assert_eq!(
            block_start_before(&page, "9").map(|b| b.name.as_str()),
            Some("first")
        );
        assert_eq!(
            block_closing(&page, "9").map(|b| b.name.as_str()),
            Some("first")
        );
    }

    #[test]
    fn the_closing_block_is_the_last_one_started() {
        let page = page(
            vec![
                block("a", ["1", "2", "1", "4", "0"], vec![]),
                block("b", ["2", "6", "2", "8", "0"], vec![]),
            ],
            vec![],
        );
        assert_eq!(block_closing(&page, "1"), None);
        assert_eq!(block_closing(&page, "2").map(|b| b.name.as_str()), Some("a"));
        assert_eq!(block_closing(&page, "5").map(|b| b.name.as_str()), Some("a"));
        assert_eq!(block_closing(&page, "6").map(|b| b.name.as_str()), Some("b"));
        assert_eq!(
            block_closing(&page, "100").map(|b| b.name.as_str()),
            Some("b")
        );
    }

    #[test]
    fn a_number_is_read_the_way_number_of_read_it() {
        assert_eq!(number_of("3"), Number::exact(3, 1));
        assert_eq!(number_of("3/4"), Number::exact(3, 4));
        assert_eq!(number_of("-6/4"), Number::exact(-3, 2));
        assert_eq!(number_of("#x10"), Number::exact(16, 1));
        assert_eq!(number_of("#b101"), Number::exact(5, 1));
        assert_eq!(number_of("1.5"), Number::Inexact(1.5));
        assert_eq!(number_of("1e3"), Number::Inexact(1000.0));
        assert_eq!(number_of(""), Number::zero());
        assert_eq!(number_of("not a number"), Number::zero());
        assert!(number_of("1").lt(number_of("2")));
        assert!(number_of("2").le(number_of("2.0")));
        assert!(number_of("1/3").gt(number_of("0.33")));
        // Exact numbers compare exactly, so a big fraction is not rounded.
        assert!(number_of("333333333333333333/1000000000000000000").lt(number_of("1/3")));
        assert!(!number_of("+nan.0").le(number_of("0")));
        assert!(!number_of("+nan.0").same(number_of("+nan.0")));
    }

    #[test]
    fn a_page_comes_back_from_the_json_the_shim_sends() {
        let text = json!({
            "kind": "page",
            "file": "a.run",
            "version": 1,
            "blocks": [["title", "1", "0", "3", "20", "0", [["kind", "x", "2"]]]],
            "faults": [["e", "1", "2", "3", "what", "do"]],
        })
        .to_string();
        let read = page_from_json(&text);
        assert_eq!(page_file(&read), "a.run");
        assert_eq!(
            page_blocks(&read),
            [block("title", ["1", "0", "3", "20", "0"], vec![decl("kind", "x", "2")])].as_slice()
        );
        assert_eq!(
            page_faults(&read),
            [fault(["e", "1", "2", "3", "what", "do"])].as_slice()
        );
    }

    #[test]
    fn a_block_or_fault_comes_back_from_its_row() {
        let row = json!(["b", "1", "2", "3", "4", "5", [["k", "v", "6"]]]).to_string();
        assert_eq!(
            block_from_json(&row),
            block("b", ["1", "2", "3", "4", "5"], vec![decl("k", "v", "6")])
        );
        assert_eq!(block_from_json("not json").name, "");
        assert_eq!(
            fault_from_json(&json!(["e", "1", "2", "3", "what", "do"]).to_string()),
            fault(["e", "1", "2", "3", "what", "do"])
        );
        assert_eq!(fault_from_json("[]").kind, "");
    }
}
