// One job: the text of the task list. The Racket side keeps the task table
// and the side effects (commands/tasks.rkt); this side reads the doc comments
// above a definition, words a task line and the unknown-task message. The two
// keep the same strings.

/// The `;;` comment lines just above `(define (name `, joined, if any.
pub fn doc_line(source: &str, name: &str) -> Option<String> {
    let lines: Vec<&str> = source.split('\n').collect();
    let wanted = format!("(define ({name} ");
    let index = lines.iter().position(|line| line.starts_with(&wanted))?;
    let mut parts: Vec<String> = Vec::new();
    let mut at = index as i64 - 1;
    while at >= 0 {
        let line = lines[at as usize];
        if let Some(rest) = line.strip_prefix(";;") {
            parts.insert(0, rest.trim().to_string());
            at -= 1;
        } else {
            break;
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

/// One line of the task list.
pub fn task_line(name: &str, doc: Option<&str>) -> String {
    format!("{name} — {}", doc.unwrap_or("no doc line"))
}

/// What a request for an unknown task says.
pub fn no_task(name: &str, names: &[&str]) -> String {
    format!(
        "there is no task named {name}; ask for one of: {}",
        names.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "#lang racket/base\n\n;; One job: say a thing.\n;; Two lines.\n(define (say session args) (void))\n\n(define (silent) (void))\n";

    #[test]
    fn the_doc_lines_above_a_definition_are_joined() {
        assert_eq!(doc_line(SOURCE, "say"), Some("One job: say a thing. Two lines.".to_string()));
    }

    #[test]
    fn a_definition_without_comments_has_no_doc() {
        assert_eq!(doc_line(SOURCE, "silent"), None);
    }

    #[test]
    fn an_unknown_name_has_no_doc() {
        assert_eq!(doc_line(SOURCE, "missing"), None);
    }

    #[test]
    fn the_task_line_falls_back_to_no_doc_line() {
        assert_eq!(task_line("say", Some("One job")), "say — One job");
        assert_eq!(task_line("silent", None), "silent — no doc line");
    }

    #[test]
    fn the_unknown_task_message_lists_the_names() {
        assert_eq!(
            no_task("x", &["insert", "say"]),
            "there is no task named x; ask for one of: insert, say"
        );
    }
}
