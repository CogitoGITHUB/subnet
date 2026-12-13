use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

pub fn spawn(argv: &[String]) -> std::io::Result<(Child, Receiver<String>)> {
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("RUNPM_LIVE", "1")
        .process_group(0)
        .spawn()?;
    let (tx, rx) = channel();
    if let Some(out) = child.stdout.take() {
        pump(out, tx.clone());
    }
    if let Some(err) = child.stderr.take() {
        pump(err, tx.clone());
    }
    Ok((child, rx))
}

fn pump<R: Read + Send + 'static>(mut r: R, tx: Sender<String>) {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut cur: Vec<u8> = Vec::new();
        loop {
            let n = match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            for &b in &buf[..n] {
                if b == b'\n' || b == b'\r' {
                    if !cur.is_empty() {
                        let s = String::from_utf8_lossy(&cur).into_owned();
                        let _ = tx.send(s);
                        cur.clear();
                    }
                } else {
                    cur.push(b);
                }
            }
        }
        if !cur.is_empty() {
            let _ = tx.send(String::from_utf8_lossy(&cur).into_owned());
        }
    });
}

pub fn capture(argv: Vec<String>) -> Receiver<Vec<String>> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let out = Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::null())
            .output();
        let lines: Vec<String> = match out {
            Ok(o) => {
                let mut t = String::from_utf8_lossy(&o.stdout).into_owned();
                t.push('\n');
                t.push_str(&String::from_utf8_lossy(&o.stderr));
                t.lines()
                    .map(plain)
                    .filter(|l| !l.trim().is_empty())
                    .collect()
            }
            Err(e) => vec![format!("cannot run {}: {e}", argv[0])],
        };
        let _ = tx.send(lines);
    });
    rx
}

pub fn stop(child: &Child) {
    let cmd = format!("t() {{ for c in $(ps -eo pid,ppid | awk -v p=$1 '$2==p{{print $1}}'); do t $c; done; kill -TERM $1; }}; t {}", child.id());
    let _ = Command::new("sh").args(["-c", cmd.as_str()]).status();
}

pub fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if ('@'..='~').contains(&d) {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}
