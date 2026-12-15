use crate::build;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub struct Job {
    pub verb: String,
    pub name: String,
    pub crates: usize,
    pub current: String,
    pub lines: Vec<(bool, String)>,
    pub errors: Vec<String>,
    pub status: Option<i32>,
    pub secs: u64,
    pub log_path: PathBuf,
    grab: usize,
    started: Instant,
    child: Child,
    rx: Receiver<String>,
    log: Option<File>,
}

fn notify(name: &str, ok: bool) {
    let up = name.to_uppercase();
    let word = if ok { "BUILT" } else { "FAILED" };
    let title = format!("{up} {word}");
    if Command::new("termux-notification").arg("--version").output().is_ok() {
        let _ = Command::new("termux-notification")
            .args(["--title", title.as_str(), "--vibrate", "500,200,500"])
            .spawn();
    }
}

impl Job {
    pub fn start(verb: &str, name: &str) -> Result<Job, String> {
        if Command::new("termux-wake-lock").arg("--help").output().is_ok() {
            let _ = Command::new("termux-wake-lock").status();
        }
        let argv = vec![
            String::from("console-entry"),
            String::from(if verb == "dev" { "dev-local" } else { verb }),
            name.to_string(),
        ];
        let (child, rx) = build::spawn(&argv)
            .map_err(|e| format!("cannot start console-entry: {e}"))?;
        let _ = Command::new("taskset")
            .args(["-a", "-p", "-c", &crate::res::cores()])
            .arg(child.id().to_string())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let log_path = std::env::temp_dir().join(format!("runpm-{name}.log"));
        Ok(Job {
            verb: verb.to_string(),
            name: name.to_string(),
            crates: 0,
            current: String::new(),
            lines: Vec::new(),
            errors: Vec::new(),
            status: None,
            secs: 0,
            grab: 0,
            started: Instant::now(),
            child,
            rx,
            log: File::create(&log_path).ok(),
            log_path,
        })
    }

    fn push(&mut self, raw: &str) {
        let clean = build::plain(raw);
        let t = clean.trim();
        if t.is_empty() {
            return;
        }
        if let Some(f) = self.log.as_mut() {
            let _ = writeln!(f, "{t}");
        }
        let noise = t.starts_with('[') && t.contains(" | what:");
        if let Some(rest) = t.strip_prefix("Compiling ") {
            self.crates += 1;
            self.current = rest.to_string();
        }
        if t.starts_with("error") {
            self.grab = 6;
        }
        if self.grab > 0 {
            self.errors.push(t.to_string());
            self.grab -= 1;
        }
        self.lines.push((noise, t.to_string()));
        if self.lines.len() > 2000 {
            self.lines.drain(..500);
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(l) = self.rx.try_recv() {
            self.push(&l);
            changed = true;
        }
        if self.status.is_none() {
            let s = self.started.elapsed().as_secs();
            if s != self.secs {
                self.secs = s;
                changed = true;
            }
            if let Ok(Some(st)) = self.child.try_wait() {
                while let Ok(l) =
                    self.rx.recv_timeout(Duration::from_millis(300))
                {
                    self.push(&l);
                }
                let code = st.code().unwrap_or(-1);
                self.status = Some(code);
                notify(&self.name, code == 0);
                changed = true;
            }
        }
        changed
    }

    pub fn stop(&self) {
        build::stop(&self.child);
    }
}
