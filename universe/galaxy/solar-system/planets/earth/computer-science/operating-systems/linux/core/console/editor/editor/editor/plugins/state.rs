use std::env;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const RUN_TIMEOUT_SECS: u64 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateResult {
    pub ok: bool,
    pub code: i32,
    pub out: String,
    pub err: String,
}

pub fn state_cli() -> Option<PathBuf> {
    if let Some(named) = env::var_os("CONSOLE_PM_CLI") {
        let named = PathBuf::from(named);
        if !named.as_os_str().is_empty() {
            return Some(complete_path(&named));
        }
    }

    let mut at = simplify_path(&env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    loop {
        let up = simplify_path(&at.join(".."));
        let found = at
            .join("state")
            .join("package-manager")
            .join("src")
            .join("entry")
            .join("cli.rkt");
        if found.is_file() {
            return Some(found);
        }
        if at == up {
            return None;
        }
        at = up;
    }
}

pub fn state_command(cli: &Path) -> Vec<String> {
    let cli = cli.to_string_lossy().into_owned();
    if cli.ends_with(".rkt") {
        match racket_bin() {
            Some(racket) => vec![racket.to_string_lossy().into_owned(), cli],
            None => vec![cli],
        }
    } else {
        vec![cli]
    }
}

pub fn state_verb(args: &[String]) -> StateResult {
    let Some(cli) = state_cli() else {
        return StateResult {
            ok: false,
            code: -1,
            out: String::new(),
            err: "the editor does not know where state is: set CONSOLE_PM_CLI to the state program"
                .to_string(),
        };
    };

    let mut words = state_command(&cli);
    words.push("--format".to_string());
    words.push("json".to_string());
    words.extend(args.iter().cloned());

    let command = words
        .iter()
        .map(|word| shell_quote(word))
        .collect::<Vec<_>>()
        .join(" ");
    let mut result = run_program(&command, RUN_TIMEOUT_SECS);
    result.ok = result.code == 0;
    result
}

pub fn state_apply(spec: &str, confirmation: bool) -> StateResult {
    if !confirmation {
        StateResult {
            ok: false,
            code: -1,
            out: String::new(),
            err: "the install was not made: it changes the disk, and the human's confirmation is needed"
                .to_string(),
        }
    } else {
        state_verb(&[
            "apply".to_string(),
            spec.to_string(),
            "--confirm".to_string(),
        ])
    }
}

pub fn state_verify(vault: &str, lockfile: &str, name: &str) -> StateResult {
    state_verb(&[
        "verify".to_string(),
        vault.to_string(),
        lockfile.to_string(),
        name.to_string(),
    ])
}

fn racket_bin() -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for directory in env::split_paths(&path) {
        let candidate = directory.join("racket");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn complete_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        simplify_path(path)
    } else {
        let base = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        simplify_path(&base.join(path))
    }
}

fn simplify_path(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => result.push(prefix.as_os_str()),
            Component::RootDir => result.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                if result != Path::new("/") {
                    if !result.pop() {
                        result.push("..");
                    }
                }
            }
            Component::Normal(part) => result.push(part),
        }
    }
    if result.as_os_str().is_empty() {
        result.push(".");
    }
    result
}

fn shell_quote(word: &str) -> String {
    if word.is_empty() {
        return "''".to_string();
    }
    let safe = word.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'_' | b'-' | b'.' | b'/' | b':' | b'@' | b'%' | b'+' | b'=' | b','
            )
    });
    if safe {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

fn run_program(command: &str, timeout_secs: u64) -> StateResult {
    let mut child = match Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return StateResult {
                ok: false,
                code: -1,
                out: String::new(),
                err: error.to_string(),
            }
        }
    };

    let out_handle = child.stdout.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = pipe.read_to_end(&mut buffer);
            String::from_utf8_lossy(&buffer).into_owned()
        })
    });
    let err_handle = child.stderr.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = pipe.read_to_end(&mut buffer);
            String::from_utf8_lossy(&buffer).into_owned()
        })
    });

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };

    let out = out_handle
        .map(|handle| handle.join().unwrap_or_default())
        .unwrap_or_default();
    let mut err = err_handle
        .map(|handle| handle.join().unwrap_or_default())
        .unwrap_or_default();

    let timed_out = status.is_none();
    let code = status.and_then(|status| status.code()).unwrap_or(-1);
    if timed_out {
        if !err.is_empty() {
            err.push('\n');
        }
        err.push_str(&format!(
            "the command did not finish within {timeout_secs} seconds"
        ));
    }

    StateResult {
        ok: code == 0,
        code,
        out,
        err,
    }
}
