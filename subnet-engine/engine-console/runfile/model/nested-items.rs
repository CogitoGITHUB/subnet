//! One job: the items of a list or steps block, nested by indentation.
//!
//! A line indented more than the one before it is a sub-item, at any depth.
//! Steps are numbered by their path (1. 1.1. 1.2. 2.) and a list marks each
//! depth with its own bullet, so a step holds its own sub-steps and an item
//! holds sub-items.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub level: usize,
    pub mark: String,
    pub text: String,
}

const BULLETS: [&str; 4] = ["•", "◦", "▪", "·"];

/// Nest the lines by their indentation. Tabs count as four spaces.
pub fn nested_items(lines: &[String], numbered: bool) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    let mut levels: Vec<usize> = Vec::new();
    let mut counters: Vec<u32> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let expanded = line.replace('\t', "    ");
        let indent = expanded.len() - expanded.trim_start().len();
        while levels.last().map_or(false, |last| indent < *last) {
            levels.pop();
            counters.pop();
        }
        if levels.last().map_or(true, |last| indent > *last) {
            levels.push(indent);
            counters.push(0);
        }
        let level = levels.len() - 1;
        counters[level] += 1;
        counters.truncate(level + 1);
        let mark = if numbered {
            let parts: Vec<String> = counters.iter().map(|c| c.to_string()).collect();
            format!("{}.", parts.join("."))
        } else {
            BULLETS[level.min(BULLETS.len() - 1)].to_string()
        };
        out.push(Item {
            level,
            mark,
            text: expanded.trim().to_string(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(String::from).collect()
    }

    #[test]
    fn steps_number_by_path() {
        let items = nested_items(&lines("wake\n  drink water\n  stretch\nwalk"), true);
        let shown: Vec<String> = items
            .iter()
            .map(|i| format!("{} {} {}", i.level, i.mark, i.text))
            .collect();
        assert_eq!(
            shown,
            vec![
                "0 1. wake",
                "1 1.1. drink water",
                "1 1.2. stretch",
                "0 2. walk",
            ]
        );
    }

    #[test]
    fn a_list_changes_its_bullet_per_depth() {
        let items = nested_items(&lines("one\n  two\n    three"), false);
        let marks: Vec<&str> = items.iter().map(|i| i.mark.as_str()).collect();
        assert_eq!(marks, vec!["•", "◦", "▪"]);
        assert_eq!(items[2].level, 2);
    }

    #[test]
    fn a_tab_is_an_indent() {
        let items = nested_items(&lines("top\n\tchild"), false);
        assert_eq!(items[1].level, 1);
    }

    #[test]
    fn empty_lines_are_skipped() {
        let items = nested_items(&lines("one\n\n\ntwo"), false);
        assert_eq!(items.len(), 2);
    }
}
