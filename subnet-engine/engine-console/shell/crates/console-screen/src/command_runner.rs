use std::path::PathBuf;
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

pub const MAX_ROWS: usize = 20000;

fn strip_escapes(text: &str) -> String {
    let escape = char::from(27u8);
    let mut out = String::new();
    let mut inside = false;
    for c in text.chars() {
        if c == escape {
            inside = true;
            continue;
        }
        if inside {
            if c.is_ascii_alphabetic() {
                inside = false;
            }
            continue;
        }
        out.push(c);
    }
    out
}

pub fn format_output(stdout: &[u8], stderr: &[u8], code: Option<i32>) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    for bytes in [stdout, stderr] {
        let text = String::from_utf8_lossy(bytes)
            .replace("\t", "    ")
            .replace("\r", "");
        for row in text.lines() {
            rows.push(strip_escapes(row));
        }
    }
    if rows.len() > MAX_ROWS {
        rows.truncate(MAX_ROWS);
        rows.push(String::from("... output cut"));
    }
    match code {
        Some(0) => {}
        Some(number) => rows.push(format!("exit {}", number)),
        None => rows.push(String::from("stopped by signal")),
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

fn sibling_of(path: &std::path::Path) -> Option<PathBuf> {
    let directory = path.parent()?;
    let sibling = directory.join("console");
    if sibling.is_file() {
        Some(sibling)
    } else {
        None
    }
}

fn shell_binary() -> PathBuf {
    if let Some(chosen) = std::env::var_os("CONSOLE_BINARY") {
        return PathBuf::from(chosen);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(found) = sibling_of(&exe) {
            return found;
        }
    }
    if let Some(first) = std::env::args_os().next() {
        let path = PathBuf::from(first);
        if let Ok(full) = std::fs::canonicalize(&path) {
            if let Some(found) = sibling_of(&full) {
                return found;
            }
        }
        if let Some(found) = sibling_of(&path) {
            return found;
        }
    }
    PathBuf::from("console")
}

pub fn run_line(line: &str) -> Vec<String> {
    let binary = shell_binary();
    let mut command = Command::new(&binary);
    command
        .arg("--no-config-file")
        .arg("-c")
        .arg(line)
        .stdin(Stdio::null());
    match command.output() {
        Ok(output) => format_output(&output.stdout, &output.stderr, output.status.code()),
        Err(error) => vec![format!("could not start {}: {}", binary.display(), error)],
    }
}

pub struct RunningJob {
    child: Child,
    receiver: Receiver<String>,
    status: Option<Option<i32>>,
    quiet_polls: usize,
    pub exit: Option<Option<i32>>,
    master: Option<std::fs::File>,
    pub last_space: bool,
    alt: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pending: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
}

impl RunningJob {
    pub fn poll(&mut self) -> Vec<String> {
        let mut rows = Vec::new();
        let mut disconnected = false;
        loop {
            match self.receiver.try_recv() {
                Ok(row) => rows.push(row),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if self.status.is_none() {
            if let Ok(Some(status)) = self.child.try_wait() {
                self.status = Some(status.code());
            }
        }
        if let Some(code) = self.status {
            if rows.is_empty() {
                self.quiet_polls += 1;
            } else {
                self.quiet_polls = 0;
            }
            if disconnected || self.quiet_polls >= 2 {
                self.exit = Some(code);
            }
        }
        rows
    }

    fn kill_group(&mut self) {
        let pid = self.child.id() as i32;
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
        let _ = self.child.kill();
    }

    pub fn stop(&mut self) {
        self.kill_group();
    }
}

impl Drop for RunningJob {
    fn drop(&mut self) {
        if self.exit.is_none() {
            self.kill_group();
        }
        let _ = self.child.wait();
    }
}

fn pump_rows(reader: Box<dyn Read + Send>, sender: Sender<String>) {
    std::thread::spawn(move || {
        for chunk in BufReader::new(reader).split(10u8) {
            let Ok(bytes) = chunk else { break };
            let text = String::from_utf8_lossy(&bytes).replace("\t", "    ").replace("\r", "");
            if sender.send(strip_escapes(&text)).is_err() {
                break;
            }
        }
    });
}

pub fn spawn_job(mut command: Command) -> Result<RunningJob, String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let (sender, receiver) = channel();
    if let Some(stream) = child.stdout.take() {
        pump_rows(Box::new(stream), sender.clone());
    }
    if let Some(stream) = child.stderr.take() {
        pump_rows(Box::new(stream), sender.clone());
    }
    drop(sender);
    Ok(RunningJob { child, receiver, status: None, quiet_polls: 0, exit: None, last_space: false, master: None, alt: Default::default(), pending: Default::default() })
}

pub fn start_line(line: &str) -> Result<RunningJob, String> {
    let binary = shell_binary();
    let mut command = Command::new(&binary);
    command.arg("--no-config-file").arg("-c").arg(line);
    spawn_pty_job(command).map_err(|error| format!("could not start {}: {}", binary.display(), error))
}


static FULLSCREEN_LINE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub const TUI_PACKAGES: [(&str, &str, &str); 10] = [
    ("hcom", "hcom", "space b"),
    ("rmp", "rmp", "space p"),
    ("ghgrab", "ghgrab", "space c"),
    ("tuicr", "tuicr", "space t"),
    ("fzf-tui", "fzf-tui", "space d"),
    ("shell-history", "shell-history", "space y"),
    ("ssh-manager", "ssh-manager", "space h"),
    ("git-tui", "git-tui", "space g"),
    ("runtree", "runtree", "space e"),
    ("profiles", "profiles", "space i"),
];

/// The TUI packages whose executable is on PATH, so every key and menu entry
/// that is shown can actually open something. A package that is not
/// installed appears again by itself once its binary exists.
pub fn tui_packages() -> Vec<(&'static str, &'static str, &'static str)> {
    TUI_PACKAGES
        .iter()
        .copied()
        .filter(|(_, executable, _)| on_path(executable))
        .collect()
}

/// Whether `executable` is one of the files in a PATH directory.
fn on_path(executable: &str) -> bool {
    std::env::var_os("PATH")
        .map(|path| {
            std::env::split_paths(&path).any(|dir| dir.join(executable).is_file())
        })
        .unwrap_or(false)
}


pub fn request_fullscreen(line: &str) {
    if let Ok(mut slot) = FULLSCREEN_LINE.lock() {
        *slot = Some(line.to_string());
    }
}

pub fn request_tui_package(package: &str) -> Result<(), String> {
    let (_, executable, _) = tui_packages()
        .into_iter()
        .find(|(name, _, _)| *name == package)
        .ok_or_else(|| format!("unknown TUI package: {package}"))?;
    request_fullscreen(executable);
    Ok(())
}

static JUMP_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false); pub fn request_jump() { JUMP_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed); } pub fn take_jump() -> bool { JUMP_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed) } pub fn pick_directory() -> Option<String> { let out = Command::new(self_bin()).arg("fzf-tui").arg("zoxide").stdin(std::process::Stdio::inherit()).stderr(std::process::Stdio::inherit()).stdout(std::process::Stdio::piped()).output().ok()?; let path = String::from_utf8_lossy(&out.stdout).trim().to_string(); if !out.status.success() || path.is_empty() { return None; } std::env::set_current_dir(&path).ok()?; Some(path) } fn jump_bin() -> String { String::from("directory-jump") } pub fn add_current_dir() -> String { let cwd = match std::env::current_dir() { Ok(c) => c, Err(e) => return format!("add failed: {e}") }; match Command::new(jump_bin()).arg("add").arg(&cwd).status() { Ok(s) if s.success() => format!("added {}", cwd.display()), _ => String::from("zoxide add failed") } } pub fn try_cd(line: &str) -> Option<String> { let mut parts = line.split_whitespace(); if parts.next()? != "cd" { return None; } let rest: Vec<&str> = parts.collect(); let target = rest.join(" "); let home = std::env::var("HOME").unwrap_or_default(); let expanded = if target.is_empty() || target == "~" { home.clone() } else if let Some(r) = target.strip_prefix("~/") { format!("{home}/{r}") } else { target.clone() }; if std::path::Path::new(&expanded).is_dir() { return Some(match std::env::set_current_dir(&expanded) { Ok(_) => format!("cd {expanded}"), Err(e) => format!("cd failed: {e}") }); } let out = Command::new(jump_bin()).arg("query").args(&rest).output().ok()?; let path = String::from_utf8_lossy(&out.stdout).trim().to_string(); if out.status.success() && !path.is_empty() && std::env::set_current_dir(&path).is_ok() { Some(format!("z {path}")) } else { Some(format!("cd: no match for {target}")) } } static THEME_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn request_theme_picker() { THEME_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed); }
pub fn take_theme_picker() -> bool { THEME_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed) }
pub fn open_website() -> String {
    let url = "http://127.0.0.1:8080";
    let candidates: &[(&str, &[&str])] = &[
        ("termux-open-url", &[url]),
        ("xdg-open", &[url]),
        ("gio", &["open", url]),
        ("open", &[url]),
    ];
    for (bin, args) in candidates {
        let ok = std::process::Command::new(bin)
            .args(*args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return format!("opening {}", url);
        }
    }
    format!("open in browser: {}", url)
}
pub fn pick_style() { let _ = Command::new(self_bin()).arg("fzf-tui").arg("run-styles").stdin(std::process::Stdio::inherit()).stderr(std::process::Stdio::inherit()).stdout(std::process::Stdio::piped()).output(); crate::theme::reload(); }
pub fn take_fullscreen() -> Option<String> {
    FULLSCREEN_LINE.lock().ok().and_then(|mut slot| slot.take())
}

pub fn run_fullscreen(line: &str) -> i32 {
    if line == "console-entry settings" {
        return run_package_tui("console-entry", "console-entry", Some("settings"));
    }
    if let Some((package, executable, _)) = TUI_PACKAGES
        .iter()
        .find(|(_, executable, _)| *executable == line)
    {
        return run_package_tui(package, executable, None);
    }
    match Command::new(shell_binary()).arg("-c").arg(line).status() {
        Ok(status) => status.code().unwrap_or(-1),
        Err(_) => -1,
    }
}

fn run_package_tui(package: &str, executable: &str, argument: Option<&str>) -> i32 {
    let path = match package_executable_path(package, executable) {
        Some(path) => path,
        None => {
            eprintln!("{} is not installed; install package {}", executable, package);
            return 127;
        }
    };
    let mut command = Command::new(path);
    if let Some(argument) = argument {
        command.arg(argument);
    }
    match command.status() {
        Ok(status) => status.code().unwrap_or(-1),
        Err(error) => {
            eprintln!("could not start {}: {}", executable, error);
            -1
        }
    }
}

fn package_executable_path(package: &str, executable: &str) -> Option<std::path::PathBuf> {
    let current = std::env::var_os("PATH")?;
    std::env::split_paths(&current).find_map(|bin| {
        if !bin.ends_with(std::path::Path::new("prefix/console/current/bin")) {
            return None;
        }
        let prefix = bin.parent()?.parent()?.parent()?;
        let candidate = prefix
            .join(package)
            .join("current/bin")
            .join(executable);
        candidate.is_file().then_some(candidate)
    })
}

pub fn enter_multiplexer() -> bool {
    if std::env::var_os("CONSOLE_IN_MULTIPLEXER").is_some() {
        return false;
    }
    let me = match std::env::current_exe() {
        Ok(path) => path,
        Err(_) => return false,
    };
    Command::new(&me).arg("screen")
        .env("CONSOLE_IN_MULTIPLEXER", "1")
        .env("CONSOLE_PANE_PROGRAM", &me)
        .status()
        .is_ok()
}
pub fn dev_flag_path() -> String { format!("{}/.local/state/console/dev-mode", std::env::var("HOME").unwrap_or_default()) }
pub fn dev_mode_active() -> bool { std::path::Path::new(&dev_flag_path()).exists() }
fn run_detached(args: &str) -> bool {
    let home = std::env::var("HOME").unwrap_or_default();
    let _ = std::fs::create_dir_all(format!("{home}/.local/state/console"));
    let line = format!("setsid {home}/.local/share/pm/prefix/console-entry/current/bin/console-entry {args} >> {home}/.local/state/console/devmode.log 2>&1 < /dev/null &");
    Command::new("sh").arg("-c").arg(line).status().map(|s| s.success()).unwrap_or(false)
}
pub fn dev_mode_toggle() -> String {
    let was = dev_mode_active();
    if run_detached("devmode toggle") {
        if was { String::from("dev mode off: building everything changed, see devmode.log") } else { String::from("dev mode on") }
    } else { String::from("dev mode: could not start console-entry") }
}
pub fn dev_build_all() -> String {
    if run_detached("update") { String::from("building everything changed through the pm, see devmode.log") } else { String::from("build: could not start console-entry") }
}

fn has_alt(bytes: &[u8]) -> bool {
    let marks: [&[u8]; 3] =
        [b"\x1b[?1049h", b"\x1b[?1047h", b"\x1b[?47h"];
    marks.iter().any(|m| bytes.windows(m.len()).any(|w| w == *m))
}

fn set_size(fd: i32, cols: u16, rows: u16) {
    let ws = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    unsafe {
        libc::ioctl(fd, libc::TIOCSWINSZ as _, &ws);
    }
}

fn open_pty() -> std::io::Result<(std::fs::File, std::fs::File)> {
    use std::os::fd::FromRawFd;
    unsafe {
        let m = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        if m < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let master = std::fs::File::from_raw_fd(m);
        if libc::grantpt(m) != 0 || libc::unlockpt(m) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut name = [0 as libc::c_char; 128];
        if libc::ptsname_r(m, name.as_mut_ptr(), 128) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let s = libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY);
        if s < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok((master, std::fs::File::from_raw_fd(s)))
    }
}


fn pump_pty(
    mut reader: std::fs::File,
    sender: Sender<String>,
    alt: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pending: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
) {
    std::thread::spawn(move || {
        use std::os::fd::AsRawFd;
        let fd = reader.as_raw_fd();
        let mut buf = [0u8; 4096];
        let mut acc: Vec<u8> = Vec::new();
        let mut last = std::time::Instant::now();
        let park = |acc: &Vec<u8>| {
            if let Ok(mut p) = pending.lock() {
                p.extend_from_slice(acc);
            }
            alt.store(true, std::sync::atomic::Ordering::SeqCst);
        };
        let raw_mode = || {
            let mut t: libc::termios = unsafe { std::mem::zeroed() };
            unsafe { libc::tcgetattr(fd, &mut t) == 0 && t.c_lflag & libc::ICANON == 0 }
        };
        loop {
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            let ready = unsafe { libc::poll(&mut p, 1, 100) };
            if ready > 0 {
                let n = match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                acc.extend_from_slice(&buf[..n]);
                last = std::time::Instant::now();
                if has_alt(&acc) || raw_mode() {
                    park(&acc);
                    return;
                }
                while let Some(i) = acc.iter().position(|b| *b == 10) {
                    let line: Vec<u8> = acc.drain(..=i).collect();
                    let text = String::from_utf8_lossy(&line)
                        .replace("\t", "    ")
                        .replace("\r", "");
                    let row = strip_escapes(text.trim_end_matches("\n"));
                    if sender.send(row).is_err() {
                        return;
                    }
                }
            } else {
                let stalled = !acc.is_empty()
                    && last.elapsed() > std::time::Duration::from_millis(500);
                if stalled || raw_mode() {
                    park(&acc);
                    return;
                }
            }
        }
        if !acc.is_empty() {
            let text = String::from_utf8_lossy(&acc).replace("\r", "");
            let _ = sender.send(strip_escapes(&text));
        }
    });
}

pub fn spawn_pty_job(mut command: Command) -> Result<RunningJob, String> {
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let (master, slave) = open_pty().map_err(|e| e.to_string())?;
    let (c, r) = crossterm::terminal::size().unwrap_or((80, 24));
    set_size(master.as_raw_fd(), c, r);
    let dup = |f: &std::fs::File| f.try_clone().map_err(|e| e.to_string());
    command.stdin(Stdio::from(dup(&slave)?));
    command.stdout(Stdio::from(dup(&slave)?));
    command.stderr(Stdio::from(slave));
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        });
    }
    let child = command.spawn().map_err(|e| e.to_string())?;
    drop(command);
    let reader = master.try_clone().map_err(|e| e.to_string())?;
    let (sender, receiver) = channel();
    let alt = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pending = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    pump_pty(reader, sender, alt.clone(), pending.clone());
    Ok(RunningJob {
        child,
        receiver,
        status: None,
        quiet_polls: 0,
        exit: None,
        master: Some(master),
        last_space: false,
        alt,
        pending,
    })
}

impl RunningJob {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn wants_terminal(&self) -> bool {
        self.alt.load(std::sync::atomic::Ordering::SeqCst)
    }
}

pub fn run_passthrough(job: &mut RunningJob) -> i32 {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    let Some(master) = job.master.as_ref().and_then(|m| m.try_clone().ok())
    else {
        return -1;
    };
    let _ = crossterm::terminal::enable_raw_mode();
    let mut out = std::io::stdout();
    let first = job.pending.lock().map(|p| p.clone()).unwrap_or_default();
    let _ = out.write_all(&first);
    let _ = out.flush();
    let mut size = crossterm::terminal::size().unwrap_or((80, 24));
    set_size(master.as_raw_fd(), size.0, size.1);
    if let Ok(mut reader) = master.try_clone() {
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut out = std::io::stdout();
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || out.write_all(&buf[..n]).is_err() {
                    break;
                }
                let _ = out.flush();
            }
        });
    }
    let mut writer = master;
    let code = loop {
        let mut fds = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        let ready = unsafe { libc::poll(&mut fds, 1, 40) };
        if ready > 0 && fds.revents & libc::POLLIN != 0 {
            let mut buf = [0u8; 1024];
            let n = unsafe {
                libc::read(0, buf.as_mut_ptr() as *mut libc::c_void, buf.len())
            };
            if n > 0 {
                let _ = writer.write_all(&buf[..n as usize]);
            }
        }
        if let Ok(now) = crossterm::terminal::size() {
            if now != size {
                size = now;
                set_size(writer.as_raw_fd(), now.0, now.1);
            }
        }
        if let Ok(Some(status)) = job.child.try_wait() {
            break status.code().unwrap_or(-1);
        }
    };
    std::thread::sleep(std::time::Duration::from_millis(80));
    let _ = crossterm::terminal::disable_raw_mode();
    job.status = Some(Some(code));
    job.exit = Some(Some(code));
    code
}


impl RunningJob {
    pub fn write_input(&mut self, bytes: &[u8]) {
        use std::io::Write;
        if let Some(master) = self.master.as_mut() {
            let _ = master.write_all(bytes);
        }
    }
}

pub fn quit_key(quit: &mut bool) {
    if std::env::var_os("CONSOLE_IN_MULTIPLEXER").is_some() {
        use std::io::Write;
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\x1b]7702;quit\x07");
        let _ = out.flush();
    } else {
        *quit = true;
    }
}

pub fn report_running(on: bool) {
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    static LAST: AtomicBool = AtomicBool::new(false);
    if std::env::var_os("CONSOLE_IN_MULTIPLEXER").is_none() {
        return;
    }
    if LAST.swap(on, Ordering::Relaxed) == on {
        return;
    }
    let bytes: &[u8] = if on { b"\x1b]7703;1\x07" } else { b"\x1b]7703;0\x07" };
    let mut out = std::io::stdout();
    let _ = out.write_all(bytes);
    let _ = out.flush();
}

pub fn report_run_state(state: u8) {
    use std::io::Write;
    use std::sync::atomic::{AtomicU8, Ordering};
    static LAST: AtomicU8 = AtomicU8::new(0);
    if std::env::var_os("CONSOLE_IN_MULTIPLEXER").is_none() {
        return;
    }
    if LAST.swap(state, Ordering::Relaxed) == state {
        return;
    }
    let text = format!("\x1b]7703;{}\x07", state);
    let mut out = std::io::stdout();
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}

pub fn try_theme(line: &str) -> Option<String> {
    if line.trim() == "run-style" { request_theme_picker(); return Some(String::from("theme picker")); }
    let mut it = line.split_whitespace();
    if it.next()? != "run-style" {
        return None;
    }
    let dir = match crate::theme::dir() {
        Some(d) => d,
        None => return Some("run-style: no theme folder".to_string()),
    };
    let name = match it.next() {
        Some(n) => n.to_string(),
        None => {
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .ok()?
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter_map(|f| f.strip_suffix(".theme").map(|s| s.to_string()))
                .collect();
            names.sort();
            return Some(names.join(" "));
        }
    };
    let ok = !name.is_empty() && name.bytes().all(|b|
        b.is_ascii_alphanumeric() || b == 45 || b == 95);
    if !ok || !dir.join(format!("{}.theme", name)).is_file() {
        return Some(format!("run-style: unknown theme {}", name));
    }
    if std::fs::write(dir.join("active"), format!("{}\n", name)).is_err() {
        return Some("run-style: cannot write active".to_string());
    }
    crate::theme::reload();
    Some(format!("theme {}", name))
}

pub fn toggle_tui_settings() {
    request_fullscreen("console-entry settings");
}
pub fn self_bin() -> std::path::PathBuf { std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("console")) }
