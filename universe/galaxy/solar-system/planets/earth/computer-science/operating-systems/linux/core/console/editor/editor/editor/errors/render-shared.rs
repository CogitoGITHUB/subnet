// One job: an error as one line of text. The Racket side keeps the err
// record (errors/err-shared.rkt) and asks the hot path to format it
// (errors/render-shared.rkt); the two keep the same line.

pub fn err_line(who: &str, place: &str, kind: &str, what: &str, what_to_do: &str) -> String {
    format!("ERR {who} at {place}: {kind}: {what}; what to do: {what_to_do}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_has_every_part_in_order() {
        assert_eq!(
            err_line("the editor", "/tmp/a.run", "err-no-file", "no such file", "open another"),
            "ERR the editor at /tmp/a.run: err-no-file: no such file; what to do: open another"
        );
    }

    #[test]
    fn empty_parts_keep_their_places() {
        assert_eq!(
            err_line("", "", "", "", ""),
            "ERR  at : : ; what to do: "
        );
    }
}
