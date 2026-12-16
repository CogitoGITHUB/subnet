// One job: one replay answer as one line. The Racket side has the answer
// (journal/replay-shared.rkt) and asks the hot path to word it; the two keep
// the same line. Entries arrive as "key<TAB>value" lines, unsorted.

pub fn report(ok: bool, entries: &str) -> String {
    let mut pairs: Vec<(&str, &str)> = entries
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    let joined = pairs
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(" ");
    if ok {
        joined
    } else {
        format!("FAIL {joined}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pairs_are_sorted_by_key() {
        assert_eq!(report(true, "z\t1\na\t2\nm\t3"), "a=2 m=3 z=1");
    }

    #[test]
    fn a_refused_answer_starts_with_fail() {
        assert_eq!(report(false, "what\tnothing to replay"), "FAIL what=nothing to replay");
    }

    #[test]
    fn a_line_without_a_value_is_dropped() {
        assert_eq!(report(true, "ok\t1\nbroken\nx\t2"), "ok=1 x=2");
    }

    #[test]
    fn an_empty_answer_is_an_empty_line() {
        assert_eq!(report(true, ""), "");
        assert_eq!(report(false, ""), "FAIL ");
    }
}
