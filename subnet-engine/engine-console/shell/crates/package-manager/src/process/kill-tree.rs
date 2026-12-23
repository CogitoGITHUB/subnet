// kill-tree.rs -- kill one child's WHOLE process group with pkill and
// reap the killer's own ports. It must not spawn the child, read its
// output, or say what the result means.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// Racket process groups are unavailable under proot
// (subprocess-group-enabled -> #f, probed 2026-10-06), so children launch
// via setsid (own process group) and die here through pkill -g on cancel.

/// path -> (-> exact-int void), tree killer closing its own ports
pub fn make_killer(pkill_exe: &Path) -> impl Fn(i32) {
    let pkill_exe = PathBuf::from(pkill_exe);
    move |pgid: i32| {
        let mut killer = Command::new(&pkill_exe)
            .arg("-KILL")
            .arg("-g")
            .arg(pgid.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("failed to spawn pkill");
        let _ = killer.wait();
        drop(killer.stdin.take());
        drop(killer.stdout.take());
        drop(killer.stderr.take());
    }
}
