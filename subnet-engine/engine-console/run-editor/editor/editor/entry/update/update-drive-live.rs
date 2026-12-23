// One job: whether a live progress line is shown. The Racket side keeps the
// clock and the stderr write (entry/update/update-drive-live.rkt); this side
// holds the filter. The two keep the same quiet prefixes.

pub const QUIET_PREFIXES: &[&str] = &[
    "send key",
    "frame after",
    "send q",
    "wait for exit",
    "editor exited",
    "output drained",
    "driver returned",
    "plain screen",
    "judging",
    "diagnosing",
    "deleting temp",
    "building report",
];

/// CONSOLE_LIVE shows everything; otherwise the lines about the editor
/// driving itself stay quiet.
pub fn wanted(console_live: bool, msg: &str) -> bool {
    console_live || !QUIET_PREFIXES.iter().any(|prefix| msg.starts_with(prefix))
}
