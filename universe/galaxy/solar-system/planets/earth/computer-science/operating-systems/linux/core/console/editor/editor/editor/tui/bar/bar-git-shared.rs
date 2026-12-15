// One job: what the git row says. The Racket side runs git and keeps the
// boxes and the refresh thread (tui/bar/bar-git-shared.rkt); this side reads
// the porcelain text and words the row. The two keep the same fields:
// branch, changed, ahead, behind, commit, staged, unstaged, insertions,
// deletions - one per line of the row text.

pub fn branch_of(head: &str) -> String {
    let mut rest = head.strip_prefix("## ").unwrap_or(head);
    for prefix in ["No commits yet on ", "Initial commit on "] {
        if let Some(after) = rest.strip_prefix(prefix) {
            rest = after;
        }
    }
    rest.chars()
        .take_while(|&c| c != '.' && c != ' ')
        .collect()
}

fn number_after(head: &str, word: &str) -> i64 {
    head.find(word)
        .and_then(|i| {
            let rest = &head[i + word.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse().ok()
        })
        .unwrap_or(0)
}

/// The porcelain status and the one-line log, as the row's nine fields.
pub fn facts(status: &str, log: &str) -> String {
    let mut st: Vec<&str> = status.split('\n').collect();
    while st.last() == Some(&"") {
        st.pop();
    }
    let head = st.first().copied().unwrap_or("");
    if !head.starts_with("## ") {
        return "no repository".to_string();
    }
    let changed = st.len() as i64 - 1;
    let lines = if st.is_empty() { &st[..] } else { &st[1..] };
    let staged = lines
        .iter()
        .filter(|l| l.len() > 1 && !matches!(l.chars().next(), Some(' ') | Some('?')))
        .count() as i64;
    let unstaged = lines
        .iter()
        .filter(|l| l.len() > 1 && !matches!(l.chars().nth(1), Some(' ') | Some('?')))
        .count() as i64;
    [
        branch_of(head),
        changed.to_string(),
        number_after(head, "ahead ").to_string(),
        number_after(head, "behind ").to_string(),
        log.trim().to_string(),
        staged.to_string(),
        unstaged.to_string(),
        "0".to_string(),
        "0".to_string(),
    ]
    .join("\n")
}

fn parts_of(row: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = row.split('\n').collect();
    if parts.len() == 9 {
        Some(parts)
    } else {
        None
    }
}

/// The row as the bar shows it, or "reading git" before the first answer.
pub fn text(row: &str) -> String {
    if row.is_empty() {
        return "reading git".to_string();
    }
    let Some(parts) = parts_of(row) else {
        return row.to_string();
    };
    let num = |i: usize| parts[i].parse::<i64>().unwrap_or(0);
    let mut pieces: Vec<String> = vec![parts[0].to_string()];
    pieces.push(if num(1) == 0 {
        "clean".to_string()
    } else {
        format!("{} changed", num(1))
    });
    if num(5) > 0 {
        pieces.push(format!("{} staged", num(5)));
    }
    if num(6) > 0 {
        pieces.push(format!("{} unstaged", num(6)));
    }
    if num(7) > 0 || num(8) > 0 {
        pieces.push(format!("+{} -{}", num(7), num(8)));
    }
    if num(2) > 0 {
        pieces.push(format!("{} ahead", num(2)));
    }
    if num(3) > 0 {
        pieces.push(format!("{} behind", num(3)));
    }
    if !parts[4].is_empty() {
        pieces.push(parts[4].to_string());
    }
    pieces.join("  ")
}

/// The row cut to a few letters for the narrow bar.
pub fn letters(row: &str) -> String {
    if row.is_empty() {
        return "git".to_string();
    }
    let Some(parts) = parts_of(row) else {
        return "none".to_string();
    };
    let changed = parts[1].parse::<i64>().unwrap_or(0);
    format!(
        "{}{}",
        parts[0],
        if changed == 0 {
            String::new()
        } else {
            format!("~~{changed}")
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: &str = "## main...origin/main [ahead 2, behind 1]\nM  a.rs\n M b.rs\n?? c.rs\n";

    #[test]
    fn the_branch_stops_at_a_dot_or_a_space() {
        assert_eq!(branch_of("## main...origin/main [ahead 2]"), "main");
        assert_eq!(branch_of("## No commits yet on work.two"), "work");
    }

    #[test]
    fn the_fields_come_from_the_porcelain_text() {
        let row = facts(STATUS, " abc123  a subject \n");
        assert_eq!(
            row,
            "main\n3\n2\n1\nabc123  a subject\n1\n1\n0\n0"
        );
    }

    #[test]
    fn no_repository_is_a_string_row() {
        let row = facts("fatal: not a git repository\n", "");
        assert_eq!(row, "no repository");
        assert_eq!(text(&row), "no repository");
        assert_eq!(letters(&row), "none");
    }

    #[test]
    fn the_text_says_each_part_that_counts() {
        let row = "main\n3\n2\n1\nabc123  a subject\n1\n1\n0\n0";
        assert_eq!(
            text(row),
            "main  3 changed  1 staged  1 unstaged  2 ahead  1 behind  abc123  a subject"
        );
        assert_eq!(text("main\n0\n0\n0\n\n0\n0\n0\n0"), "main  clean");
    }

    #[test]
    fn before_the_first_answer_it_reads() {
        assert_eq!(text(""), "reading git");
        assert_eq!(letters(""), "git");
    }

    #[test]
    fn the_letters_count_the_changes() {
        assert_eq!(letters(&facts(STATUS, "")), "main~~3");
        assert_eq!(letters("main\n0\n0\n0\n\n0\n0\n0\n0"), "main");
    }
}
