//! One job: where a cursor may go in a byte string of text.
//!
//! The text is UTF-8, so an index may land inside a character: a byte that
//! continues a multi-byte character (10xxxxxx) is never a place to stop.
//! Every motion here steps over those bytes, the line motions keep to one
//! line, and a column counts characters, not bytes.

/// Whether a byte continues a multi-byte character (10xxxxxx).
pub fn multi_cont(b: u8) -> bool {
    b & 192 == 128
}

/// The nearest index at or before `i` that starts a character: the index
/// just before `i`, walked back over continuation bytes.
pub fn multi_left(bs: &[u8], i: usize) -> usize {
    let mut j = i.min(bs.len()).saturating_sub(1);
    loop {
        if j > 0 && multi_cont(bs[j]) {
            j -= 1;
        } else {
            return j;
        }
    }
}

/// The nearest index at or after `i` that starts a character: the index
/// just after `i`, walked on over continuation bytes.
pub fn multi_right(bs: &[u8], i: usize) -> usize {
    let n = bs.len();
    let mut j = i.saturating_add(1).min(n);
    loop {
        if j < n && multi_cont(bs[j]) {
            j += 1;
        } else {
            return j;
        }
    }
}

/// The first index of the line that holds `i`.
pub fn multi_line_start(bs: &[u8], i: usize) -> usize {
    let mut j = i.min(bs.len());
    loop {
        if j == 0 || bs[j - 1] == 10 {
            return j;
        }
        j -= 1;
    }
}

/// The index of the newline that ends the line holding `i`, or the length
/// when the line is the last one.
pub fn multi_line_end(bs: &[u8], i: usize) -> usize {
    let n = bs.len();
    let mut j = i.min(n);
    loop {
        if j >= n || bs[j] == 10 {
            return j;
        }
        j += 1;
    }
}

/// The column of `i`: how many characters stand between the line start and
/// `i`, counting a multi-byte character once.
pub fn multi_col(bs: &[u8], i: usize) -> usize {
    let start = multi_line_start(bs, i);
    let end = i.min(bs.len());
    let mut column = 0;
    let mut k = start;
    while k < end {
        if !multi_cont(bs[k]) {
            column += 1;
        }
        k += 1;
    }
    column
}

/// The index in the line `ls..le` at column `c`, or the line end when the
/// line is shorter than that.
pub fn multi_at_col(bs: &[u8], ls: usize, le: usize, c: usize) -> usize {
    let mut j = ls;
    let mut k = 0;
    loop {
        if j >= le || k >= c {
            return j;
        }
        j = multi_right(bs, j);
        k += 1;
    }
}

/// The index one line up, at the same column; `i` itself on the first line.
pub fn multi_up(bs: &[u8], i: usize) -> usize {
    let ls = multi_line_start(bs, i);
    if ls == 0 {
        return i;
    }
    let pe = ls - 1;
    let ps = multi_line_start(bs, pe);
    multi_at_col(bs, ps, pe, multi_col(bs, i))
}

/// The index one line down, at the same column; `i` itself on the last line.
pub fn multi_down(bs: &[u8], i: usize) -> usize {
    let le = multi_line_end(bs, i);
    let n = bs.len();
    if le >= n {
        return i;
    }
    let ns = le + 1;
    let ne = multi_line_end(bs, ns);
    multi_at_col(bs, ns, ne, multi_col(bs, i))
}

/// Whether a byte is part of a word: a digit, a letter, "_", or any byte of
/// a non-ASCII character.
pub fn multi_word(b: u8) -> bool {
    (48..=57).contains(&b)
        || (65..=90).contains(&b)
        || (97..=122).contains(&b)
        || b == 95
        || b >= 128
}

/// The end of the word at or after `i`, else the next word's end, else the
/// text's end.
pub fn multi_word_fwd(bs: &[u8], i: usize) -> usize {
    let n = bs.len();
    let mut j = i.min(n);
    loop {
        if j >= n {
            return n;
        }
        if multi_word(bs[j]) {
            let mut k = j;
            while k < n && multi_word(bs[k]) {
                k += 1;
            }
            return k;
        }
        j += 1;
    }
}

/// The start of the word at or before `i`, else the previous word's start,
/// else 0.
pub fn multi_word_back(bs: &[u8], i: usize) -> usize {
    let mut j = i.min(bs.len());
    loop {
        if j == 0 {
            return 0;
        }
        if multi_word(bs[j - 1]) {
            let mut k = j;
            while k > 0 && multi_word(bs[k - 1]) {
                k -= 1;
            }
            return k;
        }
        j -= 1;
    }
}

/// The word around `i` as (start, end): the run of word bytes that touches
/// `i` from either side.
pub fn multi_word_at(bs: &[u8], i: usize) -> (usize, usize) {
    let n = bs.len();
    let p = i.min(n);
    let mut a = p;
    while a > 0 && multi_word(bs[a - 1]) {
        a -= 1;
    }
    let mut b = p;
    while b < n && multi_word(bs[b]) {
        b += 1;
    }
    (a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_continuation_byte_is_the_one_that_carries_10() {
        assert!(multi_cont(0x80));
        assert!(multi_cont(0xa9));
        assert!(multi_cont(0xbf));
        assert!(!multi_cont(0x00));
        assert!(!multi_cont(b'a'));
        assert!(!multi_cont(0xc3));
        assert!(!multi_cont(0xff));
    }

    #[test]
    fn left_and_right_stop_on_character_starts() {
        // "aé": a, then the two bytes of é.
        let text = "aé".as_bytes();
        assert_eq!(multi_left(text, 3), 1);
        assert_eq!(multi_left(text, 2), 1);
        assert_eq!(multi_left(text, 1), 0);
        assert_eq!(multi_left(text, 0), 0);
        assert_eq!(multi_left(text, 99), 1);
        assert_eq!(multi_right(text, 0), 1);
        assert_eq!(multi_right(text, 1), 3);
        assert_eq!(multi_right(text, 2), 3);
        assert_eq!(multi_right(text, 3), 3);
        assert_eq!(multi_right(text, 99), 3);
    }

    #[test]
    fn a_line_runs_between_newlines() {
        let text = "ab\ncd".as_bytes();
        assert_eq!(multi_line_start(text, 0), 0);
        assert_eq!(multi_line_start(text, 2), 0);
        assert_eq!(multi_line_start(text, 3), 3);
        assert_eq!(multi_line_start(text, 5), 3);
        assert_eq!(multi_line_start(text, 99), 3);
        assert_eq!(multi_line_end(text, 0), 2);
        assert_eq!(multi_line_end(text, 3), 5);
        assert_eq!(multi_line_end(text, 5), 5);
        assert_eq!(multi_line_end(text, 99), 5);
    }

    #[test]
    fn a_column_counts_characters_not_bytes() {
        // "aé\nb": a, the two bytes of é, a newline, b.
        let text = "aé\nb".as_bytes();
        assert_eq!(multi_col(text, 0), 0);
        assert_eq!(multi_col(text, 1), 1);
        assert_eq!(multi_col(text, 2), 2);
        assert_eq!(multi_col(text, 3), 2);
        assert_eq!(multi_col(text, 4), 0);
    }

    #[test]
    fn at_col_walks_whole_characters() {
        let text = "éé".as_bytes();
        assert_eq!(multi_at_col(text, 0, 4, 0), 0);
        assert_eq!(multi_at_col(text, 0, 4, 1), 2);
        assert_eq!(multi_at_col(text, 0, 4, 2), 4);
        assert_eq!(multi_at_col(text, 0, 4, 9), 4);
    }

    #[test]
    fn up_and_down_keep_the_column() {
        // "aé\nbcd": the second line starts at 4.
        let text = "aé\nbcd".as_bytes();
        assert_eq!(multi_up(text, 6), 3);
        assert_eq!(multi_up(text, 4), 0);
        assert_eq!(multi_up(text, 2), 2);
        assert_eq!(multi_down(text, 2), 6);
        assert_eq!(multi_down(text, 0), 4);
        assert_eq!(multi_down(text, 6), 6);
    }

    #[test]
    fn a_word_is_a_letter_a_digit_or_a_run() {
        assert!(multi_word(b'a'));
        assert!(multi_word(b'Z'));
        assert!(multi_word(b'0'));
        assert!(multi_word(b'_'));
        assert!(multi_word(0xc3));
        assert!(!multi_word(b' '));
        assert!(!multi_word(b'-'));
        assert!(!multi_word(b'\n'));
        assert!(!multi_word(b'.'));
    }

    #[test]
    fn word_motions_find_the_runs() {
        let text = "foo bar".as_bytes();
        assert_eq!(multi_word_fwd(text, 0), 3);
        assert_eq!(multi_word_fwd(text, 3), 7);
        assert_eq!(multi_word_fwd(text, 7), 7);
        assert_eq!(multi_word_back(text, 7), 4);
        assert_eq!(multi_word_back(text, 4), 0);
        assert_eq!(multi_word_back(text, 0), 0);
        // "é x": the two bytes of é are one word.
        let wide = "é x".as_bytes();
        assert_eq!(multi_word_fwd(wide, 0), 2);
        assert_eq!(multi_word_fwd(wide, 1), 2);
        assert_eq!(multi_word_fwd(wide, 2), 4);
        assert_eq!(multi_word_back(wide, 4), 3);
        assert_eq!(multi_word_back(wide, 3), 0);
    }

    #[test]
    fn word_at_takes_the_run_that_touches_the_index() {
        let text = "foo bar".as_bytes();
        assert_eq!(multi_word_at(text, 1), (0, 3));
        assert_eq!(multi_word_at(text, 3), (0, 3));
        assert_eq!(multi_word_at(text, 4), (4, 7));
        assert_eq!(multi_word_at(text, 7), (4, 7));
        let empty: &[u8] = b"";
        assert_eq!(multi_word_at(empty, 0), (0, 0));
        let spaces = "  ".as_bytes();
        assert_eq!(multi_word_at(spaces, 1), (1, 1));
    }
}
