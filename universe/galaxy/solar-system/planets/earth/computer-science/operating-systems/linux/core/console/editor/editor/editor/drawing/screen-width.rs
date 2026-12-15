//! Screen width of a character.

/// The number of columns `ch` occupies on the screen.
pub fn char_columns(ch: char) -> usize {
    let n = ch as u32;
    if n < 32 {
        return 0;
    }
    if n < 127 {
        return 1;
    }
    if n < 160 {
        return 0;
    }
    // char-general-category (mn, me, cf) has no std equivalent, so zero-width marks
    // and format characters are not detected here.
    if matches!(
        n,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1F64F
            | 0x1F680..=0x1F6FF
            | 0x1F900..=0x1F9FF
            | 0x20000..=0x3FFFD
    ) {
        2
    } else {
        1
    }
}
