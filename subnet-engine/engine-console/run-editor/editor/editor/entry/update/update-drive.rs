// One job: the value after a flag. The Racket side keeps the module hub and
// the test runner (entry/update/update-drive.rkt); this side finds the flag.
// The two keep the same answer: the argument after the flag, or none.

pub fn arg_value(args: &[String], flag: &str) -> Option<String> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.get(at + 1).cloned()
}
