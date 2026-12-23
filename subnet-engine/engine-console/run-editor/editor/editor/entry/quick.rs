// One job: the quick preview's text. The Racket side runs stty, reads the
// file and writes to the terminal (entry/quick.rkt); this side reads the
// terminal size and builds the frame. The two keep the same escapes.

/// The rows and columns in stty's answer, or 24 80.
pub fn size_of(text: &str) -> (i64, i64) {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let first: String = chars[start..i].iter().collect();
            let before_ws = i;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            if i > before_ws {
                let second_start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                if i > second_start {
                    let second: String = chars[second_start..i].iter().collect();
                    return (
                        first.parse().unwrap_or(24),
                        second.parse().unwrap_or(80),
                    );
                }
            }
        } else {
            i += 1;
        }
    }
    (24, 80)
}

/// One line with its tabs as four spaces, cut to the columns.
pub fn fit(line: &str, cols: i64) -> String {
    let clean = line.replace('\t', "    ");
    let cols = cols.max(0) as usize;
    if clean.chars().count() > cols {
        clean.chars().take(cols).collect()
    } else {
        clean
    }
}

/// The preview frame: the first rows of lines, with the mode line at the
/// bottom, all in the alternate screen.
pub fn frame(lines: &[&str], rows: i64, cols: i64, name: &str) -> String {
    let room = (rows - 1).max(1) as usize;
    let shown: Vec<&str> = lines.iter().take(room).copied().collect();
    let label = format!(" {name}");
    let mode = if label.chars().count() as i64 > cols {
        label.chars().take(cols.max(0) as usize).collect()
    } else {
        format!(
            "{label}{}",
            " ".repeat((cols - label.chars().count() as i64).max(0) as usize)
        )
    };
    let body: String = shown
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let mut row = fit(line, cols);
            if i + 1 < shown.len() {
                row.push_str("\r\n");
            }
            row
        })
        .collect();
    format!(
        "\u{1b}[?1049h\u{1b}[2J\u{1b}[H\u{1b}[?25l{body}\u{1b}[{rows};1H\u{1b}[7m{mode}\u{1b}[27m"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_is_the_first_two_numbers() {
        assert_eq!(size_of("40 120\n"), (40, 120));
        assert_eq!(size_of(""), (24, 80));
        assert_eq!(size_of("garbage"), (24, 80));
    }

    #[test]
    fn a_tab_is_four_spaces_and_a_long_line_is_cut() {
        assert_eq!(fit("a\tb", 20), "a    b");
        assert_eq!(fit("abcdef", 3), "abc");
        assert_eq!(fit("abc", 0), "");
    }

    #[test]
    fn the_frame_keeps_one_row_for_the_mode_line() {
        let text = frame(&["one", "two", "three"], 3, 10, "a.run");
        assert!(text.starts_with("\u{1b}[?1049h\u{1b}[2J\u{1b}[H\u{1b}[?25l"));
        assert!(text.contains("one\r\ntwo"));
        assert!(!text.contains("three"));
        assert!(text.ends_with("\u{1b}[3;1H\u{1b}[7m a.run    \u{1b}[27m"));
    }

    #[test]
    fn a_long_name_is_cut_to_the_mode_line() {
        let text = frame(&["x"], 5, 4, "a-long-name");
        assert!(text.contains("\u{1b}[7m a-l\u{1b}[27m"));
    }
}
