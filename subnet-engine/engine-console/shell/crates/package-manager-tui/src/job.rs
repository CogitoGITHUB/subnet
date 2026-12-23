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
            let mut argv = vec![executable.to_string_lossy().into_owned()];
            // `console pm ...` reaches this code with `console` as the
            // executable; the extra `__apply` has to be said through `pm`.
            if let Ok(prefix) = std::env::var("SUBNET_PM_REEXEC_PREFIX") {
                if !prefix.is_empty() {
                    argv.push(prefix);
                }
            }
            argv.push(String::from("__apply"));
            argv.push(name.to_string());
            argv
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
        let cwd = root.parent().unwrap_or(&root).to_path_buf();
        // A self-update that changes no store is not a success: the
        // journal skipped every step because the source pin stayed the
        // same, so the running binary is still the old one. Report it as
        // a failure instead of recording a fresh fingerprint and
        // relaunching the same binary.
        let current = pkgs::data_home().join(format!("state/prefix/{name}/current"));
        let before = fs::read_link(&current).ok();
        let argv = vec![
            String::from("apply"),
            temp.to_string_lossy().into_owned(),
            String::from("--confirm"),
        ];
        let previous = std::env::current_dir().ok();
        if std::env::set_current_dir(&cwd).is_err() {
            eprintln!("cannot enter {}", cwd.display());
        }
        let code = package_manager::entry::dispatch::run_cli(&argv);
        if let Some(previous) = previous {
            let _ = std::env::set_current_dir(previous);
        }
        let _ = fs::remove_dir_all(&temp);
        if code == 0 && name == "runpm" {
            let after = fs::read_link(&current).ok();
            if after.is_none() || after == before {
                eprintln!("PM update installed nothing: the source pin did not change");
                return 1;
            }
        }
        code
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
