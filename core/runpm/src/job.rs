use crate::build;
use crate::pkgs;
use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
    pub fingerprint_recorded: bool,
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
        let argv = if verb == "dev" {
            let executable = std::env::current_exe()
                .map_err(|e| format!("cannot locate runpm executable: {e}"))?;
            vec![
                executable.to_string_lossy().into_owned(),
                String::from("__apply"),
                name.to_string(),
            ]
        } else {
            vec![
                String::from("console-entry"),
                verb.to_string(),
                name.to_string(),
            ]
        };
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
            fingerprint_recorded: false,
        })
    }

    pub fn apply_package(name: &str) -> i32 {
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            eprintln!("invalid package name: {name}");
            return 2;
        }
        let Some(root) = pkgs::root() else {
            eprintln!("PM source root is unavailable");
            return 1;
        };
        let Some(manifest) = pkgs::manifest_path(&root, name, true)
            .or_else(|| pkgs::manifest_path(&root, name, false))
        else {
            eprintln!("manifest not found for {name}");
            return 1;
        };
        let Some(source) = pkgs::package_source(&root, &manifest) else {
            eprintln!("source not found for {name}");
            return 1;
        };
        let Ok(text) = fs::read_to_string(&manifest) else {
            eprintln!("cannot read manifest {}", manifest.display());
            return 1;
        };
        let mut rewritten = String::new();
        let mut in_origin = false;
        for line in text.split_inclusive('\n') {
            let trimmed = line.trim();
            if trimmed == "origin start" {
                in_origin = true;
            } else if trimmed == "origin end" {
                in_origin = false;
            }
            if in_origin && trimmed.starts_with("local ") {
                let indent = &line[..line.len() - line.trim_start().len()];
                rewritten.push_str(indent);
                rewritten.push_str(&format!("local {}", source.display()));
                if line.ends_with('\n') {
                    rewritten.push('\n');
                }
            } else {
                rewritten.push_str(line);
            }
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let temp = std::env::temp_dir().join(format!(
            "runpm-apply-{}-{name}-{nonce}",
            std::process::id()
        ));
        if let Err(error) = fs::create_dir(&temp) {
            eprintln!("cannot create temporary manifest directory: {error}");
            return 1;
        }
        let destination = temp.join(manifest.file_name().unwrap_or_default());
        if let Err(error) = fs::write(&destination, rewritten) {
            eprintln!("cannot prepare manifest: {error}");
            let _ = fs::remove_dir_all(&temp);
            return 1;
        }
        let cwd = root.parent().unwrap_or(&root);
        let result = Command::new("subnet-pm")
            .arg("apply")
            .arg(&temp)
            .arg("--confirm")
            .current_dir(cwd)
            .env(
                "CARGO_TARGET_DIR",
                std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| {
                    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                        .join("run-cargo-target")
                        .into_os_string()
                }),
            )
            .status();
        let _ = fs::remove_dir_all(&temp);
        match result {
            Ok(status) => status.code().unwrap_or(1),
            Err(error) => {
                eprintln!("cannot run subnet-pm: {error}");
                1
            }
        }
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
