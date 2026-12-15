//! One job: the hunks of a file's Git diff, for the gutter.
//!
//! `git diff -U0` writes one header per changed range:
//! `@@ -old-start,old-count +new-start,new-count @@` (a count missing is one).
//! From a header the gutter only needs where the range starts and ends in the
//! new file, and whether it adds, removes or changes lines: a range that adds
//! nothing (`new-count` 0) is a removal, one that removes nothing is an
//! addition, and any other is a change.
//!
//! The diff is read in the file's own directory, so Git answers about the
//! repository the file is in, and only the first 200000 characters are kept.

use std::path::Path;
use std::process::{Command, Stdio};

/// How much of a diff the gutter reads, in characters.
const MOST: usize = 200_000;

/// One changed range of a file: its first line, its last line, and its mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub at: usize,
    pub end: usize,
    pub mark: &'static str,
}

/// The `git diff -U0` of a file, or "" when Git cannot say.
pub fn git_diff(file: &str) -> String {
    let complete = match std::path::absolute(Path::new(file)) {
        Ok(path) => path,
        Err(_) => return String::new(),
    };
    let base = match complete.parent() {
        Some(base) => base.to_path_buf(),
        None => return String::new(),
    };
    let name = match complete.file_name() {
        Some(name) => name.to_os_string(),
        None => return String::new(),
    };
    let ran = Command::new("git")
        .arg("-C")
        .arg(&base)
        .arg("diff")
        .arg("-U0")
        .arg("--no-color")
        .arg("--")
        .arg(&name)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    match ran {
        Ok(out) => String::from_utf8_lossy(&out.stdout).chars().take(MOST).collect(),
        Err(_) => String::new(),
    }
}

/// The first number at the start of the text, and what follows it.
fn number(text: &str) -> Option<(usize, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    if end == 0 {
        return None;
    }
    Some((text[..end].parse().ok()?, &text[end..]))
}

/// The counts and the new start of one `@@ ... @@` header line.
fn header_of(line: &str) -> Option<(usize, usize, usize)> {
    let rest = line.strip_prefix("@@ -")?;
    let (_old_start, rest) = number(rest)?;
    let (old_count, rest) = match rest.strip_prefix(',') {
        Some(after) => number(after)?,
        None => (1, rest),
    };
    let rest = rest.strip_prefix(' ')?;
    let rest = rest.strip_prefix('+')?;
    let (new_start, rest) = number(rest)?;
    let (new_count, rest) = match rest.strip_prefix(',') {
        Some(after) => number(after)?,
        None => (1, rest),
    };
    let _rest = rest.strip_prefix(" @@")?;
    Some((old_count, new_start, new_count))
}

/// The changed ranges of a diff, one per header line.
pub fn parse_hunks(text: &str) -> Vec<Hunk> {
    let mut hunks = Vec::new();
    for line in text.lines() {
        if let Some((old_count, at, new_count)) = header_of(line) {
            let mark = if new_count == 0 {
                "-"
            } else if old_count == 0 {
                "+"
            } else {
                "="
            };
            let end = if new_count == 0 {
                at
            } else {
                at + new_count - 1
            };
            hunks.push(Hunk { at, end, mark });
        }
    }
    hunks
}

/// The hunks of a file's diff, as the gutter keeps them.
pub fn hunks_of(file: &str) -> Vec<Hunk> {
    parse_hunks(&git_diff(file))
}

/// The hunks as one Racket-readable text, so the meaning side can match on
/// the same lists it always had: `((at end "mark") ...)`.
pub fn hunks_text(hunks: &[Hunk]) -> String {
    let rows: Vec<String> = hunks
        .iter()
        .map(|hunk| format!("({} {} {:?})", hunk.at, hunk.end, hunk.mark))
        .collect();
    format!("({})", rows.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunk(at: usize, end: usize, mark: &'static str) -> Hunk {
        Hunk { at, end, mark }
    }

    #[test]
    fn a_header_gives_the_new_range_and_its_mark() {
        let diff = "\
@@ -1,3 +1,4 @@
@@ -10 +20,2 @@
@@ -5,2 +7,0 @@
@@ -8,0 +9,3 @@
";
        assert_eq!(
            parse_hunks(diff),
            vec![
                hunk(1, 4, "="),
                hunk(20, 21, "="),
                hunk(7, 7, "-"),
                hunk(9, 11, "+"),
            ]
        );
    }

    #[test]
    fn a_missing_count_is_one() {
        assert_eq!(parse_hunks("@@ -7 +3 @@\n"), vec![hunk(3, 3, "=")]);
        assert_eq!(parse_hunks("@@ -7,0 +3 @@\n"), vec![hunk(3, 3, "+")]);
    }

    #[test]
    fn only_a_line_that_starts_a_header_counts() {
        let diff = "\
 --- a/notes.txt
 +++ b/notes.txt
-@@ -1 +1 @@
  @@ -2 +2 @@
@@ -4 +4 @@ trailing words
";
        assert_eq!(parse_hunks(diff), vec![hunk(4, 4, "=")]);
    }

    #[test]
    fn a_broken_header_is_no_hunk() {
        for diff in [
            "@@ -1 +1\n",
            "@@ -x +1 @@\n",
            "@@ -1,2 3,4 @@\n",
            "@@ 1 +1 @@\n",
            "@@ -1 +1\n",
            "@@\n",
            "",
        ] {
            assert_eq!(parse_hunks(diff), Vec::new(), "{:?}", diff);
        }
    }

    #[test]
    fn hunks_cross_the_wire_as_racket_lists() {
        assert_eq!(hunks_text(&[]), "()");
        assert_eq!(
            hunks_text(&[hunk(1, 4, "="), hunk(7, 7, "-"), hunk(9, 11, "+")]),
            "((1 4 \"=\") (7 7 \"-\") (9 11 \"+\"))"
        );
    }

    #[test]
    fn no_git_answer_is_the_empty_diff() {
        assert_eq!(git_diff("/no/such/file/anywhere"), "");
        let dir = std::env::temp_dir().join(format!("gutter-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plain.txt");
        std::fs::write(&file, "one\n").unwrap();
        assert_eq!(git_diff(&file.to_string_lossy()), "");
        assert_eq!(hunks_of(&file.to_string_lossy()), Vec::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_changed_line_in_a_repository_is_one_hunk() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("gutter-repo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notes.txt");
        std::fs::write(&file, "one\n").unwrap();
        let git = |args: &[&str]| {
            assert!(Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success());
        };
        git(&["init", "-q"]);
        git(&["add", "notes.txt"]);
        git(&[
            "-c",
            "user.name=gutter",
            "-c",
            "user.email=gutter@example.invalid",
            "commit",
            "-qm",
            "one",
        ]);
        std::fs::write(&file, "two\n").unwrap();
        let diff = git_diff(&file.to_string_lossy());
        assert!(diff.contains("@@"), "{:?}", diff);
        assert_eq!(parse_hunks(&diff), vec![hunk(1, 1, "=")]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
