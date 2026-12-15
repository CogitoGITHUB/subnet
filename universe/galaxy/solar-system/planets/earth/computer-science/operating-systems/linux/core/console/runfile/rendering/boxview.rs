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
    fn embedded(&mut self, target: &str, width: usize) -> Option<Vec<L>> {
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
        Some(self.draw(found, "", 0, width))
    }

    /// Draw a run of nodes as stacked boxes; the node that starts at byte skip is left out.
    fn nodes(&mut self, ns: &[Node], skip: usize, sec: &str, depth: usize, width: usize) -> Vec<L> {
        let mut out: Vec<L> = Vec::new();
        for n in ns {
            match n {
                Node::Block(b) => {
                    if b.span.start == skip {
                        continue;
                    }
                    let aside = b.name == "aside";
                    let w2 = if aside { width.saturating_sub(4) } else { width };
                    let mut one = self.draw(b, sec, depth, w2);
                    if aside {
                        for l in one.iter_mut() {
                            l.s = format!("  {}  ", l.s);
                            l.n += 4;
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
                    if depth == 0 && !out.is_empty() && !aside {
                        out.push(self.line(&[], ""));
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
    fn section(&mut self, b: &Block, depth: usize, width: usize) -> Vec<L> {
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
        let kids = self.nodes(&b.children, skip, &ttext, dk, iw);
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
    fn draw(&mut self, b: &Block, sec: &str, depth: usize, width: usize) -> Vec<L> {
        let todo = decl(b, "todo");
        let iw = width.saturating_sub(4);
        let mut inner: Vec<L> = Vec::new();
        let mut label = b.name.clone();
        let mut tcodes: Vec<u32> =
            runfile::block_registry::style_codes(&b.name).unwrap_or_else(|| vec![1]);
        match b.name.as_str() {
            "chapter" | "appendix" | "part" => {
                return self.section(b, depth, width);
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
                        let out = self.embedded(&name, iw);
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
                let mut n = 0;
                for l in self.body(b) {
                    if l.trim().is_empty() { continue; }
                    n += 1;
                    let mark = if b.name == "steps" {
                        format!("{}.", n)
                    } else {
                        "•".to_string()
                    };
                    let item = format!("{} {}", mark, l.trim());
                    inner.extend(self.wrapped(&[], &item, iw));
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
            let kids = self.nodes(&b.children, usize::MAX, sec, depth + 1, iw);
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
        match todo {
            Some(v) => self.todo_side(&shown, &tcodes, inner, width, center, &v),
            None => self.frame(&shown, &tcodes, inner, width, false, center),
        }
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
    };
    let mut present: Vec<(String, String)> = Vec::new();
    let mut nm: Vec<(String, String, String)> = Vec::new();
    v.collect_names(&tree.nodes, &mut nm);
    v.names = nm;
    v.collect(&tree.nodes, "", &mut present);
    let wd = v.width;
    let page = v.nodes(&tree.nodes, usize::MAX, "", 0, wd);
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
    out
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
