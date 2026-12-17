//! Code folding, ported from Neovim's `src/nvim/fold.c`.
//!
//! Neovim keeps a window's folds as a tree of `fold_T` ranges (`fd_top`,
//! `fd_len`, `fd_nested`) and computes their levels from a 'foldmethod'.
//! This module keeps the same model flat: a [`Fold`] is a line range at a
//! level, and a fold at level `n` nests inside the fold at level `n - 1`
//! that contains it. The levels come from one of two methods:
//!
//! - [`Method::Indent`]: fold by indentation, like `foldlevelIndent`.
//! - [`Method::Run`]: fold a RUN file by its blocks (`title start` ...
//!   `title end`), the marker method for this editor's own file format.
//!
//! The commands mirror Neovim's `z` commands (`nv_zet`): [`Folds::toggle`]
//! (`za`), [`Folds::close`] (`zc`), [`Folds::open`] (`zo`),
//! [`Folds::open_all`] (`zR`) and [`Folds::close_all`] (`zM`). Which folds
//! are closed is remembered by level and range, so after an edit the folds
//! are recomputed and the ones the edit touched stay closed, as a window's
//! fold flags do in Neovim.

use std::path::Path;

/// The deepest fold Neovim allows (`MAX_LEVEL`).
const MAX_LEVEL: usize = 20;

/// The widest fold column drawn, like a 'foldcolumn' setting.
const MAX_COLUMN: usize = 8;

/// Where fold levels come from, like Neovim's 'foldmethod'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Fold by indentation, like `foldlevelIndent`.
    Indent,
    /// Fold a RUN file by its blocks, like the marker method.
    Run,
}

impl Method {
    /// The method for a file: RUN files fold by block, everything else
    /// by indentation.
    pub fn for_path(path: &Path) -> Self {
        match path.extension().and_then(|extension| extension.to_str()) {
            Some(extension) if extension.eq_ignore_ascii_case("run") => Method::Run,
            _ => Method::Indent,
        }
    }
}

/// One fold: a line range at a nesting level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    /// The nesting depth: 1 is a fold directly in the text.
    pub level: usize,
    /// The first line, 1-based.
    pub start: usize,
    /// The last line, 1-based and inclusive.
    pub end: usize,
}

impl Fold {
    /// Whether `line` sits inside the fold, its first line included.
    pub fn contains(&self, line: usize) -> bool {
        self.start <= line && line <= self.end
    }

    /// Whether `line` is hidden by the fold: inside it, but not its first
    /// line, which stays on screen as the fold's marker.
    pub fn hides(&self, line: usize) -> bool {
        self.start < line && line <= self.end
    }

    /// Whether the two folds share a line.
    pub fn overlaps(&self, other: &Fold) -> bool {
        self.level == other.level && self.start <= other.end && other.start <= self.end
    }
}

/// The folds of one text and which of them are closed.
#[derive(Clone, Debug)]
pub struct Folds {
    method: Method,
    /// The fold level of every line, index 0 being line 1.
    levels: Vec<usize>,
    /// Every fold, ordered by first line and then by level.
    folds: Vec<Fold>,
    /// Whether each fold is closed, parallel to `folds`.
    closed: Vec<bool>,
}

impl Folds {
    /// An empty fold model for a method.
    pub fn new(method: Method) -> Self {
        Folds {
            method,
            levels: Vec::new(),
            folds: Vec::new(),
            closed: Vec::new(),
        }
    }

    /// Recompute the folds from `text`, keeping the folds that were closed
    /// closed where the new ranges overlap the old ones.
    ///
    /// This is `foldUpdate` in Neovim: it runs after every change, so an
    /// edit inside a folded range extends or shrinks the fold instead of
    /// opening it.
    pub fn recompute(&mut self, text: &str) {
        let before: Vec<Fold> = self
            .folds
            .iter()
            .zip(&self.closed)
            .filter(|(_, closed)| **closed)
            .map(|(fold, _)| *fold)
            .collect();

        self.levels = match self.method {
            Method::Indent => indent_levels(text),
            Method::Run => run_levels(text),
        };
        self.folds = build_folds(&self.levels);
        self.closed = self
            .folds
            .iter()
            .map(|fold| before.iter().any(|old| old.overlaps(fold)))
            .collect();
    }

    /// The fold level at `line`, 0 when the line is not in any fold.
    pub fn level_of(&self, line: usize) -> usize {
        self.levels
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(0)
    }

    /// Whether `line` is hidden inside a closed fold.
    pub fn is_hidden(&self, line: usize) -> bool {
        self.folds
            .iter()
            .zip(&self.closed)
            .any(|(fold, closed)| *closed && fold.hides(line))
    }

    /// The lines from `line` on that are on screen, in order.
    pub fn visible_from(&self, line: usize) -> impl Iterator<Item = usize> + '_ {
        (line.max(1)..=self.levels.len()).filter(|line| !self.is_hidden(*line))
    }

    /// The line the cursor belongs on: `line` itself when it is on screen,
    /// else the first line of the closed fold that hides it.
    pub fn cursor_line(&self, line: usize) -> usize {
        match self.outermost_closed_at(line) {
            Some(fold) => fold.start,
            None => line,
        }
    }

    /// The width of the fold column: the deepest fold level, capped.
    pub fn column_width(&self) -> usize {
        self.levels
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
            .min(MAX_COLUMN)
    }

    /// The fold column at `line`, like Neovim's 'foldcolumn': `+` where a
    /// closed fold starts, `-` where an open one starts, and `|` where a
    /// fold continues.
    pub fn fold_column(&self, line: usize) -> String {
        let width = self.column_width();
        let mut column = String::new();
        for level in 1..=self.level_of(line).min(width) {
            let Some(index) = self.containing_at(line, level) else {
                break;
            };
            if self.folds[index].start == line {
                column.push(if self.closed[index] { '+' } else { '-' });
            } else {
                column.push('|');
            }
        }
        column
    }

    /// `za`: open the closed fold at `line`, or close the innermost open
    /// one. Says whether a fold was there.
    pub fn toggle(&mut self, line: usize) -> bool {
        if let Some(index) = self.closed_index_at(line) {
            self.closed[index] = false;
            true
        } else if let Some(index) = self.innermost_index_at(line) {
            self.closed[index] = true;
            true
        } else {
            false
        }
    }

    /// `zc`: close the innermost fold at `line`.
    pub fn close(&mut self, line: usize) -> bool {
        match self.innermost_index_at(line) {
            Some(index) => {
                self.closed[index] = true;
                true
            }
            None => false,
        }
    }

    /// `zo`: open the outermost closed fold at `line`.
    pub fn open(&mut self, line: usize) -> bool {
        match self.closed_index_at(line) {
            Some(index) => {
                self.closed[index] = false;
                true
            }
            None => false,
        }
    }

    /// `zM`: close every fold.
    pub fn close_all(&mut self) {
        self.closed.iter_mut().for_each(|closed| *closed = true);
    }

    /// `zR`: open every fold.
    pub fn open_all(&mut self) {
        self.closed.iter_mut().for_each(|closed| *closed = false);
    }

    /// The fold at `level` containing `line`, if one does.
    fn containing_at(&self, line: usize, level: usize) -> Option<usize> {
        self.folds
            .iter()
            .position(|fold| fold.level == level && fold.contains(line))
    }

    /// The innermost fold containing `line`.
    fn innermost_index_at(&self, line: usize) -> Option<usize> {
        self.folds
            .iter()
            .enumerate()
            .filter(|(_, fold)| fold.contains(line))
            .max_by_key(|(_, fold)| fold.level)
            .map(|(index, _)| index)
    }

    /// The outermost closed fold containing `line`.
    fn outermost_closed_at(&self, line: usize) -> Option<Fold> {
        self.folds
            .iter()
            .zip(&self.closed)
            .filter(|(fold, closed)| **closed && fold.contains(line))
            .map(|(fold, _)| *fold)
            .min_by_key(|fold| fold.level)
    }

    /// The index of the outermost closed fold containing `line`.
    fn closed_index_at(&self, line: usize) -> Option<usize> {
        self.outermost_closed_at(line)
            .and_then(|closed| self.folds.iter().position(|fold| *fold == closed))
    }
}

/// Turn the fold levels of every line into the folds they describe.
///
/// A run of lines at level `n` or deeper is a fold at level `n`, as in
/// Neovim's nested `fd_nested` ranges: a run needs at least two lines, since
/// a fold of one line would hide nothing.
fn build_folds(levels: &[usize]) -> Vec<Fold> {
    let mut folds = Vec::new();
    let deepest = levels.iter().copied().max().unwrap_or(0).min(MAX_LEVEL);
    for level in 1..=deepest {
        let mut line = 1;
        while line <= levels.len() {
            if levels[line - 1] < level {
                line += 1;
                continue;
            }
            let start = line;
            while line <= levels.len() && levels[line - 1] >= level {
                line += 1;
            }
            let end = line - 1;
            if end > start {
                folds.push(Fold { level, start, end });
            }
        }
    }
    folds.sort_by_key(|fold| (fold.start, fold.level));
    folds
}

/// The columns of indentation before the first other character, a tab
/// counting to the next multiple of eight.
fn indent_width(line: &str) -> usize {
    let mut width = 0;
    for ch in line.chars() {
        match ch {
            ' ' => width += 1,
            '\t' => width = (width / 8 + 1) * 8,
            _ => break,
        }
    }
    width
}

/// The fold level of every line by indentation, like `foldlevelIndent`.
///
/// A line's level is its indent divided by the shift width, which is read
/// from the file: the smallest positive indent, so a file indented by two,
/// four or a tab folds by that step. Blank lines and lines starting with
/// `#` do not decide a level ('foldignore'); they take the level of the
/// next line that does.
fn indent_levels(text: &str) -> Vec<usize> {
    let indents: Vec<Option<usize>> = text
        .split('\n')
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                None
            } else {
                Some(indent_width(line))
            }
        })
        .collect();
    let shift_width = indents
        .iter()
        .flatten()
        .copied()
        .filter(|width| *width > 0)
        .min()
        .unwrap_or(8)
        .clamp(1, 8);

    let mut levels: Vec<Option<usize>> = indents
        .iter()
        .map(|indent| indent.map(|width| (width / shift_width).min(MAX_LEVEL)))
        .collect();

    // Undecided lines take the level of the next line that has one, as
    // foldUpdateIEMSRecurse skips over them to find it.
    let mut next = None;
    for level in levels.iter_mut().rev() {
        match *level {
            Some(value) => next = Some(value),
            None => *level = next,
        }
    }
    // Trailing undecided lines belong to the fold above them.
    let mut last = 0;
    levels
        .into_iter()
        .map(|level| {
            last = level.unwrap_or(last);
            last
        })
        .collect()
}

/// The fold level of every line of a RUN file by its blocks.
///
/// A `name start` line opens a block and `name end` closes it, so a block's
/// first line opens the fold and its last line closes it: both delimiters
/// stay on screen when the block is folded. The body of a `code` block is
/// opaque, as the RUN reader treats it, so block lines inside it are text.
fn run_levels(text: &str) -> Vec<usize> {
    let mut levels = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let mut opaque = false;
    for line in text.split('\n') {
        let trimmed = line.trim();
        let start = block_marker(trimmed, "start");
        let end = block_marker(trimmed, "end");
        // A code block's body is opaque, as the RUN reader treats it: only
        // its own `code end` closes it, every other line is plain text.
        if opaque && end.as_deref() != Some("code") {
            levels.push(open.len().min(MAX_LEVEL));
            continue;
        }
        if let Some(name) = start {
            if name == "code" {
                opaque = true;
            }
            open.push(name);
        } else if let Some(name) = end {
            if name == "code" {
                opaque = false;
            }
            if let Some(position) = open.iter().rposition(|open| *open == name) {
                open.truncate(position);
            }
        }
        levels.push(open.len().min(MAX_LEVEL));
    }
    levels
}

/// The block name when `line` is exactly `name start` or `name end`.
fn block_marker(line: &str, word: &str) -> Option<String> {
    let mut parts = line.split_whitespace();
    let name = parts.next()?;
    if parts.next()? != word || parts.next().is_some() {
        return None;
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return None;
    }
    Some(name.to_string())
}
