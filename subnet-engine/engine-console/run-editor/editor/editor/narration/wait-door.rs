// One job: the words of a wait. The Racket side keeps the blank check and the
// say/error-of calls (narration/wait-door.rkt) and asks the hot path for the
// message; the two keep the same words.

pub fn wait_text(what: &str, why: &str, on_event: &str) -> String {
    format!("waiting for {what}: {why}; it ends on {on_event}")
}

pub fn done_text(what: &str, on_event: &str) -> String {
    format!("the wait for {what} ended on {on_event}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_says_what_why_and_what_ends_it() {
        assert_eq!(
            wait_text("the index", "the disk is busy", "the index is written"),
            "waiting for the index: the disk is busy; it ends on the index is written"
        );
    }

    #[test]
    fn a_done_wait_names_the_event() {
        assert_eq!(
            done_text("the index", "the index is written"),
            "the wait for the index ended on the index is written"
        );
    }
}
