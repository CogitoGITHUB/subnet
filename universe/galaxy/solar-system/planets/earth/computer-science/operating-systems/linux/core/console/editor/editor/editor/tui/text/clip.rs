// One job: the byte arithmetic of the clipboard. The Racket side keeps the
// session, the ring and the terminal write (tui/text/clip.rkt); this side cuts
// text by byte offsets, counts them and finds a line's bounds. The two keep
// the same offsets, counted in bytes of the UTF-8 text.

/// The first n items.
pub fn first(n: i64, items: &[String]) -> Vec<String> {
    items.iter().take(n.max(0) as usize).cloned().collect()
}

/// The bytes between lo and hi, as text, with a ? for a byte that is not
/// part of a character.
pub fn slice(text: &str, lo: i64, hi: i64) -> String {
    let bs = text.as_bytes();
    let lo = (lo.max(0) as usize).min(bs.len());
    let hi = (hi.max(0) as usize).min(bs.len());
    String::from_utf8_lossy(&bs[lo..hi.max(lo)]).to_string()
}

/// The length of the text in bytes.
pub fn blen(text: &str) -> i64 {
    text.len() as i64
}

/// The byte offsets of the start and the end of the line around byte i.
pub fn line_bounds(text: &str, i: i64) -> (i64, i64) {
    let bs = text.as_bytes();
    let n = bs.len();
    let p = (i.max(0) as usize).min(n);
    let mut start = p;
    while start > 0 && bs[start - 1] != 10 {
        start -= 1;
    }
    let mut end = p;
    while end < n && bs[end] != 10 {
        end += 1;
    }
    (start as i64, end as i64)
}

/// A cursor's head and anchor as an ordered range; a lone head is one byte.
pub fn range(head: i64, anchor: Option<i64>) -> (i64, i64) {
    match anchor {
        Some(a) if a != head => (a.min(head), a.max(head)),
        _ => (head, head),
    }
}
