//! In-buffer search and replace.
//!
//! Behaviour ported from helix-core's `search.rs`/`movement.rs` and from
//! Neovim's `search.c` and `ex_cmds.c` (`do_sub`, `ex_global`). The tree has no
//! regex crate, so the Vim magic-mode pattern language is compiled here into a
//! small backtracking matcher with captures: literals, `.`, character classes,
//! `^`/`$`, `\<`/`\>`, `\(...\)`, `\|`, `*`, `\+`, `\?` and `\{n,m}`.
//!
//! Positions are byte offsets on UTF-8 char boundaries, so a match is always a
//! valid `&str` slice. The state of a search is a plain value: the hot path is
//! one request per call, so `/`, `n`, `N`, `*`, `:s` and `:g` pass the pattern
//! and position in and get the result back. Incremental search is the same
//! call with a shorter pattern: the caller asks on every keystroke and jumps
//! to the answer.
//!
//! Alternation is ordered and tries its branches in turn, but a branch that
//! matches locally is not retried when a later part of the pattern fails;
//! write the more specific branch first (`\(abc\|ab\)`, not `\(ab\|abc\)`).
//!
//! The operations are reached through [`run`], with the actions `find`,
//! `next`, `prev`, `word`, `substitute` and `global`.

use std::slice;

/// How many matcher steps one search may take before giving up.
///
/// A backtracking matcher can blow up on a pathological pattern; the budget
/// turns that into "no match" instead of a hang.
const MATCH_BUDGET: usize = 200_000;

// ---------------------------------------------------------------------------
// Positions
// ---------------------------------------------------------------------------

/// Which way a search walks from its starting position.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    /// Toward the end of the buffer.
    #[default]
    Forward,
    /// Toward the start of the buffer.
    Backward,
}

impl Direction {
    /// The direction named by a request field.
    pub fn of(name: &str) -> Self {
        match name {
            "backward" | "back" | "reverse" | "prev" => Direction::Backward,
            _ => Direction::Forward,
        }
    }

    /// The other direction, used by `N`.
    pub fn flipped(self) -> Self {
        match self {
            Direction::Forward => Direction::Backward,
            Direction::Backward => Direction::Forward,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Direction::Forward => "forward",
            Direction::Backward => "backward",
        }
    }
}

/// A half-open byte range in the buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Match {
    pub start: usize,
    pub end: usize,
}

impl Match {
    pub fn len(self) -> usize {
        self.end - self.start
    }

    pub fn is_empty(self) -> bool {
        self.start == self.end
    }
}

/// One match and its capture groups: `groups[i]` is group `i + 1`.
#[derive(Clone, Debug, Default)]
pub struct Captures {
    pub whole: Match,
    pub groups: Vec<Option<Match>>,
}

/// The nearest char boundary at or before `offset`.
fn floor_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// The next char and the offset after it.
fn next_char(text: &str, at: usize) -> Option<(char, usize)> {
    let rest = text.get(at..)?;
    let ch = rest.chars().next()?;
    Some((ch, at + ch.len_utf8()))
}

/// The char before `at`.
fn prev_char(text: &str, at: usize) -> Option<char> {
    text.get(..at)?.chars().next_back()
}

/// The offset after the char at `at`, or the end.
fn next_offset(text: &str, at: usize) -> usize {
    next_char(text, at)
        .map(|(_, next)| next)
        .unwrap_or(text.len())
}

/// The 1-based line of a byte offset.
pub fn line_of_offset(text: &str, offset: usize) -> usize {
    let offset = floor_boundary(text, offset);
    1 + text[..offset].matches('\n').count()
}

/// The 1-based char column of a byte offset within its line.
pub fn column_of_offset(text: &str, offset: usize) -> usize {
    let offset = floor_boundary(text, offset);
    let line_start = text[..offset]
        .rfind('\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    1 + text[line_start..offset].chars().count()
}

/// A keyword character, as `\w`, `*` and `\<`/`\>` see it.
fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Whether two chars are the same, folding case when asked.
fn chars_equal(a: char, b: char, ignore_case: bool) -> bool {
    if a == b {
        return true;
    }
    if !ignore_case {
        return false;
    }
    a.to_lowercase().eq(b.to_lowercase())
}

// ---------------------------------------------------------------------------
// The pattern
// ---------------------------------------------------------------------------

/// One item of a character class.
#[derive(Clone, Debug)]
enum ClassItem {
    Char(char),
    Range(char, char),
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
    Posix(String),
}

impl ClassItem {
    fn matches(&self, ch: char, ignore_case: bool) -> bool {
        match self {
            ClassItem::Char(wanted) => chars_equal(ch, *wanted, ignore_case),
            ClassItem::Range(low, high) => {
                let inside = |c: char| *low <= c && c <= *high;
                if inside(ch) {
                    true
                } else if ignore_case {
                    ch.to_lowercase().any(inside) || ch.to_uppercase().any(inside)
                } else {
                    false
                }
            }
            ClassItem::Digit => ch.is_ascii_digit(),
            ClassItem::NotDigit => !ch.is_ascii_digit(),
            ClassItem::Word => is_word(ch),
            ClassItem::NotWord => !is_word(ch),
            ClassItem::Space => ch.is_whitespace(),
            ClassItem::NotSpace => !ch.is_whitespace(),
            ClassItem::Posix(name) => posix_matches(name, ch),
        }
    }
}

/// Whether `ch` belongs to the POSIX class `name`.
fn posix_matches(name: &str, ch: char) -> bool {
    match name {
        "alpha" => ch.is_alphabetic(),
        "digit" => ch.is_ascii_digit(),
        "alnum" => ch.is_alphanumeric(),
        "space" => ch.is_whitespace(),
        "lower" => ch.is_lowercase(),
        "upper" => ch.is_uppercase(),
        "word" => is_word(ch),
        "punct" => ch.is_ascii_punctuation(),
        "blank" => ch == ' ' || ch == '\t',
        "cntrl" => ch.is_control(),
        "xdigit" => ch.is_ascii_hexdigit(),
        _ => false,
    }
}

/// The POSIX classes the parser knows.
const POSIX_NAMES: [&str; 11] = [
    "alpha", "digit", "alnum", "space", "lower", "upper", "word", "punct", "blank", "cntrl",
    "xdigit",
];

/// A bracket expression: `[...]` or `[^...]`.
#[derive(Clone, Debug)]
struct CharClass {
    negated: bool,
    items: Vec<ClassItem>,
}

impl CharClass {
    fn matches(&self, ch: char, ignore_case: bool) -> bool {
        let hit = self.items.iter().any(|item| item.matches(ch, ignore_case));
        hit != self.negated
    }
}

/// The compiled pattern tree.
#[derive(Clone, Debug)]
enum Expr {
    /// The empty pattern.
    Empty,
    Literal(char),
    /// `.`: any char but a newline.
    Any,
    Class(CharClass),
    /// `^`: the start of the buffer or of a line.
    Start,
    /// `$`: the end of the buffer or of a line.
    End,
    /// `\<`: the start of a keyword.
    WordStart,
    /// `\>`: the end of a keyword.
    WordEnd,
    /// `\(...\)`: a capture group, numbered from one.
    Group(Box<Expr>, usize),
    Concat(Vec<Expr>),
    Alt(Vec<Expr>),
    Repeat {
        expr: Box<Expr>,
        min: usize,
        max: Option<usize>,
    },
}

/// A compiled pattern, ready to match.
#[derive(Clone, Debug)]
pub struct Pattern {
    source: String,
    expr: Expr,
    ignore_case: bool,
    groups: usize,
}

impl Pattern {
    /// Compiles a Vim magic-mode pattern.
    pub fn compile(source: &str, ignore_case: bool) -> Result<Self, String> {
        let mut parser = Parser::new(source);
        let expr = parser.parse_alt()?;
        if !parser.done() {
            let what = match (parser.peek(), parser.peek_at(1)) {
                (Some('\\'), Some(')')) => "unmatched \\)".to_string(),
                (Some('\\'), Some('|')) => "unmatched \\|".to_string(),
                _ => format!("unexpected text at character {}", parser.at + 1),
            };
            return Err(what);
        }
        Ok(Pattern {
            source: source.to_string(),
            expr,
            ignore_case,
            groups: parser.groups,
        })
    }

    /// The pattern as it was written.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether matching folds case.
    pub fn ignore_case(&self) -> bool {
        self.ignore_case
    }

    /// How many capture groups the pattern has.
    pub fn group_count(&self) -> usize {
        self.groups
    }

    /// The first match at or after `from`.
    pub fn find_at(&self, text: &str, from: usize) -> Option<Captures> {
        let from = floor_boundary(text, from);
        for start in boundaries_from(text, from) {
            let caps: Vec<Option<Match>> = Vec::new();
            let mut budget = MATCH_BUDGET;
            if let Some((end, groups)) =
                self.match_expr(&self.expr, text, start, &caps, &mut budget)
            {
                return Some(Captures {
                    whole: Match { start, end },
                    groups,
                });
            }
        }
        None
    }

    /// The last match that starts before `from`.
    pub fn find_back_at(&self, text: &str, from: usize) -> Option<Captures> {
        let mut last = None;
        let mut at = 0usize;
        loop {
            let Some(found) = self.find_at(text, at) else {
                break;
            };
            if found.whole.start >= from {
                break;
            }
            let next = match_step(text, &found);
            last = Some(found);
            if next <= at {
                break;
            }
            at = next;
        }
        last
    }

    /// The last match in the whole buffer.
    pub fn last_match(&self, text: &str) -> Option<Captures> {
        self.find_back_at(text, text.len() + 1)
    }

    /// Whether the pattern matches anywhere.
    pub fn matches(&self, text: &str) -> bool {
        self.find_at(text, 0).is_some()
    }

    fn match_expr(
        &self,
        expr: &Expr,
        text: &str,
        at: usize,
        caps: &[Option<Match>],
        budget: &mut usize,
    ) -> Option<(usize, Vec<Option<Match>>)> {
        if *budget == 0 {
            return None;
        }
        *budget -= 1;
        match expr {
            Expr::Empty => Some((at, caps.to_vec())),
            Expr::Literal(wanted) => {
                let (ch, next) = next_char(text, at)?;
                chars_equal(ch, *wanted, self.ignore_case).then(|| (next, caps.to_vec()))
            }
            Expr::Any => {
                let (ch, next) = next_char(text, at)?;
                (ch != '\n').then(|| (next, caps.to_vec()))
            }
            Expr::Class(class) => {
                let (ch, next) = next_char(text, at)?;
                class
                    .matches(ch, self.ignore_case)
                    .then(|| (next, caps.to_vec()))
            }
            Expr::Start => {
                let at_start = at == 0 || text[..at].ends_with('\n');
                at_start.then(|| (at, caps.to_vec()))
            }
            Expr::End => {
                let at_end = at == text.len() || text[at..].starts_with('\n');
                at_end.then(|| (at, caps.to_vec()))
            }
            Expr::WordStart => {
                let before = prev_char(text, at);
                let after = next_char(text, at).map(|(ch, _)| ch);
                let hit = after.is_some_and(is_word) && !before.is_some_and(is_word);
                hit.then(|| (at, caps.to_vec()))
            }
            Expr::WordEnd => {
                let before = prev_char(text, at);
                let after = next_char(text, at).map(|(ch, _)| ch);
                let hit = before.is_some_and(is_word) && !after.is_some_and(is_word);
                hit.then(|| (at, caps.to_vec()))
            }
            Expr::Group(inner, index) => {
                let (end, mut next_caps) = self.match_expr(inner, text, at, caps, budget)?;
                if next_caps.len() < *index {
                    next_caps.resize(*index, None);
                }
                next_caps[index - 1] = Some(Match { start: at, end });
                Some((end, next_caps))
            }
            Expr::Concat(items) => self.match_seq(items, text, at, caps, budget),
            Expr::Alt(branches) => branches
                .iter()
                .find_map(|branch| self.match_expr(branch, text, at, caps, budget)),
            Expr::Repeat { .. } => self.match_seq(slice::from_ref(expr), text, at, caps, budget),
        }
    }

    fn match_seq(
        &self,
        items: &[Expr],
        text: &str,
        at: usize,
        caps: &[Option<Match>],
        budget: &mut usize,
    ) -> Option<(usize, Vec<Option<Match>>)> {
        let Some((first, rest)) = items.split_first() else {
            return Some((at, caps.to_vec()));
        };
        match first {
            Expr::Repeat { expr, min, max } => {
                // Collect the positions of 0, 1, ... repetitions, then try the
                // longest first: greedy, with backtracking into `rest`.
                let mut states: Vec<(usize, usize, Vec<Option<Match>>)> =
                    vec![(0, at, caps.to_vec())];
                let mut current = (at, caps.to_vec());
                let mut count = 0usize;
                while max.map_or(true, |max| count < max) {
                    let Some((end, next_caps)) =
                        self.match_expr(expr, text, current.0, &current.1, budget)
                    else {
                        break;
                    };
                    if end == current.0 {
                        // An empty repetition would never end: count it once.
                        if count < *min {
                            count = *min;
                            states.push((count, end, next_caps));
                        }
                        break;
                    }
                    count += 1;
                    current = (end, next_caps);
                    states.push((count, current.0, current.1.clone()));
                }
                for (reps, end, state_caps) in states.into_iter().rev() {
                    if reps < *min {
                        break;
                    }
                    if let Some(done) = self.match_seq(rest, text, end, &state_caps, budget) {
                        return Some(done);
                    }
                }
                None
            }
            _ => {
                let (end, next_caps) = self.match_expr(first, text, at, caps, budget)?;
                self.match_seq(rest, text, end, &next_caps, budget)
            }
        }
    }
}

/// Where to look after a match, so the next search does not find it again.
fn match_step(text: &str, found: &Captures) -> usize {
    if found.whole.end > found.whole.start {
        found.whole.end
    } else {
        next_offset(text, found.whole.end)
    }
}

/// Every char boundary from `from` to the end of the text, once each.
fn boundaries_from(text: &str, from: usize) -> Vec<usize> {
    let from = floor_boundary(text, from);
    let mut out = vec![from];
    for (index, _) in text[from..].char_indices().skip(1) {
        out.push(from + index);
    }
    if out.last() != Some(&text.len()) {
        out.push(text.len());
    }
    out
}

/// Whether a pattern has no uppercase letters, so matching may ignore case.
pub fn smart_case(pattern: &str) -> bool {
    let mut escaped = false;
    for ch in pattern.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch.is_uppercase() {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// The parser
// ---------------------------------------------------------------------------

struct Parser {
    chars: Vec<char>,
    at: usize,
    groups: usize,
}

impl Parser {
    fn new(source: &str) -> Self {
        Parser {
            chars: source.chars().collect(),
            at: 0,
            groups: 0,
        }
    }

    fn done(&self) -> bool {
        self.at >= self.chars.len()
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek();
        if ch.is_some() {
            self.at += 1;
        }
        ch
    }

    fn eat(&mut self, wanted: char) -> bool {
        if self.peek() == Some(wanted) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    /// `branch \| branch ...`
    fn parse_alt(&mut self) -> Result<Expr, String> {
        let mut branches = vec![self.parse_concat()?];
        while self.peek() == Some('\\') && self.peek_at(1) == Some('|') {
            self.at += 2;
            branches.push(self.parse_concat()?);
        }
        Ok(if branches.len() == 1 {
            branches.pop().expect("one branch")
        } else {
            Expr::Alt(branches)
        })
    }

    /// A run of atoms up to the end, a `\|` or a `\)`.
    fn parse_concat(&mut self) -> Result<Expr, String> {
        let mut items = Vec::new();
        loop {
            match self.peek() {
                None => break,
                Some('\\') if matches!(self.peek_at(1), Some('|') | Some(')')) => break,
                Some(_) => items.push(self.parse_atom()?),
            }
        }
        Ok(match items.len() {
            0 => Expr::Empty,
            1 => items.pop().expect("one item"),
            _ => Expr::Concat(items),
        })
    }

    /// One atom and the repetition suffixes after it.
    fn parse_atom(&mut self) -> Result<Expr, String> {
        let base = self.parse_base()?;
        self.parse_postfix(base)
    }

    fn parse_base(&mut self) -> Result<Expr, String> {
        let ch = self
            .next()
            .ok_or_else(|| "the pattern ends where an atom was expected".to_string())?;
        match ch {
            '.' => Ok(Expr::Any),
            '^' => Ok(Expr::Start),
            '$' => Ok(Expr::End),
            '[' => self.parse_class(),
            '*' => Err("nothing to repeat before *".to_string()),
            '\\' => self.parse_escape(),
            other => Ok(Expr::Literal(other)),
        }
    }

    /// `*`, `\+`, `\?` and `\{n,m}` after an atom.
    fn parse_postfix(&mut self, mut expr: Expr) -> Result<Expr, String> {
        loop {
            let (min, max) = match (self.peek(), self.peek_at(1)) {
                (Some('*'), _) => {
                    self.at += 1;
                    (0, None)
                }
                (Some('\\'), Some('+')) => {
                    self.at += 2;
                    (1, None)
                }
                (Some('\\'), Some('?')) => {
                    self.at += 2;
                    (0, Some(1))
                }
                (Some('\\'), Some('{')) => {
                    self.at += 2;
                    self.parse_braces()?
                }
                _ => break,
            };
            expr = Expr::Repeat {
                expr: Box::new(expr),
                min,
                max,
            };
        }
        Ok(expr)
    }

    /// The inside of `\{n,m}`; the leading `\{` is already consumed.
    fn parse_braces(&mut self) -> Result<(usize, Option<usize>), String> {
        let mut low = String::new();
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() {
                low.push(ch);
                self.at += 1;
            } else {
                break;
            }
        }
        let mut high = None;
        if self.eat(',') {
            let mut digits = String::new();
            while let Some(ch) = self.peek() {
                if ch.is_ascii_digit() {
                    digits.push(ch);
                    self.at += 1;
                } else {
                    break;
                }
            }
            if !digits.is_empty() {
                high = Some(
                    digits
                        .parse::<usize>()
                        .map_err(|_| format!("too many repetitions: {digits}"))?,
                );
            }
        } else if !low.is_empty() {
            high = Some(
                low.parse::<usize>()
                    .map_err(|_| format!("too many repetitions: {low}"))?,
            );
        }
        if !(self.eat('\\') && self.eat('}')) {
            return Err("unclosed repetition: \\{ needs \\}".to_string());
        }
        let min = if low.is_empty() {
            0
        } else {
            low.parse::<usize>()
                .map_err(|_| format!("too many repetitions: {low}"))?
        };
        if let Some(max) = high {
            if max < min {
                return Err(format!(
                    "repetition range ends before it starts: {min},{max}"
                ));
            }
        }
        Ok((min, high))
    }

    /// One escape: a class, an anchor, a group, or a literal.
    fn parse_escape(&mut self) -> Result<Expr, String> {
        let ch = self
            .next()
            .ok_or_else(|| "a backslash ends the pattern".to_string())?;
        match ch {
            '(' => {
                self.groups += 1;
                let index = self.groups;
                let inner = self.parse_alt()?;
                if !(self.eat('\\') && self.eat(')')) {
                    return Err("unclosed group: \\( needs \\)".to_string());
                }
                Ok(Expr::Group(Box::new(inner), index))
            }
            ')' => Err("unmatched \\)".to_string()),
            '|' => Err("unmatched \\|".to_string()),
            'd' => Ok(Expr::Class(class_of(&[ClassItem::Digit]))),
            'D' => Ok(Expr::Class(class_of(&[ClassItem::NotDigit]))),
            'w' => Ok(Expr::Class(class_of(&[ClassItem::Word]))),
            'W' => Ok(Expr::Class(class_of(&[ClassItem::NotWord]))),
            's' => Ok(Expr::Class(class_of(&[ClassItem::Space]))),
            'S' => Ok(Expr::Class(class_of(&[ClassItem::NotSpace]))),
            '<' => Ok(Expr::WordStart),
            '>' => Ok(Expr::WordEnd),
            'n' => Ok(Expr::Literal('\n')),
            't' => Ok(Expr::Literal('\t')),
            'r' => Ok(Expr::Literal('\r')),
            other => Ok(Expr::Literal(other)),
        }
    }

    /// A bracket expression; the opening `[` is already consumed.
    fn parse_class(&mut self) -> Result<Expr, String> {
        let mut class = CharClass {
            negated: self.eat('^'),
            items: Vec::new(),
        };
        let mut first = true;
        loop {
            let ch = self
                .next()
                .ok_or_else(|| "unclosed character class: [ needs ]".to_string())?;
            if ch == ']' && !first {
                break;
            }
            first = false;

            // A POSIX class: [:alpha:].
            if ch == '[' && self.peek() == Some(':') {
                self.at += 1;
                let mut name = String::new();
                loop {
                    match self.next() {
                        Some(':') if self.peek() == Some(']') => {
                            self.at += 1;
                            break;
                        }
                        Some(part) => name.push(part),
                        None => {
                            return Err(format!("unclosed POSIX class: [:{name}"));
                        }
                    }
                }
                if !POSIX_NAMES.contains(&name.as_str()) {
                    return Err(format!("unknown POSIX class: [:{name}:]"));
                }
                class.items.push(ClassItem::Posix(name));
                continue;
            }

            let start = if ch == '\\' {
                let escaped = self
                    .next()
                    .ok_or_else(|| "a backslash ends the character class".to_string())?;
                match escaped {
                    'd' => {
                        class.items.push(ClassItem::Digit);
                        continue;
                    }
                    'D' => {
                        class.items.push(ClassItem::NotDigit);
                        continue;
                    }
                    'w' => {
                        class.items.push(ClassItem::Word);
                        continue;
                    }
                    'W' => {
                        class.items.push(ClassItem::NotWord);
                        continue;
                    }
                    's' => {
                        class.items.push(ClassItem::Space);
                        continue;
                    }
                    'S' => {
                        class.items.push(ClassItem::NotSpace);
                        continue;
                    }
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    other => other,
                }
            } else {
                ch
            };

            let ranged = self.peek() == Some('-')
                && self.peek_at(1).is_some()
                && self.peek_at(1) != Some(']');
            if ranged {
                self.at += 1;
                let end = self.next().expect("a range end");
                let end = if end == '\\' {
                    match self.next() {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        Some('r') => '\r',
                        Some(other) => other,
                        None => {
                            return Err("a backslash ends the character class".to_string());
                        }
                    }
                } else {
                    end
                };
                if end < start {
                    return Err(format!(
                        "range in class ends before it starts: {start}-{end}"
                    ));
                }
                class.items.push(ClassItem::Range(start, end));
            } else {
                class.items.push(ClassItem::Char(start));
            }
        }
        if class.items.is_empty() {
            return Err("empty character class: []".to_string());
        }
        Ok(Expr::Class(class))
    }
}

fn class_of(items: &[ClassItem]) -> CharClass {
    CharClass {
        negated: false,
        items: items.to_vec(),
    }
}

// ---------------------------------------------------------------------------
// Search state: `/`, `?`, `n`, `N`, `*`
// ---------------------------------------------------------------------------

/// One search and where it landed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub found: Match,
    pub wrapped: bool,
}

impl SearchHit {
    /// The answer fields the hot path sends back.
    pub fn fields(&self, text: &str) -> Vec<(String, String)> {
        let whole = text.get(self.found.start..self.found.end).unwrap_or("");
        vec![
            ("found".to_string(), "1".to_string()),
            ("start".to_string(), self.found.start.to_string()),
            ("end".to_string(), self.found.end.to_string()),
            (
                "line".to_string(),
                line_of_offset(text, self.found.start).to_string(),
            ),
            (
                "column".to_string(),
                column_of_offset(text, self.found.start).to_string(),
            ),
            (
                "wrapped".to_string(),
                if self.wrapped { "1" } else { "0" }.to_string(),
            ),
            ("text".to_string(), whole.to_string()),
        ]
    }
}

/// The live search: the pattern, the direction `n` repeats, and its flags.
#[derive(Clone, Debug)]
pub struct SearchState {
    pub pattern: String,
    pub direction: Direction,
    pub whole_word: bool,
    pub ignore_case: bool,
}

impl SearchState {
    pub fn new(pattern: &str, direction: Direction, whole_word: bool, ignore_case: bool) -> Self {
        SearchState {
            pattern: pattern.to_string(),
            direction,
            whole_word,
            ignore_case,
        }
    }

    /// The pattern as matched: `*` wraps the word in keyword boundaries.
    pub fn expression(&self) -> String {
        if self.whole_word {
            format!("\\<{}\\>", self.pattern)
        } else {
            self.pattern.clone()
        }
    }

    /// The next match from `from`, wrapping around the buffer when asked.
    pub fn find(&self, text: &str, from: usize, wrap: bool) -> Result<Option<SearchHit>, String> {
        let pattern = Pattern::compile(&self.expression(), self.ignore_case)?;
        let hit = match self.direction {
            Direction::Forward => pattern
                .find_at(text, from)
                .map(|caps| SearchHit {
                    found: caps.whole,
                    wrapped: false,
                })
                .or_else(|| {
                    if wrap {
                        pattern.find_at(text, 0).map(|caps| SearchHit {
                            found: caps.whole,
                            wrapped: true,
                        })
                    } else {
                        None
                    }
                }),
            Direction::Backward => pattern
                .find_back_at(text, from)
                .map(|caps| SearchHit {
                    found: caps.whole,
                    wrapped: false,
                })
                .or_else(|| {
                    if wrap {
                        pattern.last_match(text).map(|caps| SearchHit {
                            found: caps.whole,
                            wrapped: true,
                        })
                    } else {
                        None
                    }
                }),
        };
        Ok(hit)
    }

    /// `n` (same direction) or `N` (the other one).
    pub fn step(
        &mut self,
        text: &str,
        from: usize,
        opposite: bool,
        wrap: bool,
    ) -> Result<Option<SearchHit>, String> {
        if opposite {
            self.direction = self.direction.flipped();
        }
        let hit = self.find(text, from, wrap)?;
        if opposite {
            self.direction = self.direction.flipped();
        }
        Ok(hit)
    }
}

/// The keyword under `point`, or the one it touches.
pub fn word_at(text: &str, point: usize) -> Option<(usize, usize)> {
    let point = floor_boundary(text, point);
    let mut start = point;
    while start > 0 {
        let Some(prev) = prev_char(text, start) else {
            break;
        };
        if is_word(prev) {
            start -= prev.len_utf8();
        } else {
            break;
        }
    }
    let mut end = point;
    while let Some((ch, next)) = next_char(text, end) {
        if is_word(ch) {
            end = next;
        } else {
            break;
        }
    }
    (start < end).then_some((start, end))
}

/// Escapes a word so it matches literally in a magic-mode pattern.
pub fn escape_pattern(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for ch in word.chars() {
        if !ch.is_alphanumeric() && ch != '_' {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

// ---------------------------------------------------------------------------
// Substitute: :s/pattern/replacement/flags
// ---------------------------------------------------------------------------

/// A line-number operand of a range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RangeSpec {
    Line(usize),
    Dot,
    Dollar,
}

impl RangeSpec {
    fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        match text {
            "" | "." => Ok(RangeSpec::Dot),
            "$" => Ok(RangeSpec::Dollar),
            _ => text
                .parse::<usize>()
                .map(RangeSpec::Line)
                .map_err(|_| format!("not a line number: {text}")),
        }
    }

    fn resolve(self, current: usize, last: usize) -> usize {
        let line = match self {
            RangeSpec::Line(line) => line,
            RangeSpec::Dot => current,
            RangeSpec::Dollar => last,
        };
        line.max(1).min(last.max(1))
    }
}

/// A parsed `:s` command.
#[derive(Clone, Debug, Default)]
pub struct Substitute {
    range: Option<(RangeSpec, RangeSpec)>,
    pub pattern: String,
    pub replacement: String,
    pub flags: String,
}

impl Substitute {
    /// Parses `:s/pattern/replacement/flags`, with an optional line range.
    pub fn parse(command: &str) -> Result<Self, String> {
        let line = command.trim();
        let line = line.strip_prefix(':').unwrap_or(line);
        let (range, rest) = range_prefix(line);
        let mut chars = rest.chars();
        if chars.next() != Some('s') {
            return Err(format!("not a substitute command: {command}"));
        }
        let after = chars.as_str();
        if after.is_empty() || after.starts_with(char::is_whitespace) {
            return Err(
                "no previous substitute to repeat: write :s/pattern/replacement/".to_string(),
            );
        }
        let delimiter = after.chars().next().expect("a delimiter");
        if delimiter.is_alphanumeric() || delimiter == '\\' || delimiter == '"' {
            return Err(format!("the substitute delimiter cannot be {delimiter:?}"));
        }
        let (pattern, replacement, flags) = split_fields(&after[delimiter.len_utf8()..], delimiter);
        if pattern.is_empty() {
            return Err("no previous pattern to use: write :s/pattern/replacement/".to_string());
        }
        Ok(Substitute {
            range: range.map(|(first, last)| (first, last)),
            pattern,
            replacement,
            flags,
        })
    }

    /// Replaces in one line: every match with `g`, else the first.
    pub fn apply_line(&self, pattern: &Pattern, line: &str) -> (String, usize) {
        let global = self.flags.contains('g');
        let mut out = String::new();
        let mut at = 0usize;
        let mut count = 0usize;
        loop {
            let Some(caps) = pattern.find_at(line, at) else {
                break;
            };
            out.push_str(&line[at..caps.whole.start]);
            out.push_str(&expand_replacement(&self.replacement, line, &caps));
            count += 1;
            if !global {
                at = caps.whole.end;
                break;
            }
            if caps.whole.is_empty() {
                match next_char(line, caps.whole.end) {
                    Some((ch, next)) => {
                        out.push(ch);
                        at = next;
                    }
                    None => {
                        at = line.len();
                        break;
                    }
                }
            } else {
                at = caps.whole.end;
            }
        }
        out.push_str(&line[at..]);
        (out, count)
    }
}

/// The result of a `:s`.
#[derive(Clone, Debug, Default)]
pub struct SubResult {
    pub text: String,
    pub count: usize,
    pub lines: usize,
    pub message: String,
}

/// The line range written before a command, if any.
fn range_prefix(input: &str) -> (Option<(RangeSpec, RangeSpec)>, &str) {
    if let Some(rest) = input.strip_prefix('%') {
        return (Some((RangeSpec::Line(1), RangeSpec::Dollar)), rest);
    }
    let end = input
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == ',' || ch == '$'))
        .unwrap_or(input.len());
    if end == 0 {
        return (None, input);
    }
    let prefix = &input[..end];
    let rest = &input[end..];
    if !rest.starts_with('s') {
        return (None, input);
    }
    let pair = match prefix.split_once(',') {
        Some((first, last)) => (
            RangeSpec::parse(first).unwrap_or(RangeSpec::Dot),
            RangeSpec::parse(last).unwrap_or(RangeSpec::Dot),
        ),
        None => match RangeSpec::parse(prefix) {
            Ok(spec) => (spec, spec),
            Err(_) => return (None, input),
        },
    };
    (Some(pair), rest)
}

/// Splits `pattern/replacement/flags` on the delimiter, keeping escaped ones.
fn split_fields(input: &str, delimiter: char) -> (String, String, String) {
    let mut fields = [String::new(), String::new(), String::new()];
    let mut index = 0usize;
    let mut escaped = false;
    for ch in input.chars() {
        if escaped {
            if ch == delimiter {
                fields[index].push(ch);
            } else {
                fields[index].push('\\');
                fields[index].push(ch);
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delimiter && index < 2 {
            index += 1;
        } else {
            fields[index].push(ch);
        }
    }
    if escaped {
        fields[index].push('\\');
    }
    (fields[0].clone(), fields[1].clone(), fields[2].clone())
}

/// Whether a `:s` is case-insensitive: `i` (and not `I`) on the flags.
fn substitute_ignore_case(flags: &str) -> bool {
    !flags.contains('I') && flags.contains('i')
}

/// Runs a `:s` over the buffer: `point` picks the line for a bare range.
pub fn substitute(text: &str, command: &str, point: usize) -> Result<SubResult, String> {
    let sub = Substitute::parse(command)?;
    let pattern = Pattern::compile(&sub.pattern, substitute_ignore_case(&sub.flags))?;
    let last = text.split('\n').count().max(1);
    let current = line_of_offset(text, point);
    let (first, second) = sub.range.unwrap_or((RangeSpec::Dot, RangeSpec::Dot));
    let first = first.resolve(current, last);
    let second = second.resolve(current, last);
    let (first, second) = if first <= second {
        (first, second)
    } else {
        (second, first)
    };

    let count_only = sub.flags.contains('n');
    let mut out = Vec::new();
    let mut count = 0usize;
    let mut changed = 0usize;
    for (index, line) in text.split('\n').enumerate() {
        let number = index + 1;
        if number < first || number > second {
            out.push(line.to_string());
            continue;
        }
        let (new_line, hits) = sub.apply_line(&pattern, line);
        if hits > 0 {
            changed += 1;
        }
        count += hits;
        out.push(if count_only {
            line.to_string()
        } else {
            new_line
        });
    }

    if count == 0 && !sub.flags.contains('e') {
        return Err(format!("pattern not found: {}", sub.pattern));
    }
    let message = if count_only {
        format!("{count} matches")
    } else {
        format!("{count} substitutions on {changed} lines")
    };
    Ok(SubResult {
        text: out.join("\n"),
        count,
        lines: changed,
        message,
    })
}

/// Replaces in one line, for `:g`.
fn substitute_one_line(line: &str, command: &str) -> Result<(String, usize), String> {
    let sub = Substitute::parse(command)?;
    let pattern = Pattern::compile(&sub.pattern, substitute_ignore_case(&sub.flags))?;
    Ok(sub.apply_line(&pattern, line))
}

/// Expands a replacement: `&`/`\0` the match, `\1`..`\9` groups, `\n`, `\t`,
/// `\\`, and the `\u` `\l` `\U` `\L` `\e` case switches.
pub fn expand_replacement(replacement: &str, text: &str, caps: &Captures) -> String {
    let mut out = String::new();
    let mut case = CaseState::default();
    let mut chars = replacement.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '&' => case.push_str(&mut out, slice_of(text, caps.whole)),
            '\\' => match chars.next() {
                Some('0') => case.push_str(&mut out, slice_of(text, caps.whole)),
                Some(digit) if digit.is_ascii_digit() => {
                    let index = digit.to_digit(10).unwrap_or(0) as usize;
                    if index > 0 {
                        if let Some(Some(group)) = caps.groups.get(index - 1) {
                            case.push_str(&mut out, slice_of(text, *group));
                        }
                    }
                }
                Some('n') | Some('r') => {
                    let ch = case.apply('\n');
                    out.push(ch);
                }
                Some('t') => {
                    let ch = case.apply('\t');
                    out.push(ch);
                }
                Some('\\') => {
                    let ch = case.apply('\\');
                    out.push(ch);
                }
                Some('&') => {
                    let ch = case.apply('&');
                    out.push(ch);
                }
                Some('u') => case.next_upper = true,
                Some('l') => case.next_lower = true,
                Some('U') => {
                    case.all_upper = true;
                    case.all_lower = false;
                }
                Some('L') => {
                    case.all_lower = true;
                    case.all_upper = false;
                }
                Some('e') | Some('E') => {
                    case.next_upper = false;
                    case.next_lower = false;
                    case.all_upper = false;
                    case.all_lower = false;
                }
                Some(other) => {
                    let ch = case.apply(other);
                    out.push(ch);
                }
                None => {
                    let ch = case.apply('\\');
                    out.push(ch);
                }
            },
            other => {
                let ch = case.apply(other);
                out.push(ch);
            }
        }
    }
    out
}

fn slice_of(text: &str, span: Match) -> &str {
    text.get(span.start..span.end).unwrap_or("")
}

/// The case switches of a replacement string.
#[derive(Clone, Copy, Debug, Default)]
struct CaseState {
    next_upper: bool,
    next_lower: bool,
    all_upper: bool,
    all_lower: bool,
}

impl CaseState {
    fn apply(&mut self, ch: char) -> char {
        if self.next_upper {
            self.next_upper = false;
            return ch.to_uppercase().next().unwrap_or(ch);
        }
        if self.next_lower {
            self.next_lower = false;
            return ch.to_lowercase().next().unwrap_or(ch);
        }
        if self.all_upper {
            return ch.to_uppercase().next().unwrap_or(ch);
        }
        if self.all_lower {
            return ch.to_lowercase().next().unwrap_or(ch);
        }
        ch
    }

    fn push_str(&mut self, out: &mut String, text: &str) {
        for ch in text.chars() {
            let ch = self.apply(ch);
            out.push(ch);
        }
    }
}

// ---------------------------------------------------------------------------
// Global: :g/pattern/command
// ---------------------------------------------------------------------------

/// The result of a `:g`.
#[derive(Clone, Debug, Default)]
pub struct GlobalResult {
    pub text: String,
    pub count: usize,
    pub messages: Vec<String>,
}

/// Parses `:g/pattern/command`, `:g!/pattern/command` or `:v/pattern/command`.
fn parse_global(command: &str) -> Result<(bool, String, String), String> {
    let line = command.trim();
    let line = line.strip_prefix(':').unwrap_or(line);
    let end = line
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == ',' || ch == '$' || ch == '%'))
        .unwrap_or(line.len());
    let rest = &line[end..];
    let (invert, rest) = if let Some(rest) = rest.strip_prefix("g!") {
        (true, rest)
    } else if let Some(rest) = rest.strip_prefix('g') {
        (false, rest)
    } else if let Some(rest) = rest.strip_prefix('v') {
        (true, rest)
    } else {
        return Err(format!("not a global command: {command}"));
    };
    let delimiter = rest
        .chars()
        .next()
        .ok_or_else(|| "the global command needs a pattern".to_string())?;
    if delimiter.is_alphanumeric() || delimiter == '\\' || delimiter == '"' {
        return Err(format!("the global delimiter cannot be {delimiter:?}"));
    }
    let (pattern, inner) = split_pattern_command(&rest[delimiter.len_utf8()..], delimiter);
    if pattern.is_empty() {
        return Err("the global command needs a pattern".to_string());
    }
    Ok((invert, pattern, inner))
}

/// Splits `pattern<delimiter>command` on the first unescaped delimiter.
fn split_pattern_command(input: &str, delimiter: char) -> (String, String) {
    let mut pattern = String::new();
    let mut escaped = false;
    for (index, ch) in input.char_indices() {
        if escaped {
            if ch == delimiter {
                pattern.push(ch);
            } else {
                pattern.push('\\');
                pattern.push(ch);
            }
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == delimiter {
            return (pattern, input[index + ch.len_utf8()..].to_string());
        } else {
            pattern.push(ch);
        }
    }
    if escaped {
        pattern.push('\\');
    }
    (pattern, String::new())
}

/// Runs a command on every line matching (or not matching) a pattern.
///
/// The matching lines are marked before any command runs, as Vim does, so a
/// command that deletes or rewrites lines does not change which lines are
/// visited. `d` deletes, `s/.../.../` substitutes on that line, `p` (or no
/// command) prints, and anything else is reported and left alone.
pub fn global(text: &str, command: &str, _point: usize) -> Result<GlobalResult, String> {
    let (invert, pattern_source, inner) = parse_global(command)?;
    let pattern = Pattern::compile(&pattern_source, smart_case(&pattern_source))?;
    let lines: Vec<&str> = text.split('\n').collect();
    let marked: Vec<bool> = lines
        .iter()
        .map(|line| pattern.find_at(line, 0).is_some() != invert)
        .collect();

    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut messages = Vec::new();
    let mut count = 0usize;
    for (index, line) in lines.iter().enumerate() {
        if !marked[index] {
            out.push((*line).to_string());
            continue;
        }
        count += 1;
        let inner = inner.trim();
        if inner.is_empty() || inner == "p" {
            out.push((*line).to_string());
            messages.push(format!("{}: {}", index + 1, line));
        } else if inner == "d" {
            // The line is dropped.
        } else if inner.starts_with('s') {
            match substitute_one_line(line, inner) {
                Ok((new_line, hits)) => {
                    out.push(new_line);
                    messages.push(format!("{}: {hits} substitution(s)", index + 1));
                }
                Err(why) => {
                    out.push((*line).to_string());
                    messages.push(format!("{}: {why}", index + 1));
                }
            }
        } else {
            out.push((*line).to_string());
            messages.push(format!(
                "{}: :{inner} is not supported inside :g",
                index + 1
            ));
        }
    }
    Ok(GlobalResult {
        text: out.join("\n"),
        count,
        messages,
    })
}

// ---------------------------------------------------------------------------
// The hot-path operation
// ---------------------------------------------------------------------------

/// Runs one search operation: the `search` op's `action` and its fields.
///
/// The answer is `(ok, fields)`, the same shape every hot-path op returns.
pub fn run(action: &str, args: &[(String, String)]) -> (bool, Vec<(String, String)>) {
    let get = |name: &str| -> &str {
        args.iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .unwrap_or("")
    };
    let number = |name: &str| get(name).trim().parse::<usize>().unwrap_or(0);
    let truthy = |name: &str| matches!(get(name), "1" | "true" | "yes" | "on");

    // The key layer names the same operations with a prefix: "/" is a forward
    // find, "?" a backward one, and so on.
    let (action, forced) = match action {
        "search-forward" => ("find", Some(Direction::Forward)),
        "search-backward" => ("find", Some(Direction::Backward)),
        "search-next" => ("next", None),
        "search-prev" => ("prev", None),
        "search-word" => ("word", None),
        other => (other, None),
    };

    match action {
        "find" | "next" | "prev" => {
            let text = get("text");
            let pattern = get("pattern");
            if pattern.is_empty() {
                return (true, vec![("found".to_string(), "0".to_string())]);
            }
            let mut direction = forced.unwrap_or_else(|| Direction::of(get("direction")));
            if action == "prev" {
                direction = direction.flipped();
            }
            let whole_word = truthy("whole-word");
            let ignore_case = match get("case") {
                "ignore" => true,
                "match" => false,
                _ => smart_case(pattern),
            };
            let search = SearchState::new(pattern, direction, whole_word, ignore_case);
            match search.find(text, number("from"), get("wrap") != "0") {
                Ok(Some(hit)) => (true, hit.fields(text)),
                Ok(None) => (true, vec![("found".to_string(), "0".to_string())]),
                Err(why) => pattern_error(why),
            }
        }
        "word" => {
            let text = get("text");
            let point = number("point");
            let start = number("start");
            let end = number("end");
            let span = if end > start {
                (start.min(text.len()), end.min(text.len()))
            } else {
                word_at(text, point).unwrap_or((point, point))
            };
            let word = text.get(span.0..span.1).unwrap_or("").trim();
            if word.is_empty() {
                return (
                    true,
                    vec![
                        ("found".to_string(), "0".to_string()),
                        ("pattern".to_string(), String::new()),
                    ],
                );
            }
            let source = escape_pattern(word);
            let expression = format!("\\<{source}\\>");
            match Pattern::compile(&expression, smart_case(&source)) {
                Ok(pattern) => {
                    let hit = pattern
                        .find_at(text, span.1)
                        .map(|caps| SearchHit {
                            found: caps.whole,
                            wrapped: false,
                        })
                        .or_else(|| {
                            pattern.find_at(text, 0).map(|caps| SearchHit {
                                found: caps.whole,
                                wrapped: true,
                            })
                        });
                    let mut fields = vec![("pattern".to_string(), source)];
                    match hit {
                        Some(hit) => fields.extend(hit.fields(text)),
                        None => fields.push(("found".to_string(), "0".to_string())),
                    }
                    (true, fields)
                }
                Err(why) => pattern_error(why),
            }
        }
        "substitute" => match substitute(get("text"), get("command"), number("point")) {
            Ok(result) => (
                true,
                vec![
                    ("text".to_string(), result.text),
                    ("count".to_string(), result.count.to_string()),
                    ("lines".to_string(), result.lines.to_string()),
                    ("message".to_string(), result.message),
                ],
            ),
            Err(why) => error_fields("err-substitute", why, "write :s/pattern/replacement/flags"),
        },
        "global" => match global(get("text"), get("command"), number("point")) {
            Ok(result) => (
                true,
                vec![
                    ("text".to_string(), result.text),
                    ("count".to_string(), result.count.to_string()),
                    ("messages".to_string(), result.messages.join("\n")),
                ],
            ),
            Err(why) => error_fields("err-global", why, "write :g/pattern/command"),
        },
        other => error_fields(
            "err-unknown-action",
            format!("no search action named {other}"),
            "ask for find, next, prev, word, substitute or global",
        ),
    }
}

fn pattern_error(why: String) -> (bool, Vec<(String, String)>) {
    error_fields("err-pattern", why, "write a pattern the search can read")
}

fn error_fields(kind: &str, what: String, what_to_do: &str) -> (bool, Vec<(String, String)>) {
    (
        false,
        vec![
            ("kind".to_string(), kind.to_string()),
            ("what".to_string(), what),
            ("what_to_do".to_string(), what_to_do.to_string()),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(text: &str, pattern: &str) -> Option<(usize, usize)> {
        Pattern::compile(pattern, smart_case(pattern))
            .expect("a good pattern")
            .find_at(text, 0)
            .map(|caps| (caps.whole.start, caps.whole.end))
    }

    #[test]
    fn literals_and_classes() {
        assert_eq!(find("hello world", "wor"), Some((6, 9)));
        assert_eq!(find("a1 b2", "[0-9]"), Some((1, 2)));
        assert_eq!(find("abc", "[^a]"), Some((1, 2)));
        assert_eq!(find("x=42", "\\d\\+"), Some((2, 4)));
        assert_eq!(find("one two", "\\<two\\>"), Some((4, 7)));
    }

    #[test]
    fn anchors_and_groups() {
        assert_eq!(find("ab\ncd", "^cd"), Some((3, 5)));
        assert_eq!(find("ab\ncd", "b$"), Some((1, 2)));
        assert_eq!(
            find("2026-12-17", "\\(\\d\\+\\)-\\(\\d\\+\\)"),
            Some((0, 7))
        );
        assert_eq!(find("cat dog", "cat\\|dog"), Some((0, 3)));
    }

    #[test]
    fn repetition_backtracks() {
        assert_eq!(find("aaa", "a\\{2}"), Some((0, 2)));
        assert_eq!(find("abcabc", "\\(abc\\)\\+"), Some((0, 6)));
        assert_eq!(find("xaaay", "a*y"), Some((1, 5)));
    }

    #[test]
    fn smart_case_ignores_case_without_uppercase() {
        assert_eq!(find("Hello", "hello"), Some((0, 5)));
        assert_eq!(find("Hello", "Hello"), Some((0, 5)));
        assert_eq!(find("hello", "Hello"), None);
    }

    #[test]
    fn substitute_range_and_flags() {
        let text = "one two\none two\none two";
        let result = substitute(text, "2s/one/1/", 0).expect("a good substitute");
        assert_eq!(result.text, "one two\n1 two\none two");
        assert_eq!(result.count, 1);
        let result = substitute(text, "%s/two/2/g", 0).expect("a good substitute");
        assert_eq!(result.text, "one 2\none 2\none 2");
        assert_eq!(result.count, 3);
    }

    #[test]
    fn substitute_captures() {
        let result = substitute("name: Ada", "%s/\\(\\w\\+\\): \\(\\w\\+\\)/\\2 \\1/", 0)
            .expect("a good substitute");
        assert_eq!(result.text, "Ada name");
    }

    #[test]
    fn global_runs_a_command_per_matching_line() {
        let result =
            global("keep\ndrop me\nkeep two\ndrop me too", "g/drop/d", 0).expect("a good global");
        assert_eq!(result.text, "keep\nkeep two");
        assert_eq!(result.count, 2);
    }
}
