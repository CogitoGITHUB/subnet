//! One job: the boxed `view` command, the page drawn as nested boxes with each contract on the block it judges.
//! Walks the tree the Rust parser already built; the older line drawing stays in view.rs and is chosen with --flat.
use runfile::buffer::Buffer;
use runfile::parser::{parse, Block, ErrorKind, Node};

/// One drawn line: its text with colour codes, the columns it shows, and whether it is a divider inside a box.
struct L {
    s: String,
    n: usize,
    sep: bool,
}

/// One block the drawing put on the page, with where it came from and where it landed.
struct Drawn {
    kind: String,
    start: usize,
    end: usize,
    first_line: usize,
    last_line: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

/// One styled run of a drawn line: its raw byte range in the line, its visible byte offset,
/// and the index of its style in the page's style table.
#[derive(Clone, Copy)]
struct Run {
    raw: (usize, usize),
    at: usize,
    style: u32,
}

/// The styles a page's runs name, each written once however often it repeats.
#[derive(Default)]
struct StyleTable {
    rows: Vec<String>,
    seen: std::collections::HashMap<Vec<u32>, u32>,
}

impl StyleTable {
    /// The index of the style for these SGR codes, writing it on first sight.
    fn index(&mut self, codes: &[u32]) -> u32 {
        if let Some(&i) = self.seen.get(codes) {
            return i;
        }
        let mut s = String::new();
        style_into(&mut s, codes);
        let i = self.rows.len() as u32;
        self.rows.push(s);
        self.seen.insert(codes.to_vec(), i);
        i
    }

    fn text(&self, i: u32) -> &str {
        &self.rows[i as usize]
    }
}

/// One styled run of a block, with its byte range in the block's rendered text (its lines joined by a newline).
#[derive(Debug, Clone)]
pub struct OutSpan {
    pub text: String,
    pub style: String,
    pub range: (usize, usize),
}

/// One block of the structured view: its kind, where it is in the file, where it is on the page, and its runs.
#[derive(Debug, Clone)]
pub struct OutBlock {
    pub index: usize,
    pub kind: String,
    pub range: (usize, usize),
    pub lines: (usize, usize),
    pub rect: (usize, usize, usize, usize),
    pub spans: Vec<OutSpan>,
}

/// One contract of a file type, as its contract file holds it; for a question, arg is the question text.
struct Contract {
    rule: bool,
    section: String,
    block: String,
    name: String,
    arg: String,
    id: String,
}

/// The page being drawn, with the contracts of its type and the running counts.
struct Boxes {
    text: String,
    lines: Vec<String>,
    starts: Vec<usize>,
    width: usize,
    plain: bool,
    numbers: runfile::numbering::HeadingNumbers,
    seen_title: bool,
    problems: Vec<String>,
    cs: Vec<Contract>,
    ok: usize,
    broken: usize,
    open: usize,
    unchecked: usize,
    names: Vec<(String, String, String)>,
    embeds: Vec<String>,
    // kept only for the JSON view: every block drawn, in drawing order
    record: bool,
    drawn: Vec<Drawn>,
}


/// The value of one declaration of a block, if it has it.
fn decl(b: &Block, key: &str) -> Option<String> {
    b.declarations.iter().find(|d| d.keyword == key).map(|d| d.value.clone())
}

/// Break text into lines of at most w characters, at spaces.
fn wrap(text: &str, w: usize) -> Vec<String> {
    let w = w.max(1);
    let mut acc: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            cur = word.to_string();
        } else if cur.chars().count() + 1 + word.chars().count() <= w {
            cur.push_str(" ");
            cur.push_str(word);
        } else {
            acc.push(cur);
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        acc.push(cur);
    }
    acc
}

/// Join body lines into paragraphs; a blank line starts a new one.
fn groups(lines: &[String]) -> Vec<String> {
    let mut acc: Vec<String> = Vec::new();
    let mut cur: Vec<String> = Vec::new();
    for l in lines {
        if l.trim().is_empty() {
            if !cur.is_empty() {
                acc.push(cur.join(" "));
                cur.clear();
            }
        } else {
            cur.push(l.trim().to_string());
        }
    }
    if !cur.is_empty() {
        acc.push(cur.join(" "));
    }
    acc
}

/// Cut a string to at most n columns, ending in an ellipsis when it was cut.
fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    if n == 0 {
        return String::new();
    }
    let mut t: String = s.chars().take(n - 1).collect();
    t.push_str("…");
    t
}

/// Title lettering: capitals with a space between letters and three between words.
fn big(s: &str) -> String {
    s.to_uppercase().split_whitespace().map(|w| w.chars().map(|c| c.to_string()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("   ")
}

/// A divider line inside a box.
fn divider() -> L {
    L { s: String::new(), n: 0, sep: true }
}

/// The contracts of one file type, read from the nearest .runfile folder.
fn load_contracts(kind: &str) -> Option<Vec<Contract>> {
    let rows = crate::contract_files::read(kind)?;
    Some(rows.into_iter().map(|r| Contract {
        rule: r.rule,
        section: r.section,
        block: r.block,
        name: r.name,
        arg: r.arg,
        id: r.id,
    }).collect())
}

/// The drawing methods of the boxed view.
impl Boxes {
    /// The 1-based line a byte offset falls on.
    fn line_of(&self, byte: usize) -> usize {
        self.starts.partition_point(|&s| s <= byte)
    }

    /// The line a block end marker is on.
    fn end_line(&self, b: &Block) -> usize {
        let e = b.span.end.saturating_sub(1).min(self.text.len().saturating_sub(1));
        self.line_of(e)
    }

    /// The text lines of a block: not its markers, declarations or child blocks.
    fn body(&self, b: &Block) -> Vec<String> {
        let s = self.line_of(b.span.start);
        let e = self.end_line(b);
        let mut kids: Vec<(usize, usize)> = Vec::new();
        for n in &b.children {
            if let Node::Block(c) = n {
                kids.push((self.line_of(c.span.start), self.end_line(c)));
            }
        }
        let mut res: Vec<String> = Vec::new();
        let mut ln = s + 1 + b.declarations.len();
        while ln < e {
            if !kids.iter().any(|&(a, z)| ln >= a && ln <= z) {
                res.push(self.lines.get(ln - 1).cloned().unwrap_or_default());
            }
            ln += 1;
        }
        res
    }

    /// A block body as one line of text, used for titles.
    fn text_of(&self, b: &Block) -> String {
        let v: Vec<String> = self.body(b).iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        v.join(" ")
    }

    /// Colour the text with ANSI codes, unless plain.
    fn sgr_todo(&self, codes: &[u32], s: &str) -> String {
        if self.plain || s.is_empty() {
            return s.to_string();
        }
        crate::style::paint(codes, s)
    }

    /// Style the text with ANSI codes and theme roles.
    fn sgr(&self, codes: &[u32], s: &str) -> String {
        if self.plain || s.is_empty() {
            return s.to_string();
        }
        crate::style::paint(codes, s)
    }

    /// The style and colour codes a block asks for.
    fn style(&self, b: &Block) -> Vec<u32> {
        let mut v: Vec<u32> = Vec::new();
        let st = decl(b, "style").unwrap_or_default();
        for t in st.split_whitespace() {
            match t { "bold" => v.push(1), "dim" => v.push(2), "italic" => v.push(3), "underline" => v.push(4), _ => {} }
        }
        v
    }

    /// One line of text with its colour codes.
    fn line(&self, codes: &[u32], s: &str) -> L {
        L { s: self.sgr(codes, s), n: s.chars().count(), sep: false }
    }

    /// Text wrapped and clipped to the width, one drawn line each.
    fn wrapped(&self, codes: &[u32], text: &str, w: usize) -> Vec<L> {
        wrap(text, w).iter().map(|l| self.line(codes, &clip(l, w))).collect()
    }

    /// One contract row wrapped to the width, the marker on its first line.
    fn row(&self, mark: &str, codes: &[u32], text: &str, w: usize) -> Vec<L> {
        let mut res: Vec<L> = Vec::new();
        let room = w.saturating_sub(2).max(8);
        for (k, l) in wrap(text, room).iter().enumerate() {
            let lead = if k == 0 { mark } else { "  " };
            let mut x = self.line(codes, &format!("{}{}", lead, clip(l, room)));
            x.s.push_str(&" ".repeat(w.saturating_sub(x.n)));
            x.n = w.max(x.n);
            res.push(x);
        }
        res
    }

    /// Draw a box of the given total width around the inner lines, with the label in its top edge.
    fn frame(&self, label: &str, tcodes: &[u32], inner: Vec<L>, w: usize, heavy: bool, center: bool) -> Vec<L> {
        let (tl, tr, bl, br, h, v, ml, mr) = if heavy {
            ("╔", "╗", "╚", "╝", "═", "║", "╠", "╣")
        } else {
            ("╭", "╮", "╰", "╯", "─", "│", "├", "┤")
        };
        let w = w.max(10);
        let lab = clip(label, w - 8);
        let fill = w - lab.chars().count() - 6;
        let (dl, dr) = (1, fill - 1);
        let mut res: Vec<L> = Vec::new();
        let top = format!("{}{}{}{}",
            self.sgr(&[2], &format!("{}{}{} ", tl, h.repeat(dl), mr)), self.sgr(tcodes, &lab),
            self.sgr(&[2], &format!(" {}{}", ml, h.repeat(dr))), self.sgr(&[2], tr));
        res.push(L { s: top, n: w, sep: false });
        for l in inner {
            if l.sep {
                let s = self.sgr(&[2], &format!("{}{}{}", ml, h.repeat(w - 2), mr));
                res.push(L { s, n: w, sep: false });
            } else {
                let room = (w - 4).saturating_sub(l.n);
                let (lp, rp) = if center { (room / 2, room - room / 2) } else { (0, room) };
                let s = format!("{}{}{}{}{}", self.sgr(&[2], &format!("{} ", v)), " ".repeat(lp), l.s, " ".repeat(rp), self.sgr(&[2], &format!(" {}", v)));
                res.push(L { s, n: w, sep: false });
            }
        }
        let bottom = self.sgr(&[2], &format!("{}{}{}", bl, h.repeat(w - 2), br));
        res.push(L { s: bottom, n: w, sep: false });
        res
    }

    /// Collect the block kind and section title of every block, in page order, as the contracts see them.
    fn collect(&self, ns: &[Node], sec: &str, acc: &mut Vec<(String, String)>) {
        for n in ns {
            if let Node::Block(b) = n {
                if is_sect(&b.name) {
                    let t = b.children.iter().find_map(|c| match c { Node::Block(t) if t.name == "title" => Some(t), _ => None });
                    let title = t.map(|t| self.text_of(t)).unwrap_or_default();
                    self.collect(&b.children, &title, acc);
                } else {
                    acc.push((b.name.clone(), sec.to_string()));
                }
            }
        }
    }

    /// How a block breaks a rule, or None when it keeps it.
    fn rule_failure(&self, b: &Block, c: &Contract) -> Option<String> {
        match c.name.as_str() {
            "needs-declaration" => decl(b, &c.arg).is_none().then(|| format!("has no {}: declaration", c.arg)),
            _ => None,
        }
    }

    /// The contract rows under one block: broken rules, then open questions, then rules that hold.
    fn rows(&mut self, b: &Block, sec: &str, w: usize, tag: &str) -> Vec<L> {
        if self.cs.is_empty() {
            return Vec::new();
        }
        let cs = std::mem::take(&mut self.cs);
        let mut bad: Vec<L> = Vec::new();
        let mut ask: Vec<L> = Vec::new();
        let mut qn = 0u32;
        let mut good: Vec<L> = Vec::new();
        for c in &cs {
            if c.block != b.name || !(c.section == "*" || c.section == sec) {
                continue;
            }
            if c.rule {
                if c.name == "must-match" || c.name == "must-not-match" {
                    good.extend(self.row("- ", &[2, 33], &format!("{}not checked here: {} {} (run run check)", tag, c.name, c.arg), w));
                    self.unchecked += 1;
                } else if let Some(why) = self.rule_failure(b, c) {
                    bad.extend(self.row("✘ ", &[1, 31], &format!("{}RULE BROKEN, line {}: {} ({} {})", tag, b.line, why, c.name, c.arg), w));
                    self.broken += 1;
                } else {
                    good.extend(self.row("✔ ", &[32], &format!("{}holds: {} {}", tag, c.name, c.arg), w));
                    self.ok += 1;
                }
            } else {
                qn += 1;
                
                let ans = b.children.iter().find_map(|k| match k {
                    Node::Block(a) if a.name == "answer" && !c.id.is_empty() && decl(a, "for").as_deref() == Some(c.id.as_str()) => Some(a),
                    _ => None,
                }).filter(|a| !self.text_of(a).is_empty());
                
                match ans {
                    Some(a) => {
                        let saved = decl(a, "asked").unwrap_or_default();
                        if !saved.is_empty() && saved != c.arg {
                            ask.extend(self.row("≠ ", &[1, 33], &format!("STALE: the question changed. This answer was for: {}", saved), w));
                        }
                        
                        self.ok += 1;
                    }
                    None => {
                        
                        self.open += 1;
                    }
                }
            }
        }
        self.cs = cs;
        bad.extend(ask);
        bad.extend(good);
        bad
    }

    /// The drawing of a named block in this page, for an embed link.
    fn embedded(&mut self, target: &str, width: usize, at: usize) -> Option<Vec<L>> {
        let buffer = Buffer::from_text(&self.text);
        let tree = parse(&buffer);
        fn find<'a>(nodes: &'a [Node], target: &str) -> Option<&'a Block> {
            for node in nodes {
                if let Node::Block(block) = node {
                    let named = block
                        .declarations
                        .iter()
                        .any(|d| d.keyword == "name" && d.value.trim() == target);
                    if named {
                        return Some(block);
                    }
                    if let Some(found) = find(&block.children, target) {
                        return Some(found);
                    }
                }
            }
            None
        }
        let found = find(&tree.nodes, target)?;
        Some(self.draw(found, "", 0, width, at))
    }

    /// Draw a run of nodes as stacked boxes; the node that starts at byte skip is left out.
    /// `base` is the page line the first line of the result will land on.
    fn nodes(&mut self, ns: &[Node], skip: usize, sec: &str, depth: usize, width: usize, base: usize) -> Vec<L> {
        let mut out: Vec<L> = Vec::new();
        for n in ns {
            match n {
                Node::Block(b) => {
                    if b.span.start == skip {
                        continue;
                    }
                    let aside = b.name == "aside";
                    let w2 = if aside { width.saturating_sub(4) } else { width };
                    if depth == 0 && !out.is_empty() && !aside {
                        out.push(self.line(&[], ""));
                    }
                    let at = base + out.len();
                    let before = self.drawn.len();
                    let mut one = self.draw(b, sec, depth, w2, at);
                    if aside {
                        for l in one.iter_mut() {
                            l.s = format!("  {}  ", l.s);
                            l.n += 4;
                        }
                        if self.record {
                            for r in &mut self.drawn[before..] {
                                r.x += 2;
                            }
                        }
                    }
                    if edition_on() {
                        let how = decl(b, "break").unwrap_or_default();
                        if how.trim() == "before" {
                            one.insert(0, self.line(&[], "\u{E000}"));
                        } else if how.trim() == "keep" {
                            let m = format!("\u{E001}{}", one.len());
                            one.insert(0, self.line(&[], &m));
                        }
                    }
                    out.append(&mut one);
                }
                Node::Error(e) => {
                    if e.kind == ErrorKind::StrayText {
                        out.push(self.line(&[1, 31], &clip(&format!("! stray text (outside any block): {}", e.what), width)));
                    } else {
                        self.problems.push(format!("line {}: {}", e.line, e.what));
                    }
                }
            }
        }
        out
    }

    /// Draw a section as a box holding its title rows, then its blocks, each in a box of its own.
    fn section(&mut self, b: &Block, depth: usize, width: usize, at: usize) -> Vec<L> {
        let d = (depth + 1).min(11);
        let num = self.numbers.number_at(b.line).unwrap_or("").to_string();
        let title = b.children.iter().find_map(|n| match n { Node::Block(c) if c.name == "title" => Some(c), _ => None });
        let iw = width.saturating_sub(4);
        let mut head: Vec<L> = Vec::new();
        let mut skip = usize::MAX;
        let mut ttext = "(untitled chapter)".to_string();
        let mut codes: Vec<u32> = match d { 1 => vec![1, 36], 2 => vec![1, 34], _ => vec![1] };
        match title {
            Some(t) => {
                skip = t.span.start;
                ttext = self.text_of(t);
                codes.extend(self.style(t));
                let first = b.children.iter().find_map(|n| if let Node::Block(c) = n { Some(c) } else { None });
                if first.map_or(true, |f| f.span.start != t.span.start) {
                    let l = self.line_of(t.span.start);
                    self.problems.push(format!("line {}: a chapter title must be its first block", l));
                }
                head = self.rows(t, &ttext, iw, "title: ");
            }
            None => {
                let l = self.line_of(b.span.start);
                self.problems.push(format!("line {}: chapter has no title block", l));
            }
        }
        let dk = if b.name == "part" { depth } else { d };
        // the frame adds its top line, and a divider sits between the title rows and the blocks
        let kids_at = at + 1 + head.len() + if head.is_empty() { 0 } else { 1 };
        let kids = self.nodes(&b.children, skip, &ttext, dk, iw, kids_at);
        let mut inner: Vec<L> = Vec::new();
        let has_head = !head.is_empty();
        inner.extend(head);
        if has_head && !kids.is_empty() {
            inner.push(divider());
        }
        inner.extend(kids);
        if inner.is_empty() {
            inner.push(self.line(&[], ""));
        }
        let num = if num.is_empty() {
            b.name.clone()
        } else {
            num
        };
        self.frame(&format!("{} · {}", num, ttext), &codes, inner, width, false, true)
    }

    /// Draw one block as a box, with its contract rows under it when contracts are shown.
    /// `at` is the page line the box's top edge will land on.
    fn draw(&mut self, b: &Block, sec: &str, depth: usize, width: usize, at: usize) -> Vec<L> {
        let todo = decl(b, "todo");
        let iw = width.saturating_sub(4);
        let mut inner: Vec<L> = Vec::new();
        let mut label = b.name.clone();
        let mut tcodes: Vec<u32> =
            runfile::block_registry::style_codes(&b.name).unwrap_or_else(|| vec![1]);
        match b.name.as_str() {
            "chapter" | "appendix" | "part" => {
                let out = self.section(b, depth, width, at);
                self.note(b, at, 0, width, &out);
                return out;
            }
            "title" => {
                let text = self.text_of(b);
                let mut codes: Vec<u32> = vec![1, 33];
                codes.extend(self.style(b));
                let first = depth == 0 && !self.seen_title;
                let tl: Vec<String> = if first { wrap(&text, (iw / 2).saturating_sub(2)).iter().map(|l| big(l)).collect() } else { wrap(&text, iw) };
                if first { inner.push(self.line(&[], "")); }
                for l in tl { inner.push(self.line(&codes, &clip(&l, iw))); }
                if first { inner.push(self.line(&[], "")); }
                if depth == 0 && !self.seen_title {
                    self.seen_title = true;
                    if let Some(k) = decl(b, "kind").filter(|k| !k.is_empty() && !is_read()) {
                        inner.push(self.line(&[1, 36], &clip(&format!("kind: {}", k), iw)));
                    }
                    if let Some(t) = decl(b, "tags").filter(|t| !t.is_empty() && !is_read()) {
                        inner.push(self.line(&[2], &clip(&format!("tags: {}", t), iw)));
                    }
                }
            }
            "paragraph" | "comment" => {
                let mut codes = self.style(b);
                if b.name == "comment" {
                    codes = vec![2, 33];
                    tcodes = vec![2, 33];
                    let n = b.children.iter().filter(|c| matches!(c, Node::Block(_))).count();
                    label = if n == 0 { "comment".to_string() } else { format!("comment · on {} block{}", n, if n == 1 { "" } else { "s" }) };
                }
                for (k, g) in groups(&self.body(b)).iter().enumerate() {
                    if k > 0 {
                        inner.push(self.line(&[], ""));
                    }
                    inner.extend(self.wrapped(&codes, g, iw));
                }
            }
            "link" => {
                let target = decl(b, "target").unwrap_or_default();
                let face = decl(b, "face").unwrap_or_default();
                let embed = decl(b, "embed").map(|v| v.trim() == "yes").unwrap_or(false);
                if embed {
                    let name = target.trim().to_string();
                    if !self.embeds.contains(&name) {
                        self.embeds.push(name.clone());
                        let out = self.embedded(&name, iw, at + 1 + inner.len());
                        self.embeds.pop();
                        match out {
                            Some(lines) => inner.extend(lines),
                            None => inner.push(
                                self.line(&[2, 33], &clip(&format!("embed: no block named {}", name), iw)),
                            ),
                        }
                    }
                }
                let dest = match self.names.iter().find(|(n, _, _)| *n == target.trim()) {
                    Some((_, num, title)) => format!("({}: {})", num, title),
                    None => format!("({})", target.trim()),
                };
                let text = if face.trim().is_empty() { dest } else { format!("{} {}", face.trim(), dest) };
                inner.extend(self.wrapped(&[], &text, iw));
            }
            "code" => {
                let lang = decl(b, "language").unwrap_or_default();
                label = if lang.is_empty() { "code".to_string() } else { format!("code · {}", lang) };
                let mut body = self.body(b);
                while body.first().map_or(false, |l| l.trim().is_empty()) { body.remove(0); }
                while body.last().map_or(false, |l| l.trim().is_empty()) { body.pop(); }
                for l in body {
                    inner.push(self.line(&[32], &clip(&l.replace("\t", "    "), iw)));
                }
            }
            "answer" => {
                label = "answer".to_string();
                tcodes = vec![2, 33];
                for g in groups(&self.body(b)) {
                    inner.extend(self.wrapped(&[], &g, iw));
                }
            }
            "contract" => {
                label = "contract".to_string();
                tcodes = vec![2, 33];
                let q = vec![decl(b, "question").unwrap_or_default()];
                for g in groups(&q) {
                    inner.extend(self.wrapped(&[], &g, iw));
                }
            }
            "figures" | "tables" => {
                let kind = if b.name == "figures" { "figure" } else { "table" };
                label = b.name.clone();
                tcodes = vec![1, 36];
                for e in self.numbers.labels().iter().filter(|l| l.kind == kind) {
                    let row = if e.caption.is_empty() {
                        format!("{} {}", e.number, "")
                    } else {
                        format!("{}: {}", e.number, e.caption)
                    };
                    inner.push(self.line(&[], &clip(&format!("{} {}", e.kind, row), iw)));
                }
            }
            "contents" => {
                label = "contents".to_string();
                tcodes = vec![1, 36];
                for e in self.numbers.entries().to_vec() {
                    let mut t: Vec<String> = Vec::new();
                    let mut i = e.line;
                    let end = e.line + 4;
                    while i < end && self.lines.get(i).map_or(false, |l| l.trim() != "title start") { i += 1; }
                    if i < end {
                        i += 1;
                        while let Some(l) = self.lines.get(i) {
                            let s = l.trim();
                            if s == "title end" { break; }
                            if !s.starts_with("name:") { t.push(s.to_string()); }
                            i += 1;
                        }
                    }
                    let pad = "  ".repeat((e.level as usize).saturating_sub(1));
                    let row = match page_of(&e.number) { Some(p) => format!("{}{} {}  p.{}", pad, e.number, t.join(" "), p), None => format!("{}{} {}", pad, e.number, t.join(" ")) };
                    inner.push(self.line(&[], &clip(&row, iw)));
                }
            }
            "glossary" => {
                label = "glossary".to_string();
                tcodes = vec![1, 36];
                for row in self.glossary_rows() {
                    inner.extend(self.wrapped(&[], &row, iw));
                }
            }
            "index" => {
                label = "index".to_string();
                tcodes = vec![1, 36];
                for row in self.index_rows() {
                    inner.push(self.line(&[], &clip(&row, iw)));
                }
            }
            "bibliography" => {
                label = "bibliography".to_string();
                tcodes = vec![1, 36];
                for (i, row) in self.reference_rows().iter().enumerate() {
                    inner.extend(self.wrapped(&[], &format!("[{}] {}", i + 1, row), iw));
                }
            }
            "aside" | "abstract" | "dedication" | "epigraph" | "acknowledgments" | "reference" | "footnote" | "cover" | "title-page" | "copyright" | "preface" | "volume" => {
                label = b.name.clone();
                tcodes = vec![1, 36];
                for g in groups(&self.body(b)) {
                    inner.extend(self.wrapped(&[], &g, iw));
                }
            }
            "quote" => {
                label = b.name.clone();
                tcodes = vec![1, 36];
                let body: Vec<String> = self
                    .body(b)
                    .into_iter()
                    .filter(|l| !l.trim().is_empty())
                    .collect();
                let n = body.len();
                let keep = if n > 1 { n - 1 } else { n };
                for g in groups(&body[..keep]) {
                    inner.extend(self.wrapped(&[], &g, iw));
                }
                if n > 1 {
                    let who = format!("— {}", body[n - 1].trim());
                    inner.push(self.line(&[2], &clip(&who, iw)));
                }
            }
            "definition" | "example" | "exercise" | "claim" | "evidence" | "hypothesis" | "remark" | "callout" | "pin" => {
                let lines = self.body(b);
                let blank = |l: &&String| l.trim().is_empty();
                let mut rest = lines.iter().skip_while(blank);
                let head = rest.next().cloned().unwrap_or_default();
                let tail: Vec<String> = rest.cloned().collect();
                inner.push(self.line(&[1, 36], &clip(head.trim(), iw)));
                tcodes = vec![1, 36];
                for g in groups(&tail) {
                    inner.extend(self.wrapped(&[], &g, iw));
                }
            }
            "list" | "steps" => {
                label = b.name.clone();
                tcodes = vec![1, 36];
                for item in runfile::model_nested_items::nested_items(&self.body(b), b.name == "steps") {
                    let pad = "  ".repeat(item.level);
                    let text = format!("{}{} {}", pad, item.mark, item.text);
                    inner.extend(self.wrapped(&[], &text, iw));
                }
            }
            "formula" => {
                label = "formula".to_string();
                tcodes = vec![1, 36];
                let mut body = self.body(b);
                while body.first().map_or(false, |l| l.trim().is_empty()) {
                    body.remove(0);
                }
                while body.last().map_or(false, |l| l.trim().is_empty()) {
                    body.pop();
                }
                for l in body {
                    let t = l.replace("\t", "    ");
                    inner.push(self.line(&[32], &clip(&t, iw)));
                }
            }
            "space" => {
                let body = self.body(b);
                let first = body.iter().find(|l| !l.trim().is_empty());
                let rows = first
                    .and_then(|l| l.trim().parse::<usize>().ok())
                    .unwrap_or(8).min(60);
                label = format!("space · {} lines", rows);
                tcodes = vec![2];
                for _ in 0..rows {
                    inner.push(self.line(&[], ""));
                }
            }
            "figure" => {
                label = "figure".to_string();
                let cap = decl(b, "caption").unwrap_or_default();
                let mut q: Vec<String> = Vec::new();
                if !cap.is_empty() {
                    let cap = match self.numbers.label_at(b.line) {
                        Some((_, n)) => format!("Figure {}: {}", n, cap),
                        None => format!("Figure: {}", cap),
                    };
                    q.push(cap);
                }
                q.extend(self.body(b));
                for g in groups(&q) {
                    inner.extend(self.wrapped(&[], &g, iw));
                }
            }
            "summary" | "description" | "notes" => {
                label = b.name.clone();
                for g in groups(&self.body(b)) {
                    inner.extend(self.wrapped(&[], &g, iw));
                }
            }
            "identity" | "origin" | "forge" | "stage"
            | "deliver" | "proof" | "needs" => {
                label = b.name.clone();
                let w = (iw as usize).max(1);
                for l in self.body(b) {
                    let c: Vec<char> =
                        l.trim_end().chars().collect();
                    for part in c.chunks(w) {
                        let t: String = part.iter().collect();
                        inner.push(self.line(&[], &t));
                    }
                }
            }
            other => {
                if !runfile::block_registry::is_registered(other) {
                    label = format!("unknown block: {}", other);
                    tcodes = vec![2, 33];
                }
                for g in groups(&self.body(b)) {
                    inner.extend(self.wrapped(&[], &g, iw));
                }
            }
        }
        if b.children.iter().any(|n| matches!(n, Node::Block(_))) {
            // the frame adds its top line, and a blank line goes before the children when there is text above
            let kids_at = at + 1 + inner.len() + if inner.is_empty() { 0 } else { 1 };
            let kids = self.nodes(&b.children, usize::MAX, sec, depth + 1, iw, kids_at);
            if !kids.is_empty() {
                if !inner.is_empty() {
                    inner.push(self.line(&[], ""));
                }
                inner.extend(kids);
            }
        }
        if inner.is_empty() {
            inner.push(self.line(&[], ""));
        }
        let rows = self.rows(b, sec, iw, "");
        if !rows.is_empty() {
            inner.push(divider());
            inner.extend(rows);
        }
        if b.name != "figure" {
            if let Some((kind, n)) = self.numbers.label_at(b.line) {
                label = format!("{} {}", kind, n);
            }
        }
let shown = match self.numbers.block_number_at(b.line) { Some(n) if !is_read() => format!("{} · {}", n, named(b, &label)), _ => named(b, &label) };
        let center = b.name != "code" && b.name != "contents";
        let out = match todo {
            Some(v) => self.todo_side(&shown, &tcodes, inner, width, center, &v),
            None => self.frame(&shown, &tcodes, inner, width, false, center),
        };
        self.note(b, at, 0, width, &out);
        out
    }

    /// Remember one drawn block for the JSON view: where it came from, and where its box landed.
    fn note(&mut self, b: &Block, at: usize, x: usize, w: usize, lines: &[L]) {
        if !self.record {
            return;
        }
        let last = b.span.end.saturating_sub(1).min(self.text.len().saturating_sub(1));
        self.drawn.push(Drawn {
            kind: b.name.clone(),
            start: b.span.start,
            end: b.span.end,
            first_line: self.line_of(b.span.start),
            last_line: self.line_of(last),
            x,
            y: at,
            w: w.max(10),
            h: lines.len(),
        });
    }

    /// Draw a block box with TODO or DONE in its top-right corner and, when there is a description, a tray hung on its bottom edge.
    fn todo_side(&self, label: &str, tcodes: &[u32], inner: Vec<L>, width: usize, center: bool, v: &str) -> Vec<L> {
        let t = v.trim();
        let (first, rest) = match t.split_once(" ") { Some((x, y)) => (x, y.trim()), None => (t, "") };
        let (done, desc) = if first == "done" { (true, rest) } else if first == "open" { (false, rest) } else { (false, t) };
        let badge = if done { "DONE" } else { "TODO" };
        let red: Vec<u32> = if done { vec![] } else { vec![31] };
        let w = width.max(10);
        let mut framed = self.frame(label, tcodes, inner, width, false, center);
        let lab = clip(label, w.saturating_sub(badge.len() + 12));
        let fill = w.saturating_sub(lab.chars().count() + badge.len() + 12);
        let top = format!("{}{}{}{}{}",
            self.sgr(&[2], "╭─┤ "), self.sgr(tcodes, &lab),
            self.sgr(&[2], &format!(" ├{}┤ ", "─".repeat(fill))), self.sgr_todo(&[&[1u32][..], &red[..]].concat(), badge), self.sgr(&[2], " ├─╮"));
        framed[0] = L { s: top, n: w, sep: false };
        if desc.is_empty() {
            return framed;
        }
        framed.pop();
        let mut out = framed;
        let lab2 = format!(" {} ", if done { "DONE" } else { "TODO · open" });
        let fill2 = w.saturating_sub(5 + lab2.chars().count());
        out.push(L { s: self.sgr_todo(&red, &format!("╰─┤{}├{}╯", lab2, "─".repeat(fill2))), n: w, sep: false });
        let tw = w.saturating_sub(4).max(4);
        let mut rows = wrap(desc, tw);
        if rows.is_empty() { rows.push(String::new()); }
        for r in rows {
            let r = clip(&r, tw);
            let pad = tw.saturating_sub(r.chars().count());
            out.push(L { s: format!("{} {}{} {}", self.sgr_todo(&red, "│"), self.sgr_todo(&red, &r), " ".repeat(pad), self.sgr_todo(&red, "│")), n: w, sep: false });
        }
        out.push(L { s: self.sgr_todo(&red, &format!("╰{}╯", "─".repeat(w.saturating_sub(2)))), n: w, sep: false });
        out
    }
}

/// The page drawn as boxes for a terminal of the given width, with colour unless plain and contracts on their blocks when asked.
pub fn render_boxes(text: &str, width: usize, plain: bool, contracts: bool) -> String {
    render_page(text, width, plain, contracts, false).0
}

/// The page drawn as boxes, as JSON: every block with its source range, its box, and its styled runs.
/// The layout is the one `render_boxes` draws, so the two cannot drift.
///
/// The document is `{"blocks":[...],"lines":n}`. A block is
/// `{"index":i,"kind":"name","range":[startByte,endByte],"lines":[firstLine,lastLine],
/// "rect":{"x":x,"y":y,"w":w,"h":h},"spans":[{"text":"...","style":"...","range":[s,e]}]}`:
/// `range` is the parser's span in the file, `lines` the file lines it covers, `rect` the box
/// on the drawn page (y is the first drawn line, 0-based), and a span's `range` is byte offsets
/// into the block's rendered text (its lines joined by a newline, colour codes left out).
/// A style is space-separated words: bold, dim, italic, underline, reverse, color:n, bg:n,
/// fg:n or fg:#rrggbb.
pub fn render_json(text: &str, width: usize, plain: bool, contracts: bool) -> String {
    let (_, page, drawn) = render_page(text, width, plain, contracts, true);
    let blocks = structured(&page, &drawn);
    json_blocks(&blocks, page.len())
}

/// Write one string as a JSON string literal.
fn json_quote(out: &mut String, s: &str) {
    // the common case: nothing JSON must escape, so the whole string goes in one piece
    if s.bytes().all(|b| b >= 0x20 && b != b'"' && b != b'\\') {
        out.push('"');
        out.push_str(s);
        out.push('"');
        return;
    }
    out.push('"');
    let mut start = 0usize;
    for (i, c) in s.char_indices() {
        let esc = match c {
            '"' => "\\\"",
            '\\' => "\\\\",
            '\n' => "\\n",
            '\r' => "\\r",
            '\t' => "\\t",
            c if (c as u32) < 0x20 => "",
            _ => continue,
        };
        out.push_str(&s[start..i]);
        if esc.is_empty() {
            out.push_str("\\u00");
            push_hex2(out, c as u32);
        } else {
            out.push_str(esc);
        }
        start = i + c.len_utf8();
    }
    out.push_str(&s[start..]);
    out.push('"');
}

/// Write a pair [a,b] as JSON.
fn push_pair(out: &mut String, a: usize, b: usize) {
    out.push('[');
    push_num(out, a);
    out.push(',');
    push_num(out, b);
    out.push(']');
}

/// The JSON document of structured blocks and the drawn line count.
fn json_blocks(blocks: &[OutBlock], lines: usize) -> String {
    let room: usize = blocks
        .iter()
        .map(|b| 96 + b.spans.iter().map(|s| s.text.len() + s.style.len() + 40).sum::<usize>())
        .sum();
    let mut out = String::with_capacity(room);
    out.push_str("{\"blocks\":[");
    for (i, b) in blocks.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"index\":");
        push_num(&mut out, b.index);
        out.push_str(",\"kind\":");
        json_quote(&mut out, &b.kind);
        out.push_str(",\"range\":");
        push_pair(&mut out, b.range.0, b.range.1);
        out.push_str(",\"lines\":");
        push_pair(&mut out, b.lines.0, b.lines.1);
        out.push_str(",\"rect\":{\"x\":");
        push_num(&mut out, b.rect.0);
        out.push_str(",\"y\":");
        push_num(&mut out, b.rect.1);
        out.push_str(",\"w\":");
        push_num(&mut out, b.rect.2);
        out.push_str(",\"h\":");
        push_num(&mut out, b.rect.3);
        out.push_str("},\"spans\":[");
        for (k, s) in b.spans.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            out.push_str("{\"text\":");
            json_quote(&mut out, &s.text);
            out.push_str(",\"style\":");
            json_quote(&mut out, &s.style);
            out.push_str(",\"range\":");
            push_pair(&mut out, s.range.0, s.range.1);
            out.push('}');
        }
        out.push_str("]}");
    }
    out.push_str("],\"lines\":");
    push_num(&mut out, lines);
    out.push('}');
    out
}

/// Draw the page once; when `record` is set, keep where every block landed so the JSON view can be built.
fn render_page(text: &str, width: usize, plain: bool, contracts: bool, record: bool) -> (String, Vec<L>, Vec<Drawn>) {
    let reading = is_read();
    let stripped = if reading { strip_hidden(text) } else { String::new() };
    let text: &str = if reading { stripped.as_str() } else { text };
    let contracts = contracts && !reading;
    let tree = parse(&Buffer::from_text(text));
    let mut starts = vec![0usize];
    for (i, _) in text.match_indices("\n") {
        starts.push(i + 1);
    }
    let kind: Option<String> = tree.nodes.iter()
        .find_map(|n| match n { Node::Block(b) if b.name == "title" => Some(b), _ => None })
        .and_then(|t| decl(t, "kind"))
        .and_then(|k| k.split_whitespace().next().map(|s| s.to_string()));
    let mut cs: Vec<Contract> = Vec::new();
    let mut note: Option<String> = None;
    if contracts {
        match &kind {
            None => note = Some("no kind: line, so no contract applies".to_string()),
            Some(k) => match load_contracts(k) {
                None => note = Some("no .runfile folder for this kind up the tree".to_string()),
                Some(c) => {
                    if c.is_empty() {
                        note = Some(format!("no contracts apply to the kind {}", k));
                    } else {
                        cs = c;
                    }
                }
            },
        }
    }
    let mut v = Boxes {
        text: text.to_string(),
        lines: text.split("\n").map(|l| l.to_string()).collect(),
        starts,
        width: width.saturating_sub(2).max(24),
        plain,
        numbers: runfile::numbering::HeadingNumbers::of(&tree),
        seen_title: false,
        problems: Vec::new(),
        cs,
        ok: 0,
        broken: 0,
        open: 0,
        unchecked: 0,
        names: Vec::new(),
        embeds: Vec::new(),
        record,
        drawn: Vec::new(),
    };
    let mut present: Vec<(String, String)> = Vec::new();
    let mut nm: Vec<(String, String, String)> = Vec::new();
    v.collect_names(&tree.nodes, &mut nm);
    v.names = nm;
    v.collect(&tree.nodes, "", &mut present);
    let wd = v.width;
    let page = v.nodes(&tree.nodes, usize::MAX, "", 0, wd, 0);
    let has_title = tree.nodes.iter().any(|n| matches!(n, Node::Block(b) if b.name == "title"));
    if !has_title {
        v.problems.push("line 1: the file has no title block".to_string());
    }
    let cs = std::mem::take(&mut v.cs);
    let mut out = String::new();
    if contracts {
        let missing: Vec<&Contract> = cs.iter()
            .filter(|c| c.section != "*" && !present.iter().any(|(n, s)| *n == c.block && (c.section == "*" || *s == c.section)))
            .collect();
        let iw = wd.saturating_sub(4);
        let mut inner: Vec<L> = Vec::new();
        if let Some(n) = &note {
            inner.extend(v.wrapped(&[2], n, iw));
        } else {
            let head = format!("rules broken: {} · open questions: {} · holding: {} · missing: {}", v.broken, v.open, v.ok, missing.len());
            let codes: Vec<u32> = if v.broken > 0 { vec![1, 31] } else { vec![1, 32] };
            inner.extend(v.wrapped(&codes, &head, iw));
            if v.unchecked > 0 {
                inner.extend(v.wrapped(&[2, 33], &format!("not checked by view: {} (run run check)", v.unchecked), iw));
            }
            if !missing.is_empty() {
                inner.push(divider());
                for c in &missing {
                    let wh = if c.section == "*" { "any section".to_string() } else { format!("section {}", c.section) };
                    let t = if c.rule { format!("{} {}", c.name, c.arg) } else { c.arg.clone() };
                    inner.extend(v.row("- ", &[2], &format!("missing: {} in {}: {}", c.block, wh, t), iw));
                }
            }
        }
        let label = match &kind { Some(k) => format!("CONTRACTS · {}", k), None => "CONTRACTS".to_string() };
        for l in v.frame(&label, &[1, 36], inner, wd, true, true) {
            out.push_str(&l.s);
            out.push_str("\n");
        }
        out.push_str("\n");
    }
    for l in &page {
        out.push_str(&l.s);
        out.push_str("\n");
    }
    if !v.problems.is_empty() {
        let n = v.problems.len();
        out.push_str(&format!("\n{}\n", v.sgr(&[1, 31], &format!("{} problem{} found:", n, if n == 1 { "" } else { "s" }))));
        for p in &v.problems {
            out.push_str(&format!("{}\n", v.sgr(&[31], &format!("  {}", p))));
        }
        out.push_str(&format!("{}\n", v.sgr(&[2], "run: run check FILE   for the full check")));
    }
    (out, page, v.drawn)
}

/// Split one drawn line into runs: the text between SGR codes, with the style each run carries.
/// Styles are interned in `styles`, so a repeated style is named once for the whole page.
fn runs_into(line: &str, styles: &mut StyleTable) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut codes: Vec<u32> = Vec::new();
    let mut raw_at = 0usize;
    let mut text_at = 0usize;
    let mut visible = 0usize;
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 27 && bytes.get(i + 1) == Some(&b'[') {
            if raw_at < i {
                let style = styles.index(&codes);
                out.push(Run { raw: (raw_at, i), at: text_at, style });
            }
            let mut j = i + 2;
            let mut n = 0u32;
            let mut any = false;
            while j < bytes.len() {
                match bytes[j] {
                    b';' => {
                        if any && n != 0 { codes.push(n); } else { codes.clear(); }
                        n = 0;
                        any = false;
                    }
                    b'm' => {
                        if any && n != 0 { codes.push(n); } else { codes.clear(); }
                        break;
                    }
                    c if c.is_ascii_digit() => {
                        n = n * 10 + (c - b'0') as u32;
                        any = true;
                    }
                    _ => {}
                }
                j += 1;
            }
            i = j + 1;
            raw_at = i;
            text_at = visible;
            continue;
        }
        let ch = line[i..].chars().next().unwrap();
        visible += ch.len_utf8();
        i += ch.len_utf8();
    }
    if raw_at < line.len() {
        let style = styles.index(&codes);
        out.push(Run { raw: (raw_at, line.len()), at: text_at, style });
    }
    out
}

/// Write a number in decimal, without the formatting machinery.
fn push_num(out: &mut String, mut n: usize) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    out.push_str(std::str::from_utf8(&buf[i..]).unwrap());
}

/// Write a byte as two hex digits.
fn push_hex2(out: &mut String, n: u32) {
    const H: &[u8; 16] = b"0123456789abcdef";
    out.push(H[((n >> 4) & 15) as usize] as char);
    out.push(H[(n & 15) as usize] as char);
}

/// Write the style words of the SGR codes a run carries into `out`: bold, dim, italic,
/// underline, reverse, color:n for a foreground, bg:n for a background,
/// fg:n (or fg:#rrggbb) for an extended one.
fn style_into(out: &mut String, codes: &[u32]) {
    let mut first = true;
    macro_rules! word {
        ($w:expr) => {{
            if !first {
                out.push(' ');
            }
            first = false;
            out.push_str($w);
        }};
    }
    macro_rules! num {
        ($lead:expr, $n:expr) => {{
            if !first {
                out.push(' ');
            }
            first = false;
            out.push_str($lead);
            push_num(out, $n as usize);
        }};
    }
    let mut i = 0usize;
    while i < codes.len() {
        let c = codes[i];
        match c {
            1 => word!("bold"),
            2 => word!("dim"),
            3 => word!("italic"),
            4 => word!("underline"),
            7 => word!("reverse"),
            30..=37 | 90..=97 => num!("color:", c),
            40..=47 | 100..=107 => num!("bg:", c),
            38 | 48 => {
                let lead = if c == 38 { "fg:" } else { "bg:" };
                if codes.get(i + 1) == Some(&5) {
                    if let Some(n) = codes.get(i + 2) {
                        num!(lead, *n);
                    }
                    i += 2;
                } else if codes.get(i + 1) == Some(&2) {
                    if let (Some(r), Some(g), Some(b)) = (codes.get(i + 2), codes.get(i + 3), codes.get(i + 4)) {
                        if !first {
                            out.push(' ');
                        }
                        first = false;
                        out.push_str(lead);
                        out.push('#');
                        push_hex2(out, *r);
                        push_hex2(out, *g);
                        push_hex2(out, *b);
                    }
                    i += 4;
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// The blocks of a drawn page as data: each one's kind, source range, source lines, box and runs.
/// A block owns the lines of its box that no block nested in it owns, so every drawn line has one owner.
fn structured(page: &[L], drawn: &[Drawn]) -> Vec<OutBlock> {
    let mut order: Vec<usize> = (0..drawn.len()).collect();
    order.sort_by(|&a, &b| drawn[a].y.cmp(&drawn[b].y).then(drawn[b].h.cmp(&drawn[a].h)));
    // a drawn line is split once, not once per box that holds it
    let mut styles = StyleTable::default();
    let parsed: Vec<Vec<Run>> = page.iter().map(|l| runs_into(&l.s, &mut styles)).collect();
    let shown: Vec<usize> = parsed.iter().map(|rs| rs.last().map(|r| r.at + r.raw.1 - r.raw.0).unwrap_or(0)).collect();
    // the innermost box owns each drawn line: the smallest box that covers it claims it first
    let mut owner: Vec<usize> = vec![usize::MAX; page.len()];
    let mut by_size: Vec<usize> = (0..drawn.len()).collect();
    by_size.sort_by_key(|&i| (drawn[i].h, std::cmp::Reverse(drawn[i].y)));
    for &i in &by_size {
        let d = &drawn[i];
        for k in d.y..(d.y + d.h).min(page.len()) {
            if owner[k] == usize::MAX {
                owner[k] = i;
            }
        }
    }
    let mut blocks: Vec<OutBlock> = Vec::new();
    for (index, &i) in order.iter().enumerate() {
        let d = &drawn[i];
        let y0 = d.y.min(page.len());
        let end = (d.y + d.h).min(page.len());
        let mut spans: Vec<OutSpan> = Vec::new();
        let mut at = 0usize;
        for k in y0..end {
            if owner[k] == i {
                for r in &parsed[k] {
                    let start = at + r.at;
                    let text = &page[k].s[r.raw.0..r.raw.1];
                    spans.push(OutSpan {
                        text: text.to_string(),
                        style: styles.text(r.style).to_string(),
                        range: (start, start + text.len()),
                    });
                }
            }
            // the rendered text is the visible text: the SGR codes take no room
            at += shown[k] + 1;
        }
        blocks.push(OutBlock {
            index,
            kind: d.kind.clone(),
            range: (d.start, d.end),
            lines: (d.first_line, d.last_line),
            rect: (d.x, d.y, d.w, d.h),
            spans,
        });
    }
    blocks
}

/// The JSON document of a drawn page: its blocks and the number of drawn lines.
#[cfg(test)]
fn json(page: &[L], drawn: &[Drawn]) -> String {
    let blocks = structured(page, drawn);
    json_blocks(&blocks, page.len())
}

/// The drawing methods that find the answer slots a page lacks.
impl Boxes {
    /// Walk the blocks, collect the answer slots to add, and note stale and retired answers.
    fn fill_walk(&self, ns: &[Node], sec: &str, add: &mut Vec<(usize, String)>, rep: &mut Vec<String>) {
        for n in ns {
            if let Node::Block(b) = n {
                if is_sect(&b.name) {
                    let t = b.children.iter().find_map(|c| match c { Node::Block(t) if t.name == "title" => Some(t), _ => None });
                    let title = t.map(|t| self.text_of(t)).unwrap_or_default();
                    self.fill_walk(&b.children, &title, add, rep);
                    continue;
                }
                if b.name == "answer" {
                    continue;
                }
                sync_marks(self, b, sec, add, rep);
                for c in &self.cs {
                    if c.rule || c.id.is_empty() || c.block != b.name || !(c.section == "*" || c.section == sec) {
                        continue;
                    }
                    let has = b.children.iter().any(|k| matches!(k, Node::Block(a) if a.name == "answer" && decl(a, "for").as_deref() == Some(c.id.as_str())));
                    if has {
                        continue;
                    }
                    if b.name == "code" {
                        rep.push(format!("line {}: code block skipped, question {} needs a person", b.line, c.id));
                        continue;
                    }
                    add.push((self.end_line(b), format!("answer start\nfor: {}\nasked: {}\n\nanswer end", c.id, c.arg)));
                }
                for k in &b.children {
                    if let Node::Block(a) = k {
                        if a.name == "answer" {
                            let id = decl(a, "for").unwrap_or_default();
                            match self.cs.iter().find(|c| !c.rule && c.id == id) {
                                None => rep.push(format!("line {}: RETIRED question {}, answer kept: {}", a.line, id, decl(a, "asked").unwrap_or_default())),
                                Some(c) => {
                                    let saved = decl(a, "asked").unwrap_or_default();
                                    if !saved.is_empty() && saved != c.arg {
                                        rep.push(format!("line {}: STALE answer {}, question now: {}", a.line, id, c.arg));
                                    }
                                }
                            }
                        }
                    }
                }
                self.fill_walk(&b.children, sec, add, rep);
            }
        }
    }
}

fn named(b: &Block, label: &str) -> String {
    match decl(b, "name") {
        Some(n) => n,
        None => label.to_string(),
    }
}

fn is_sect(name: &str) -> bool {
    name == "chapter" || name == "appendix" || name == "part"
}

const NAMELESS: [&str; 3] = ["answer", "contract", "link"];

fn name_words(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .take(3)
        .collect();
    words.join("-")
}

fn name_used(nodes: &[Node], used: &mut Vec<String>) {
    for n in nodes {
        if let Node::Block(b) = n {
            if let Some(x) = decl(b, "name") {
                used.push(x);
            }
            name_used(&b.children, used);
        }
    }
}

fn name_fill(
    v: &Boxes,
    nodes: &[Node],
    used: &mut Vec<String>,
    add: &mut Vec<(usize, String)>,
    rep: &mut Vec<String>,
) {
    for n in nodes {
        if let Node::Block(b) = n {
            let skip = NAMELESS.contains(&b.name.as_str());
            if !skip && decl(b, "name").is_none() {
                let label = if b.name == "chapter" {
                    "section".to_string()
                } else {
                    b.name.clone()
                };
                let src = if b.name == "chapter" {
                    b.children.iter().find_map(|k| match k {
                        Node::Block(x) if x.name == "title" => {
                            Some(v.text_of(x))
                        }
                        _ => None,
                    })
                } else {
                    None
                };
                let src = src.unwrap_or_else(|| v.text_of(b));
                let words = name_words(&src);
                let stem = if words.is_empty() {
                    label
                } else {
                    format!("{}-{}", label, words)
                };
                let mut name = stem.clone();
                let mut n2 = 2;
                while used.contains(&name) {
                    name = format!("{}-{}", stem, n2);
                    n2 += 1;
                }
                used.push(name.clone());
                add.push((b.line + 1, format!("name: {}", name)));
                rep.push(format!("line {}: named {}", b.line, name));
            }
            name_fill(v, &b.children, used, add, rep);
        }
    }
}

const DEL: &str = "\u{1}del";
const SET: &str = "\u{1}set:";

fn sync_marks(
    v: &Boxes,
    b: &Block,
    sec: &str,
    add: &mut Vec<(usize, String)>,
    rep: &mut Vec<String>,
) {
    let kids: Vec<_> = b.children.iter()
        .filter_map(|k| match k {
            Node::Block(x) => Some(x),
            _ => None,
        })
        .collect();
    let find = |s: usize, e: usize, key: &str| {
        (s..=e).find(|n| {
            *n >= 1 && *n <= v.lines.len()
                && v.lines[*n - 1].starts_with(key)
        })
    };
    for c in &v.cs {
        if c.rule || c.id.is_empty() || c.block != b.name {
            continue;
        }
        if !(c.section == "*" || c.section == sec) {
            continue;
        }
        let held = kids.iter().find(|x| {
            x.name == "contract"
                && decl(x, "id").as_deref() == Some(c.id.as_str())
        });
        match held {
            None => {
                let t = vec![
                    "contract start".to_string(),
                    format!("id: {}", c.id),
                    format!("question: {}", c.arg),
                    "contract end".to_string(),
                ];
                add.push((v.end_line(b), t.join("\n")));
            }
            Some(x) => {
                let now = decl(x, "question").unwrap_or_default();
                if now != c.arg {
                    let end = v.end_line(x);
                    if let Some(n) = find(x.line, end, "question:") {
                        let t = format!("{}question: {}", SET, c.arg);
                        add.push((n, t));
                        rep.push(format!(
                            "line {}: contract {} updated",
                            x.line, c.id
                        ));
                    }
                }
            }
        }
    }
    for x in kids.iter().filter(|x| x.name == "contract") {
        let id = decl(x, "id").unwrap_or_default();
        if v.cs.iter().any(|c| !c.rule && c.id == id) {
            continue;
        }
        for n in x.line..=v.end_line(x) {
            add.push((n, DEL.to_string()));
        }
        rep.push(format!("line {}: contract {} removed", x.line, id));
    }
    for a in kids.iter().filter(|x| x.name == "answer") {
        let id = decl(a, "for").unwrap_or_default();
        let saved = decl(a, "asked").unwrap_or_default();
        let want = match v.cs.iter().find(|c| !c.rule && c.id == id) {
            None => Some("retired"),
            Some(c) if !saved.is_empty() && saved != c.arg => Some("stale"),
            Some(_) => None,
        };
        let end = v.end_line(a);
        let cur = find(a.line, end, "state:");
        match (want, cur) {
            (Some(w), Some(n)) => {
                let now = v.lines[n - 1].trim().to_string();
                if now != format!("state: {}", w) {
                    add.push((n, format!("{}state: {}", SET, w)));
                }
            }
            (Some(w), None) => {
                if let Some(n) = find(a.line, end, "asked:") {
                    add.push((n + 1, format!("state: {}", w)));
                }
            }
            (None, Some(n)) => add.push((n, DEL.to_string())),
            (None, None) => {}
        }
    }
}

/// The page with an empty answer slot added under every question that has none, and a report of what was added or needs a person.
pub fn fill_page(text: &str) -> Result<(String, Vec<String>), String> {
    let tree = parse(&Buffer::from_text(text));
    let mut starts = vec![0usize];
    for (i, _) in text.match_indices("\n") {
        starts.push(i + 1);
    }
    let kind: Option<String> = tree.nodes.iter()
        .find_map(|n| match n { Node::Block(b) if b.name == "title" => Some(b), _ => None })
        .and_then(|t| decl(t, "kind"))
        .and_then(|k| k.split_whitespace().next().map(|s| s.to_string()));
    let cs = kind
        .as_ref()
        .and_then(|k| load_contracts(k))
        .unwrap_or_default();
    let v = Boxes {
        text: text.to_string(),
        lines: text.split("\n").map(|l| l.to_string()).collect(),
        starts,
        width: 60,
        plain: true,
        numbers: runfile::numbering::HeadingNumbers::default(),
        seen_title: false,
        problems: Vec::new(),
        cs,
        ok: 0,
        broken: 0,
        open: 0,
        unchecked: 0,
        names: Vec::new(),
        embeds: Vec::new(),
        record: false,
        drawn: Vec::new(),
    };
    let mut add: Vec<(usize, String)> = Vec::new();
    let mut rep: Vec<String> = Vec::new();
    v.fill_walk(&tree.nodes, "", &mut add, &mut rep);
    if kind.is_none() {
        rep.push("no kind: line, so no questions apply".to_string());
    }
    let mut used: Vec<String> = Vec::new();
    name_used(&tree.nodes, &mut used);
    name_fill(&v, &tree.nodes, &mut used, &mut add, &mut rep);
    let mut out: Vec<String> = Vec::new();
    for (i, l) in v.lines.iter().enumerate() {
        let mut line = Some(l.clone());
        for (ln, t) in &add {
            if *ln != i + 1 {
                continue;
            }
            if t == DEL {
                line = None;
            } else if let Some(s) = t.strip_prefix(SET) {
                line = Some(s.to_string());
            } else {
                out.push(t.clone());
            }
        }
        if let Some(s) = line {
            out.push(s);
        }
    }
    let slots = add.iter()
        .filter(|(_, t)| t.starts_with("answer start"))
        .count();
    rep.insert(0, format!("added {} answer slot(s)", slots));
    Ok((out.join("\n"), rep))
}

static EDITION: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn set_edition(on: bool) {
    EDITION.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn edition_on() -> bool {
    EDITION.load(std::sync::atomic::Ordering::Relaxed)
}

static READ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_read(on: bool) { READ.store(on, std::sync::atomic::Ordering::Relaxed); }

fn is_read() -> bool { READ.load(std::sync::atomic::Ordering::Relaxed) }

fn strip_hidden(text: &str) -> String {
    let pinned = if keep() { text.to_string() } else { strip_pins(text) };
    let text = pinned.as_str();
    let hidden = ["comment", "answer", "contract", "mark"];
    let mut out: Vec<&str> = Vec::new();
    let mut skip: Option<String> = None;
    for l in text.split("\n") {
        let t = l.trim();
        if let Some(name) = skip.clone() {
            if t == format!("{} end", name) { skip = None; }
            continue;
        }
        let mut hit = false;
        for h in hidden.iter() {
            if t == format!("{} start", h) { skip = Some(h.to_string()); hit = true; break; }
        }
        if !hit { out.push(l); }
    }
    out.join("\n")
}

static KEEP: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub fn set_keep(on: bool) {
    KEEP.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn keep() -> bool { KEEP.load(std::sync::atomic::Ordering::Relaxed) }

fn pin_hides(lines: &[&str], at: usize) -> bool {
    for l in lines.iter().skip(at + 1).take(3) {
        let w: Vec<&str> = l.split_whitespace().collect();
        if !w.is_empty() && (w[0] == "top" || w[0] == "bottom") {
            return w.contains(&"hide");
        }
    }
    false
}

fn strip_pins(text: &str) -> String {
    let lines: Vec<&str> = text.split("\n").collect();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() == "pin start" && pin_hides(&lines, i) {
            let mut depth = 0;
            while i < lines.len() {
                let t = lines[i].trim();
                if t == "pin start" { depth += 1; }
                if t == "pin end" { depth -= 1; }
                i += 1;
                if depth == 0 { break; }
            }
            continue;
        }
        out.push(lines[i]);
        i += 1;
    }
    out.join("\n")
}

static PAGES: std::sync::Mutex<Vec<(String, usize)>> =
    std::sync::Mutex::new(Vec::new());

pub fn set_pages(pages: Vec<(String, usize)>) {
    if let Ok(mut held) = PAGES.lock() {
        *held = pages;
    }
}

fn page_of(label: &str) -> Option<usize> {
    let held = PAGES.lock().ok()?;
    held.iter().find(|p| p.0 == label).map(|p| p.1)
}

impl Boxes {
    fn label_of(&self, b: &Block) -> String {
        match self.numbers.number_at(b.line) {
            Some(n) => n.to_string(),
            None => match self.numbers.block_number_at(b.line) {
                Some(n) => n.to_string(),
                None => format!("line {}", b.line),
            },
        }
    }

    fn collect_names(&self, ns: &[Node], out: &mut Vec<(String, String, String)>) {
        for n in ns {
            if let Node::Block(b) = n {
                if let Some(nm) = decl(b, "name") {
                    let title = match b.name.as_str() {
                        "chapter" | "appendix" | "part" => b
                            .children
                            .iter()
                            .find_map(|c| match c {
                                Node::Block(t) if t.name == "title" => Some(self.text_of(t)),
                                _ => None,
                            })
                            .unwrap_or_default(),
                        _ => self.text_of(b).chars().take(40).collect(),
                    };
                    out.push((nm.trim().to_string(), self.label_of(b), title));
                }
                self.collect_names(&b.children, out);
            }
        }
    }

    fn walk_terms(
        &self,
        nodes: &[Node],
        terms: &mut std::collections::BTreeMap<String, Vec<String>>,
    ) {
        for n in nodes {
            if let Node::Block(b) = n {
                if let Some(t) = decl(b, "term") {
                    let label = self.label_of(b);
                    for one in t.split(",") {
                        let one = one.trim();
                        if !one.is_empty() {
                            terms.entry(one.to_string()).or_default().push(label.clone());
                        }
                    }
                }
                self.walk_terms(&b.children, terms);
            }
        }
    }

    fn walk_refs(&self, nodes: &[Node], rows: &mut Vec<String>) {
        for n in nodes {
            if let Node::Block(b) = n {
                if b.name == "reference" {
                    rows.push(self.body(b).join(" ").trim().to_string());
                }
                self.walk_refs(&b.children, rows);
            }
        }
    }

    fn walk_defs(
        &self,
        nodes: &[Node],
        rows: &mut std::collections::BTreeMap<String, String>,
    ) {
        for n in nodes {
            if let Node::Block(b) = n {
                if b.name == "definition" {
                    let body = self.body(b);
                    let mut it = body
                        .iter()
                        .filter(|l| !l.trim().is_empty());
                    let term = it
                        .next()
                        .map(|l| l.trim().to_string())
                        .unwrap_or_default();
                    let rest: Vec<String> =
                        it.map(|l| l.trim().to_string()).collect();
                    if !term.is_empty() {
                        rows.insert(term, rest.join(" "));
                    }
                }
                self.walk_defs(&b.children, rows);
            }
        }
    }

    fn glossary_rows(&self) -> Vec<String> {
        let tree = parse(&Buffer::from_text(&self.text));
        let mut rows: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();
        self.walk_defs(&tree.nodes, &mut rows);
        let mut out: Vec<String> = Vec::new();
        for (term, meaning) in rows {
            if meaning.is_empty() {
                out.push(term);
            } else {
                out.push(format!("{}: {}", term, meaning));
            }
        }
        out
    }

    fn index_rows(&self) -> Vec<String> {
        let tree = parse(&Buffer::from_text(&self.text));
        let mut terms: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        self.walk_terms(&tree.nodes, &mut terms);
        let mut rows: Vec<String> = Vec::new();
        for (term, labels) in terms {
            let places: Vec<String> = labels
                .iter()
                .map(|l| match page_of(l) {
                    Some(p) => format!("{} p.{}", l, p),
                    None => l.clone(),
                })
                .collect();
            rows.push(format!("{}  {}", term, places.join(", ")));
        }
        rows
    }

    fn reference_rows(&self) -> Vec<String> {
        let tree = parse(&Buffer::from_text(&self.text));
        let mut rows: Vec<String> = Vec::new();
        self.walk_refs(&tree.nodes, &mut rows);
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A small .run page: a title, a chapter holding a title, a styled paragraph
    // that wraps at the test width, and a list.
    const PAGE: &str = "\
title start
name: sample
kind: default
Sample page
title end
chapter start
title start
Chapter one
title end
paragraph start
style: bold
A short paragraph that wraps at a narrow width because it has many words in it.
paragraph end
list start
one
two
list end
chapter end
";

    fn line_of(text: &str, at: usize) -> usize {
        text[..at].matches('\n').count() + 1
    }

    /// The visible text of drawn lines, joined as the spans' ranges count it.
    fn visible(lines: &[L]) -> String {
        let mut styles = StyleTable::default();
        lines
            .iter()
            .map(|l| {
                runs_into(&l.s, &mut styles)
                    .iter()
                    .map(|r| &l.s[r.raw.0..r.raw.1])
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_json_view_is_the_box_view_as_data() {
        let width = 30;
        let (_, page, drawn) = render_page(PAGE, width, false, false, true);
        let blocks = structured(&page, &drawn);

        // every box drawn, in page order: the title, the chapter, the paragraph, the list
        let kinds: Vec<&str> = blocks.iter().map(|b| b.kind.as_str()).collect();
        assert_eq!(kinds, vec!["title", "chapter", "paragraph", "list"]);
        assert_eq!(blocks.iter().map(|b| b.index).collect::<Vec<_>>(), vec![0, 1, 2, 3]);

        // a block's byte range is the parser's span, and its lines are the file lines it covers
        let paragraph = blocks.iter().find(|b| b.kind == "paragraph").unwrap();
        let start = PAGE.find("paragraph start").unwrap();
        let end = PAGE.find("paragraph end").unwrap() + "paragraph end".len();
        assert_eq!(paragraph.range, (start, end));
        assert_eq!(paragraph.lines, (line_of(PAGE, start), line_of(PAGE, end - 1)));

        // the long paragraph is wrapped, so its box is taller than one line of text plus its frame
        assert_eq!(paragraph.rect.0, 0);
        assert!(paragraph.rect.3 > 3, "the paragraph wraps: {:?}", paragraph.rect);
        // and the chapter's box holds the boxes of the blocks in it
        let chapter = blocks.iter().find(|b| b.kind == "chapter").unwrap();
        assert!(chapter.rect.1 < paragraph.rect.1 && chapter.rect.1 + chapter.rect.3 > paragraph.rect.1 + paragraph.rect.3);

        // every span's range names its text in the block's rendered text
        for b in &blocks {
            let joined = visible(&page[b.rect.1..b.rect.1 + b.rect.3]);
            for s in &b.spans {
                match joined.get(s.range.0..s.range.1) {
                    Some(piece) => assert_eq!(piece, s.text, "span of {} at {:?}: {:?}", b.kind, b.rect, s),
                    None => panic!(
                        "span of {} at {:?} is not on a boundary: {:?} in {:?}",
                        b.kind,
                        b.rect,
                        s,
                        &joined[..s.range.0.min(joined.len()).min(24)]
                    ),
                }
            }
        }

        // the styled paragraph carries a bold run
        assert!(
            paragraph.spans.iter().any(|s| s.style.split_whitespace().any(|t| t == "bold")),
            "the bold paragraph has a bold span: {:?}",
            paragraph.spans.iter().map(|s| &s.style).collect::<Vec<_>>()
        );

        // the JSON document names every block and the drawn line count
        let doc = json(&page, &drawn);
        assert!(doc.starts_with("{\"blocks\":[{\"index\":0,"));
        assert!(doc.ends_with(&format!("],\"lines\":{}}}", page.len())));
        for b in &blocks {
            assert!(doc.contains(&format!("\"kind\":\"{}\"", b.kind)));
        }
    }

    #[test]
    fn the_json_text_rebuilds_the_text_view() {
        let width = 30;
        // draw with style, so the runs are split by the SGR codes the text renderer emits
        let (_, page, drawn) = render_page(PAGE, width, false, false, true);
        let blocks = structured(&page, &drawn);
        let text_view = render_boxes(PAGE, width, true, false);

        // put every span back where its range says, line by line
        let mut rebuilt: Vec<String> = vec![String::new(); page.len()];
        for b in &blocks {
            let joined = visible(&page[b.rect.1..b.rect.1 + b.rect.3]);
            for s in &b.spans {
                let before = &joined[..s.range.0];
                let row = before.matches('\n').count();
                let col = before.rfind('\n').map(|p| s.range.0 - p - 1).unwrap_or(s.range.0);
                let line = &mut rebuilt[b.rect.1 + row];
                assert_eq!(line.len(), col, "runs come in order on line {}", b.rect.1 + row);
                line.push_str(&s.text);
            }
        }
        assert_eq!(rebuilt.join("\n") + "\n", text_view);
    }
}
