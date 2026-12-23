//! The change an agent proposes, as a diff the user approves.
//!
//! A [`Diff`] is the text before and the text after: the agent's edit is shown
//! line by line and is never written into the document unless the user
//! approves it. [`Diff::apply`] is the only way the change reaches the text,
//! and it refuses when the document no longer holds the text the diff was made
//! against.

/// One line of a diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// The line is in both texts.
    Same,
    /// The line is only in the text before.
    Removed,
    /// The line is only in the text after.
    Added,
}

/// One line of a diff, with its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
}

impl DiffLine {
    /// The line as it is shown: a sign, then the text.
    pub fn rendered(&self) -> String {
        let sign = match self.kind {
            LineKind::Same => ' ',
            LineKind::Removed => '-',
            LineKind::Added => '+',
        };
        format!("{sign}{}", self.text)
    }
}

/// Why a diff could not be applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffError {
    /// The document no longer holds the text the diff was made against.
    Stale,
    /// The diff says nothing.
    Empty,
}

impl std::fmt::Display for DiffError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiffError::Stale => formatter.write_str(
                "the document changed since the diff was made: the old text is no longer there",
            ),
            DiffError::Empty => formatter.write_str("the diff says nothing"),
        }
    }
}

impl std::error::Error for DiffError {}

/// A proposed change: the text before, the text after, and what it is called.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Diff {
    pub label: String,
    pub before: String,
    pub after: String,
}

impl Diff {
    pub fn new(label: impl Into<String>, before: impl Into<String>, after: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            before: before.into(),
            after: after.into(),
        }
    }

    /// Whether the diff changes anything at all.
    pub fn is_empty(&self) -> bool {
        self.before == self.after
    }

    /// The lines removed and added, counted.
    pub fn counts(&self) -> (usize, usize) {
        let mut removed = 0;
        let mut added = 0;
        for line in self.lines() {
            match line.kind {
                LineKind::Removed => removed += 1,
                LineKind::Added => added += 1,
                LineKind::Same => {}
            }
        }
        (removed, added)
    }

    /// The diff line by line: the longest common run of lines stays, the rest
    /// is removed and added.
    pub fn lines(&self) -> Vec<DiffLine> {
        let before: Vec<&str> = self.before.lines().collect();
        let after: Vec<&str> = self.after.lines().collect();
        let common = common_lengths(&before, &after);
        let mut lines = Vec::new();
        let (mut i, mut j) = (0, 0);
        while i < before.len() && j < after.len() {
            if before[i] == after[j] {
                lines.push(DiffLine {
                    kind: LineKind::Same,
                    text: before[i].to_string(),
                });
                i += 1;
                j += 1;
            } else if common[i + 1][j] >= common[i][j + 1] {
                lines.push(DiffLine {
                    kind: LineKind::Removed,
                    text: before[i].to_string(),
                });
                i += 1;
            } else {
                lines.push(DiffLine {
                    kind: LineKind::Added,
                    text: after[j].to_string(),
                });
                j += 1;
            }
        }
        while i < before.len() {
            lines.push(DiffLine {
                kind: LineKind::Removed,
                text: before[i].to_string(),
            });
            i += 1;
        }
        while j < after.len() {
            lines.push(DiffLine {
                kind: LineKind::Added,
                text: after[j].to_string(),
            });
            j += 1;
        }
        lines
    }

    /// The document with the change made.
    ///
    /// The old text is replaced where it sits; a diff that only adds text
    /// appends it when there is nothing to replace it. It refuses when the
    /// old text is not in the document: the diff was made against another
    /// version, and guessing where it goes would corrupt the page.
    pub fn apply(&self, document: &str) -> Result<String, DiffError> {
        if self.is_empty() {
            return Err(DiffError::Empty);
        }
        if self.before.is_empty() {
            let mut out = document.to_string();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&self.after);
            return Ok(out);
        }
        match find_at_line(document, &self.before) {
            Some(at) => {
                let mut out = String::with_capacity(document.len() + self.after.len());
                out.push_str(&document[..at]);
                out.push_str(&self.after);
                out.push_str(&document[at + self.before.len()..]);
                Ok(out)
            }
            None => Err(DiffError::Stale),
        }
    }
}

/// Where `needle` sits in `document` as whole lines, if it does.
///
/// A match inside a line is not the text the diff was made against: an edit
/// of "two" must not land on the middle of "twofold".
fn find_at_line(document: &str, needle: &str) -> Option<usize> {
    let mut from = 0;
    while from <= document.len() {
        let offset = document[from..].find(needle)?;
        let at = from + offset;
        let end = at + needle.len();
        let starts_line = at == 0 || document[..at].ends_with('\n');
        let ends_line = needle.ends_with('\n')
            || end == document.len()
            || document[end..].starts_with('\n');
        if starts_line && ends_line {
            return Some(at);
        }
        // Move to the next line, never into the middle of a character.
        from = document[at..]
            .find('\n')
            .map(|next| at + next + 1)
            .unwrap_or(document.len() + 1);
    }
    None
}

/// `common[i][j]`: the length of the longest common run of `before[i..]` and
/// `after[j..]`.
fn common_lengths(before: &[&str], after: &[&str]) -> Vec<Vec<usize>> {
    let mut common = vec![vec![0; after.len() + 1]; before.len() + 1];
    for i in (0..before.len()).rev() {
        for j in (0..after.len()).rev() {
            common[i][j] = if before[i] == after[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    common
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_keeps_the_common_lines_and_marks_the_rest() {
        let diff = Diff::new("page", "one\ntwo\nthree", "one\nTWO\nthree");
        let lines: Vec<String> = diff.lines().iter().map(DiffLine::rendered).collect();
        assert_eq!(lines, vec![" one", "-two", "+TWO", " three"]);
        assert_eq!(diff.counts(), (1, 1));
    }

    #[test]
    fn an_added_line_is_only_added() {
        let diff = Diff::new("page", "one", "one\ntwo");
        let lines: Vec<String> = diff.lines().iter().map(DiffLine::rendered).collect();
        assert_eq!(lines, vec![" one", "+two"]);
    }

    #[test]
    fn apply_replaces_the_old_text() {
        let document = "head\none\ntwo\nthree\ntail\n";
        let diff = Diff::new("page", "two", "TWO");
        assert_eq!(
            diff.apply(document).unwrap(),
            "head\none\nTWO\nthree\ntail\n"
        );
    }

    #[test]
    fn apply_matches_whole_lines_not_a_word_inside_one() {
        let document = "twofold\nhead\ntwo\n";
        let diff = Diff::new("page", "two", "TWO");
        assert_eq!(diff.apply(document).unwrap(), "twofold\nhead\nTWO\n");
    }

    #[test]
    fn apply_refuses_a_stale_diff() {
        let diff = Diff::new("page", "gone", "new");
        assert_eq!(diff.apply("the page moved on"), Err(DiffError::Stale));
    }

    #[test]
    fn apply_refuses_an_empty_diff() {
        let diff = Diff::new("page", "same", "same");
        assert_eq!(diff.apply("same"), Err(DiffError::Empty));
    }

    #[test]
    fn a_pure_addition_appends() {
        let diff = Diff::new("page", "", "a new block");
        assert_eq!(diff.apply("the page\n").unwrap(), "the page\na new block");
    }
}
