//! Managed terminal sessions: zellij sessions over HTTP and a pty
//! websocket bridge for the browser terminal.
//!
//! The server owns one session, `console`, ensured at startup. Other
//! sessions are created on request and only those can be killed.
//! The websocket at /api/terminal/sessions/{name}/ws runs
//! `zellij attach {name}` on a pty and moves bytes both ways; text
//! frames are keystrokes unless they ask for a resize.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::fd::AsRawFd;
use std::os::raw::c_ulong;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::ws;

const MANAGED: &str = "console";
const DEFAULT_OPENCODE_PORT: u16 = 4096;

const TIOCSWINSZ: c_ulong = 0x5414;
const TIOCSCTTY: c_ulong = 0x540e;
const TIOCSPTLCK: c_ulong = 0x4004_5431;
const TIOCGPTN: c_ulong = 0x8004_5430;
const TCSANOW: i32 = 0;
const F_GETFL: i32 = 3;
const F_SETFL: i32 = 4;
const O_NONBLOCK: i32 = 0o4000;
const SIGKILL: i32 = 9;

extern "C" {
    fn ioctl(fd: i32, request: c_ulong, ...) -> i32;
    fn setsid() -> i32;
    fn tcgetattr(fd: i32, termios: *mut u8) -> i32;
    fn tcsetattr(fd: i32, action: i32, termios: *const u8) -> i32;
    fn cfmakeraw(termios: *mut u8);
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    fn kill(pid: i32, sig: i32) -> i32;
}

static BRIDGES: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());

fn state_file(name: &str) -> std::path::PathBuf {
    crate::state_dir().join(name)
}

fn write_state(name: &str, text: &str) {
    let _ = fs::create_dir_all(crate::state_dir());
    let _ = fs::write(state_file(name), text);
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn zellij(args: &[&str]) -> Result<String, String> {
    let out = Command::new("zellij")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("zellij {}: {}", args.join(" "), e))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let why = if why.is_empty() {
            format!("rc {}", out.status.code().unwrap_or(-1))
        } else {
            why
        };
        return Err(format!("zellij {}: {}", args.join(" "), why));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

pub struct Session {
    pub name: String,
    pub attached: bool,
    pub created: String,
}

fn bridge_count(name: &str) -> usize {
    BRIDGES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(name)
        .copied()
        .unwrap_or(0)
}

fn sessions() -> Result<Vec<Session>, String> {
    let out = zellij(&["list-sessions", "--no-formatting"])?;
    let mut rows = Vec::new();
    for line in out.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        let (name, rest) = match line.split_once(" [Created ") {
            Some((n, r)) => (n, r),
            None => (line, ""),
        };
        let (created, suffix) = match rest.split_once(']') {
            Some((c, s)) => (c.trim().to_string(), s),
            None => (rest.trim_end_matches(']').to_string(), ""),
        };
        let dead = suffix.contains("EXITED");
        let current = suffix.contains("(current)");
        let attached = !dead && (current || bridge_count(name) > 0);
        rows.push(Session {
            name: name.to_string(),
            attached,
            created,
        });
    }
    Ok(rows)
}

fn existing(name: &str) -> Result<bool, String> {
    Ok(sessions()?.iter().any(|s| s.name == name))
}

fn ensure(name: &str) -> Result<bool, String> {
    if existing(name)? {
        return Ok(false);
    }
    zellij(&["attach", "--create-background", name])?;
    Ok(true)
}

fn read_created() -> Vec<String> {
    fs::read_to_string(state_file("terminal-created"))
        .map(|t| {
            t.lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn remember_created(name: &str) {
    let mut names = read_created();
    if names.iter().any(|n| n == name) {
        return;
    }
    names.push(name.to_string());
    write_state("terminal-created", &(names.join("\n") + "\n"));
}

fn forget_created(name: &str) {
    let names: Vec<String> = read_created().into_iter().filter(|n| n != name).collect();
    let text = if names.is_empty() {
        String::new()
    } else {
        names.join("\n") + "\n"
    };
    write_state("terminal-created", &text);
}

fn opencode_port() -> u16 {
    env::var("CONSOLE_OPENCODE_PORT")
        .or_else(|_| env::var("OPENCODE_PORT"))
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_OPENCODE_PORT)
}

fn opencode_up(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

pub fn startup() {
    match ensure(MANAGED) {
        Ok(true) => println!("terminal: zellij session {} created", MANAGED),
        Ok(false) => println!("terminal: zellij session {} ready", MANAGED),
        Err(e) => println!(
            "terminal: zellij session {} failed: {}",
            MANAGED,
            e.replace('\n', " ")
        ),
    }
    let port = opencode_port();
    let up = opencode_up(port);
    write_state(
        "opencode-status",
        &format!("{} {}\n", if up { "listening" } else { "down" }, port),
    );
    println!(
        "terminal: opencode server {} at 127.0.0.1:{}",
        if up { "listening" } else { "not listening" },
        port
    );
}

fn json(code: u16, text: String) -> (u16, String, Vec<u8>) {
    (
        code,
        String::from("application/json; charset=utf-8"),
        text.into_bytes(),
    )
}

fn plain(code: u16, text: &str) -> (u16, String, Vec<u8>) {
    (
        code,
        String::from("text/plain; charset=utf-8"),
        text.as_bytes().to_vec(),
    )
}

fn session_json(s: &Session) -> String {
    format!(
        "{{\"name\":{},\"attached\":{},\"created\":{}}}",
        crate::jstr(&s.name),
        s.attached,
        crate::jstr(&s.created)
    )
}

fn json_string(text: &str, key: &str) -> Option<String> {
    let at = text.find(&format!("\"{}\"", key))?;
    let rest = text[at + key.len() + 2..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let c = u32::from_str_radix(&hex, 16)
                        .ok()
                        .and_then(char::from_u32)?;
                    out.push(c);
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

pub fn http(method: &str, path: &str, body: &[u8]) -> Option<(u16, String, Vec<u8>)> {
    let clean = path.split('?').next().unwrap_or("");
    let rest = clean.strip_prefix("/api/terminal/sessions")?;
    let name = rest.strip_prefix('/').unwrap_or("");
    let name = name.trim_end_matches('/');
    let answer = match (method, name) {
        ("GET", "") => match sessions() {
            Ok(rows) => {
                let list: Vec<String> = rows.iter().map(session_json).collect();
                json(200, format!("[{}]", list.join(",")))
            }
            Err(e) => plain(503, &format!("error {}", e.replace('\n', " "))),
        },
        ("POST", "") => {
            let text = String::from_utf8_lossy(body);
            let name = match json_string(&text, "name") {
                Some(n) => n,
                None => return Some(plain(400, "error post needs {\"name\":\"session\"}")),
            };
            if !valid_name(&name) {
                return Some(plain(
                    400,
                    "error session name must be letters, digits, - or _",
                ));
            }
            match ensure(&name) {
                Ok(created) => {
                    if created {
                        remember_created(&name);
                    }
                    json(
                        200,
                        format!(
                            "{{\"name\":{},\"created\":{}}}",
                            crate::jstr(&name),
                            created
                        ),
                    )
                }
                Err(e) => plain(503, &format!("error {}", e.replace('\n', " "))),
            }
        }
        ("DELETE", name) if !name.is_empty() => {
            let name = name.to_string();
            if !valid_name(&name) {
                plain(400, "error session name must be letters, digits, - or _")
            } else if name == MANAGED {
                plain(
                    403,
                    "error console is the managed session, it cannot be killed",
                )
            } else if !read_created().iter().any(|n| *n == name) {
                plain(403, "error only sessions this server created can be killed")
            } else if !existing(&name).unwrap_or(false) {
                forget_created(&name);
                plain(404, "error no such session")
            } else {
                match zellij(&["kill-session", &name]) {
                    Ok(_) => {
                        forget_created(&name);
                        json(
                            200,
                            format!("{{\"name\":{},\"killed\":true}}", crate::jstr(&name)),
                        )
                    }
                    Err(e) => plain(503, &format!("error {}", e.replace('\n', " "))),
                }
            }
        }
        _ => return None,
    };
    Some(answer)
}

fn ws_name(path: &str) -> Option<String> {
    let clean = path.split('?').next().unwrap_or("");
    let rest = clean.strip_prefix("/api/terminal/sessions/")?;
    let name = rest.strip_suffix("/ws")?;
    if valid_name(name) {
        Some(name.to_string())
    } else {
        None
    }
}

pub fn is_ws(path: &str) -> bool {
    ws_name(path).is_some()
}

fn handshake(key: &str) -> String {
    let mut acc = String::from(key.trim());
    acc.push_str("258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let accept = ws::base64(&ws::sha1(acc.as_bytes()));
    let mut head = String::from("HTTP/1.1 101 Switching Protocols\r\n");
    head.push_str("Upgrade: websocket\r\nConnection: Upgrade\r\n");
    head.push_str("Sec-WebSocket-Accept: ");
    head.push_str(&accept);
    head.push_str("\r\n\r\n");
    head
}

fn send(socket: &Mutex<TcpStream>, op: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut s = socket.lock().unwrap_or_else(|e| e.into_inner());
    s.write_all(&ws::frame(op, payload))
}

fn set_size(fd: i32, cols: u16, rows: u16) {
    let size: [u16; 4] = [rows, cols, 0, 0];
    unsafe {
        ioctl(fd, TIOCSWINSZ, size.as_ptr());
    }
}

fn raw(fd: i32) {
    let mut termios = [0u32; 64];
    let buf = termios.as_mut_ptr() as *mut u8;
    unsafe {
        if tcgetattr(fd, buf) == 0 {
            cfmakeraw(buf);
            tcsetattr(fd, TCSANOW, buf);
        }
    }
}

fn nonblocking(fd: i32) {
    unsafe {
        let flags = fcntl(fd, F_GETFL);
        if flags >= 0 {
            fcntl(fd, F_SETFL, flags | O_NONBLOCK);
        }
    }
}

struct Pty {
    master: fs::File,
    writer: fs::File,
    child: std::process::Child,
}

impl Pty {
    fn open(name: &str, cols: u16, rows: u16) -> Result<Pty, String> {
        let master = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/ptmx")
            .map_err(|e| format!("open /dev/ptmx: {}", e))?;
        let fd = master.as_raw_fd();
        let mut unlock: i32 = 0;
        if unsafe { ioctl(fd, TIOCSPTLCK, &mut unlock) } != 0 {
            return Err(format!(
                "unlock /dev/ptmx: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut number: u32 = 0;
        if unsafe { ioctl(fd, TIOCGPTN, &mut number) } != 0 {
            return Err(format!(
                "number /dev/ptmx: {}",
                std::io::Error::last_os_error()
            ));
        }
        let slave_path = format!("/dev/pts/{}", number);
        let slave = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&slave_path)
            .map_err(|e| format!("open {}: {}", slave_path, e))?;
        set_size(fd, cols, rows);
        raw(slave.as_raw_fd());
        let mut cmd = Command::new("zellij");
        cmd.arg("attach").arg(name);
        for (k, _) in env::vars() {
            if k.starts_with("ZELLIJ") {
                cmd.env_remove(k);
            }
        }
        if env::var("TERM").map(|t| t.is_empty()).unwrap_or(true) {
            cmd.env("TERM", "xterm-256color");
        }
        let stdin = slave.try_clone().map_err(|e| e.to_string())?;
        let stdout = slave.try_clone().map_err(|e| e.to_string())?;
        cmd.stdin(Stdio::from(stdin));
        cmd.stdout(Stdio::from(stdout));
        cmd.stderr(Stdio::from(slave));
        let child = unsafe {
            cmd.pre_exec(|| {
                if setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if ioctl(0, TIOCSCTTY, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
            cmd.spawn()
        }
        .map_err(|e| format!("spawn zellij attach {}: {}", name, e))?;
        let writer = master.try_clone().map_err(|e| e.to_string())?;
        Ok(Pty {
            master,
            writer,
            child,
        })
    }
}

struct Bridge(String);

impl Bridge {
    fn enter(name: &str) -> Bridge {
        *BRIDGES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(name.to_string())
            .or_insert(0) += 1;
        Bridge(name.to_string())
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        let mut map = BRIDGES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = map.get_mut(&self.0) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                map.remove(&self.0);
            }
        }
    }
}

fn number_after(text: &str, key: &str) -> Option<u16> {
    let at = text.find(&format!("\"{}\"", key))?;
    let rest = text[at + key.len() + 2..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn resize_of(text: &str) -> Option<(u16, u16)> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("resize ") {
        let mut parts = rest.split_whitespace();
        let cols = parts.next()?.parse().ok()?;
        let rows = parts.next()?.parse().ok()?;
        return Some((cols, rows));
    }
    if text.contains("\"resize\"") {
        let cols = number_after(text, "cols")?;
        let rows = number_after(text, "rows")?;
        return Some((cols, rows));
    }
    None
}

pub fn serve_ws(stream: &TcpStream, key: &str, mut input: impl Read, path: &str) {
    let name = match ws_name(path) {
        Some(n) => n,
        None => return,
    };
    let mut out = stream;
    if out.write_all(handshake(key).as_bytes()).is_err() {
        return;
    }
    let _ = stream.set_read_timeout(None);
    let _ = stream.set_write_timeout(None);
    let socket = match stream.try_clone() {
        Ok(s) => Arc::new(Mutex::new(s)),
        Err(_) => return,
    };
    let pty = match Pty::open(&name, 80, 24) {
        Ok(p) => p,
        Err(e) => {
            let _ = send(&socket, 1, format!("error {}", e).as_bytes());
            let _ = send(&socket, 8, &[]);
            return;
        }
    };
    let _bridge = Bridge::enter(&name);
    let Pty {
        master,
        writer,
        mut child,
    } = pty;
    let stop = Arc::new(AtomicBool::new(false));
    let reader_stop = Arc::clone(&stop);
    let reader_socket = Arc::clone(&socket);
    let reader = thread::spawn(move || {
        let mut master = master;
        nonblocking(master.as_raw_fd());
        let mut buf = [0u8; 8192];
        while !reader_stop.load(Ordering::Relaxed) {
            match master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if send(&reader_socket, 2, &buf[..n]).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(30));
                }
                Err(_) => break,
            }
        }
        let _ = send(&reader_socket, 8, &[]);
    });
    let mut writer = writer;
    loop {
        let (op, payload) = match ws::read_frame(&mut input) {
            Some(x) => x,
            None => break,
        };
        match op {
            1 => {
                let text = String::from_utf8_lossy(&payload);
                match resize_of(&text) {
                    Some((cols, rows)) => set_size(writer.as_raw_fd(), cols, rows),
                    None => {
                        let _ = writer.write_all(&payload);
                    }
                }
            }
            2 => {
                let _ = writer.write_all(&payload);
            }
            8 => {
                let _ = send(&socket, 8, &[]);
                break;
            }
            9 => {
                let _ = send(&socket, 10, &payload);
            }
            _ => {}
        }
    }
    stop.store(true, Ordering::Relaxed);
    let pid = child.id() as i32;
    unsafe {
        if kill(-pid, SIGKILL) != 0 {
            let _ = child.kill();
        }
    }
    let _ = child.wait();
    drop(writer);
    let _ = reader.join();
}
