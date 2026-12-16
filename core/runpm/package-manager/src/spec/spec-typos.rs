// spec-typos.rs -- edit distance and "did you mean": the text utility
// behind every unknown-key complaint (pure, no I/O).
//
// Split out of spec-read.rs, which did four jobs in one file. This one
// is the bottom of the split: it knows about strings and nothing else,
// and it depends on nothing else in the tree.
//
// The candidate keys arrive as an argument instead of living here. A
// typo helper that also owned the field table would be two jobs in one
// file, and the closed key list would have two possible homes. The key
// table stays in spec-fields.rs, which owns it.

/// Classic edit distance between two strings, counted in characters.
pub fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let la = a.len();
    let lb = b.len();

    let mut prev: Vec<usize> = (0..=lb).collect();
    for i in 1..=la {
        let mut cur = vec![0usize; lb + 1];
        cur[0] = i;
        for j in 1..=lb {
            let substitution = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(substitution);
        }
        prev = cur;
    }
    prev[lb]
}

/// Closest known key within 2 edits, rendered as " (did you mean 'key?)",
/// or an empty string when nothing is close enough.
pub fn suggest_key(keys: &[&str], head: &str) -> String {
    let mut best: Option<&str> = None;
    let mut best_d = 3usize;
    for &k in keys {
        let d = levenshtein(head, k);
        if d < best_d {
            best = Some(k);
            best_d = d;
        }
    }
    match best {
        Some(k) => format!(" (did you mean '{}?)", k),
        None => String::new(),
    }
}
