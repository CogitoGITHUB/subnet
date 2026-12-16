// One job: the text of the clipboard notes. The Racket side keeps the
// notify! calls (tui/text/clip-notes.rkt) and asks the hot path for the
// message; the two keep the same words.

pub fn pieces(n: i64) -> String {
    format!("{n} piece{}", if n == 1 { "" } else { "s" })
}

pub fn note(action: &str, n: i64) -> String {
    match action {
        "nothing-to-copy" => "nothing to copy".to_string(),
        "copied" => format!("copied {}", pieces(n)),
        "select-first" => "select something first: space v".to_string(),
        "cut" => format!("cut {}", pieces(n)),
        "nothing-copied" => "nothing copied yet".to_string(),
        "pasted" => format!("pasted at {n} cursor{}", if n == 1 { "" } else { "s" }),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_piece_has_no_plural() {
        assert_eq!(pieces(1), "1 piece");
        assert_eq!(pieces(3), "3 pieces");
    }

    #[test]
    fn the_notes_say_what_happened() {
        assert_eq!(note("copied", 2), "copied 2 pieces");
        assert_eq!(note("cut", 1), "cut 1 piece");
        assert_eq!(note("pasted", 1), "pasted at 1 cursor");
        assert_eq!(note("pasted", 4), "pasted at 4 cursors");
        assert_eq!(note("nothing-copied", 0), "nothing copied yet");
        assert_eq!(note("unknown", 0), "");
    }
}
