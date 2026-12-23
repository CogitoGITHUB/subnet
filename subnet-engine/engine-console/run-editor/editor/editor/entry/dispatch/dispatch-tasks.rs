//! The editor's `tasks` and `task` verbs.
//!
//! `tasks` prints the task list; `task` runs the task groups of one file,
//! splitting the remaining words on `--`, and prints the answers.

use std::path::{Path, PathBuf};

/// `print-line`: writes one line to the console.
pub type PrintLine<'a> = &'a mut dyn FnMut(&str);

/// The session `run-tasks` works in: a file and its journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The complete path of the file the tasks run for.
    pub file: PathBuf,
    /// The journal of `file`, as `journal-path-for` finds it.
    pub journal: PathBuf,
}

/// `tasks-verb`: prints the task list, or says the verb takes no arguments.
pub fn tasks_verb(
    args: &[String],
    print_line: PrintLine<'_>,
    task_lines: impl FnOnce() -> Vec<String>,
) {
    if args.is_empty() {
        for line in task_lines() {
            print_line(&line);
        }
    } else {
        print_line("the editor: tasks takes no arguments");
    }
}

/// `task-verb`: runs the task groups of one file and prints the answers.
///
/// `dry_run` is the value the Racket `dry-run?` parameter has while
/// `run-tasks` runs: `true` only when `--dry-run` was given.
pub fn task_verb(
    args: &[String],
    print_line: PrintLine<'_>,
    journal_path_for: impl FnOnce(&Path) -> PathBuf,
    run_tasks: impl FnOnce(&Session, &[Vec<String>], bool) -> Vec<String>,
) {
    if args.is_empty() {
        print_line("the editor: task needs a file");
        return;
    }

    let dry_run = args.iter().any(|arg| arg.as_str() == "--dry-run");
    let words: Vec<String> = if dry_run {
        args.iter()
            .filter(|arg| arg.as_str() != "--dry-run")
            .cloned()
            .collect()
    } else {
        args.to_vec()
    };

    let Some(file_arg) = words.first() else {
        print_line("the editor: task needs a file");
        return;
    };

    // `path->complete-path`: make the path absolute without touching the filesystem.
    let file = std::path::absolute(file_arg).unwrap_or_else(|_| PathBuf::from(file_arg));
    let journal = journal_path_for(&file);
    let session = Session { file, journal };
    let groups = split_runs(&words[1..]);
    let answers = run_tasks(&session, &groups, dry_run);
    for answer in answers {
        print_line(&answer);
    }
}

/// `split-runs`: splits words into runs, each `--` ending a run and empty runs
/// being dropped.
fn split_runs(words: &[String]) -> Vec<Vec<String>> {
    let mut runs = Vec::new();
    let mut current = Vec::new();

    for word in words {
        if word.as_str() == "--" {
            if !current.is_empty() {
                runs.push(std::mem::take(&mut current));
            }
        } else {
            current.push(word.clone());
        }
    }

    if !current.is_empty() {
        runs.push(current);
    }

    runs
}
