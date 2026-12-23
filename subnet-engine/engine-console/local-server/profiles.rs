//! The profiles identity server, kept up for the console on demand.
//!
//! There is no systemd here: the way AI mode starts `ollama serve`, this
//! starts `profiles-identityd` itself the first time something asks for the
//! profiles API, waits for its port, and reuses it from then on. It never
//! starts it twice.
//!
//! The API is answered both over HTTP (`/api/profiles/...`, in `http`) and
//! over the console's unix socket (`profiles ...`, in `request`): the shell
//! reads the same answers from the socket it already talks to.

use std::env;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The identity server binary, by name: it is installed beside console-server.
pub const IDENTITYD: &str = "profiles-identityd";
/// The identity server's client binary.
pub const IDENTITY: &str = "profiles-identity";
/// The profiles CLI that owns the per-shell profiles.
pub const PROFILES: &str = "profiles";

/// The port the identity server listens on, when nothing overrides it.
pub const DEFAULT_PORT: u16 = 8443;

/// How long to wait for a started identity server to answer.
pub const WAIT: Duration = Duration::from_secs(30);

fn port() -> u16 {
    env::var("CONSOLE_PROFILES_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_PORT)
}

/// Where the identity server listens.
pub fn addr() -> String {
    format!("127.0.0.1:{}", port())
}

/// The URL the identity server answers on.
pub fn origin() -> String {
    format!("https://localhost:{}", port())
}

fn home() -> PathBuf {
    PathBuf::from(env::var("HOME").unwrap_or_else(|_| String::from(".")))
}

/// The identity server's config, data and certificates.
pub fn config_dir() -> PathBuf {
    match env::var("CONSOLE_PROFILES_DIR") {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => home().join(".config").join("profiles").join("identity"),
    }
}

pub fn config_path() -> PathBuf {
    config_dir().join("server.toml")
}

fn tls_chain() -> PathBuf {
    config_dir().join("chain.pem")
}

fn tls_key() -> PathBuf {
    config_dir().join("key.pem")
}

fn ca_path() -> PathBuf {
    config_dir().join("ca.pem")
}

fn token_path() -> PathBuf {
    config_dir().join("tokens")
}

fn profiles_bin() -> String {
    env::var("CONSOLE_PROFILES_BIN")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| String::from(PROFILES))
}

fn identity_bin() -> String {
    env::var("CONSOLE_PROFILES_IDENTITY")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| String::from(IDENTITY))
}

fn identityd_bin() -> String {
    env::var("CONSOLE_PROFILES_IDENTITYD")
        .ok()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| String::from(IDENTITYD))
}

/// What ensuring the identity server did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// It was already listening; nothing was started.
    Running,
    /// It was started and now answers.
    Started,
    /// It could not be started, or never answered.
    Failed(String),
}

impl State {
    pub fn up(&self) -> bool {
        matches!(self, Self::Running | Self::Started)
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Started => "started",
            Self::Failed(_) => "failed",
        }
    }

    /// The line a status shows.
    pub fn message(&self) -> String {
        match self {
            Self::Running => String::from("identity server ready"),
            Self::Started => String::from("identity server started"),
            Self::Failed(why) => {
                format!("identity server is not running and could not be started: {why}")
            }
        }
    }
}

#[derive(Default)]
struct Ensured {
    tried: bool,
    last: Option<State>,
}

static ENSURED: Mutex<Option<Ensured>> = Mutex::new(None);

/// Whether something accepts a connection at the server's address.
fn up() -> bool {
    let Ok(addr) = addr().parse::<SocketAddr>() else {
        return false;
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

/// Make sure the identity server answers, starting it at most once. Safe to
/// call on every request: a running server is only checked.
pub fn ensure() -> State {
    if up() {
        return State::Running;
    }
    let start_now = {
        let mut slot = ENSURED.lock().unwrap_or_else(|e| e.into_inner());
        let state = slot.get_or_insert_with(Ensured::default);
        if let Some(State::Failed(why)) = &state.last {
            return State::Failed(why.clone());
        }
        if state.tried {
            false
        } else {
            state.tried = true;
            true
        }
    };
    if start_now {
        match start() {
            Ok(()) => {
                // A server that is slow to answer may still be starting, so
                // only a success is remembered: the next call waits again
                // instead of giving up on a first start that took long.
                let answer = wait();
                if answer.up() {
                    remember(&answer);
                }
                answer
            }
            Err(why) => {
                // A start that failed will not succeed by retrying.
                let answer = State::Failed(why);
                remember(&answer);
                answer
            }
        }
    } else {
        wait()
    }
}

fn remember(state: &State) {
    let mut slot = ENSURED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ensured) = slot.as_mut() {
        ensured.last = Some(state.clone());
    }
}

fn wait() -> State {
    let deadline = Instant::now() + WAIT;
    loop {
        if up() {
            return State::Started;
        }
        if Instant::now() >= deadline {
            return State::Failed(format!(
                "{} did not answer within {}s",
                addr(),
                WAIT.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Quote one TOML string.
fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The server configuration written on first start.
///
/// `localhost` is the domain and the origin because it always resolves: the
/// server only listens on the loopback address, and its generated certificate
/// is for the origin's domain.
pub fn server_toml(dir: &Path, port: u16) -> String {
    let path = |p: &Path| toml_string(&p.to_string_lossy());
    format!(
        "# The profiles identity server. Written by console-server on first start.\n\
         bindaddress = \"127.0.0.1:{port}\"\n\
         domain = \"localhost\"\n\
         origin = \"https://localhost:{port}\"\n\
         db_path = {db}\n\
         tls_chain = {chain}\n\
         tls_key = {key}\n\
         log_level = \"info\"\n",
        db = path(&dir.join("kanidm.db")),
        chain = path(&dir.join("chain.pem")),
        key = path(&dir.join("key.pem")),
    )
}

/// Where a program is, by name on PATH or as a path.
fn program_path(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let path = PathBuf::from(program);
        return path.is_file().then_some(path);
    }
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
}

/// The identity server's web UI, as installed with the identity server: its
/// binary is in the package's bin directory, the UI under the same package's
/// share directory.
fn installed_ui() -> Option<PathBuf> {
    let exe = program_path(&identityd_bin())?;
    let package = exe.parent()?.parent()?;
    let ui = package
        .join("share")
        .join("profiles")
        .join("identity")
        .join("ui");
    ui.is_dir().then_some(ui)
}

/// Point the server's UI path at the installed web UI.
fn ensure_ui(dir: &Path) -> Result<(), String> {
    let ui = dir.join("ui");
    if ui.exists() {
        return Ok(());
    }
    let source = match env::var("CONSOLE_PROFILES_UI") {
        Ok(p) if !p.is_empty() => PathBuf::from(p),
        _ => installed_ui().ok_or_else(|| {
            String::from("cannot find the identity server's web UI; set CONSOLE_PROFILES_UI")
        })?,
    };
    std::os::unix::fs::symlink(&source, &ui)
        .map_err(|e| format!("cannot link {} to {}: {e}", source.display(), ui.display()))
}

/// Write the config and certificates if they are missing, then start the
/// server detached.
fn start() -> Result<(), String> {
    let dir = config_dir();
    for sub in [dir.clone(), dir.join("run")] {
        fs::create_dir_all(&sub).map_err(|e| format!("cannot make {}: {e}", sub.display()))?;
    }
    let config = config_path();
    if !config.exists() {
        fs::write(&config, server_toml(&dir, port()))
            .map_err(|e| format!("cannot write {}: {e}", config.display()))?;
    }
    if !tls_chain().exists() || !tls_key().exists() {
        let output = Command::new(identityd_bin())
            .arg("cert-generate")
            .arg("-c")
            .arg(&config)
            .output()
            .map_err(|e| format!("cannot run {}: {e}", identityd_bin()))?;
        if !output.status.success() {
            return Err(format!(
                "cert-generate failed: {}",
                last_line(&String::from_utf8_lossy(&output.stderr))
                    .or_else(|| last_line(&String::from_utf8_lossy(&output.stdout)))
                    .unwrap_or_else(|| String::from("no output"))
            ));
        }
    }
    ensure_ui(&dir)?;
    let log = dir.join("identityd.log");
    let out = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .map_err(|e| format!("cannot open {}: {e}", log.display()))?;
    let errors = out.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new(identityd_bin())
        .arg("server")
        .arg("-c")
        .arg(&config)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(errors))
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", identityd_bin()))?;
    // Reap it when it ends, without making this call wait for that.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn last_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .next_back()
        .map(String::from)
}

/// Run a command and take its whole stdout, or its error.
fn run(mut command: Command) -> Result<String, String> {
    match command.output() {
        Ok(output) if output.status.success() => {
            Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
        }
        Ok(output) => {
            let why = last_line(&String::from_utf8_lossy(&output.stderr))
                .unwrap_or_else(|| format!("exited with {}", output.status));
            Err(why)
        }
        Err(error) => Err(format!("cannot run: {error}")),
    }
}

fn profiles_run(args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(profiles_bin());
    command.args(args);
    run(command)
}

fn identity_command() -> Command {
    let mut command = Command::new(identity_bin());
    command
        .env("KANIDM_URL", origin())
        .env("KANIDM_CA_PATH", ca_path())
        .env("KANIDM_TOKEN_CACHE_PATH", token_path());
    command
}

fn identity_run(args: &[&str]) -> Result<String, String> {
    let state = ensure();
    if !state.up() {
        return Err(state.message());
    }
    let mut command = identity_command();
    command.args(args);
    run(command)
}

/// A JSON array of the non-empty lines of `text`.
fn json_lines(text: &str) -> String {
    let items: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(crate::jstr)
        .collect();
    format!("[{}]", items.join(","))
}

fn error(text: &str) -> String {
    format!("{{\"error\":{}}}", crate::jstr(text))
}

fn profile_names() -> Result<Vec<String>, String> {
    profiles_run(&["profile", "list", "--plain"]).map(|out| {
        out.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(String::from)
            .collect()
    })
}

fn profile_list() -> String {
    match profile_names() {
        Ok(names) => format!(
            "[{}]",
            names
                .iter()
                .map(|n| crate::jstr(n))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Err(_) => String::from("[]"),
    }
}

fn active_profile() -> Option<String> {
    env::var("PROFILES_PROFILE")
        .ok()
        .filter(|name| !name.is_empty())
}

fn current_name() -> String {
    match active_profile() {
        Some(name) => crate::jstr(&name),
        None => String::from("null"),
    }
}

fn status() -> String {
    let state = ensure();
    format!(
        "{{\"up\":{},\"state\":{},\"message\":{},\"addr\":{},\"origin\":{},\"config\":{},\"profiles\":{},\"current\":{}}}",
        state.up(),
        crate::jstr(state.name()),
        crate::jstr(&state.message()),
        crate::jstr(&addr()),
        crate::jstr(&origin()),
        crate::jstr(&config_path().to_string_lossy()),
        profile_list(),
        current_name(),
    )
}

fn current() -> String {
    let summary = match active_profile() {
        Some(_) => profiles_run(&["profile", "current", "--summary"]).ok(),
        None => None,
    };
    format!(
        "{{\"profile\":{},\"summary\":{}}}",
        current_name(),
        summary
            .map(|s| crate::jstr(&s))
            .unwrap_or_else(|| String::from("null")),
    )
}

fn identities() -> String {
    let profiles = profile_list();
    match identity_run(&["self", "whoami"]) {
        Ok(who) => format!(
            "{{\"profiles\":{},\"loggedIn\":true,\"accounts\":{}}}",
            profiles,
            json_lines(&who)
        ),
        Err(_) => format!(
            "{{\"profiles\":{},\"loggedIn\":false,\"accounts\":[]}}",
            profiles
        ),
    }
}

fn groups() -> String {
    match identity_run(&["group", "list"]) {
        Ok(out) => format!("{{\"groups\":{},\"error\":null}}", json_lines(&out)),
        Err(why) => format!("{{\"groups\":[],\"error\":{}}}", crate::jstr(&why)),
    }
}

fn token() -> String {
    match identity_run(&["self", "whoami"]) {
        Ok(who) => format!("{{\"present\":true,\"identity\":{}}}", crate::jstr(&who)),
        Err(_) => String::from("{\"present\":false,\"identity\":null}"),
    }
}

/// Log this terminal in to the identity server, keeping the token under the
/// profiles config.
fn login(name: &str, password: &str) -> String {
    let state = ensure();
    if !state.up() {
        return format!(
            "{{\"ok\":false,\"error\":{}}}",
            crate::jstr(&state.message())
        );
    }
    let mut command = identity_command();
    command
        .args(["-D", name, "login"])
        .env("KANIDM_PASSWORD", password);
    match run(command) {
        Ok(_) => format!("{{\"ok\":true,\"identity\":{}}}", crate::jstr(name)),
        Err(why) => format!("{{\"ok\":false,\"error\":{}}}", crate::jstr(&why)),
    }
}

/// Where to sign in (or create the first admin password) on the identity
/// server, and with which CA.
fn pair() -> String {
    format!(
        "{{\"url\":{},\"ca\":{},\"admin\":{}}}",
        crate::jstr(&format!("{}/ui", origin())),
        crate::jstr(&ca_path().to_string_lossy()),
        crate::jstr("run `profiles-identityd recover-account admin` for the first admin password"),
    )
}

struct Answer {
    code: u16,
    body: String,
}

impl Answer {
    fn new(code: u16, body: String) -> Self {
        Self { code, body }
    }

    fn error(code: u16, text: &str) -> Self {
        Self::new(code, error(text))
    }
}

/// The shell plan for switching this terminal to `name`: the JSON
/// `profiles env` prints, which the shell applies.
fn switch(name: &str) -> Answer {
    match profile_names() {
        Ok(names) if !names.iter().any(|n| n == name) => {
            Answer::error(404, &format!("no profile {name}"))
        }
        Err(why) => Answer::error(503, &why),
        Ok(_) => match profiles_run(&["env", name, "--json"]) {
            Ok(plan) if plan.is_empty() => Answer::new(200, String::from("{}")),
            Ok(plan) => Answer::new(200, plan),
            Err(why) => Answer::error(503, &why),
        },
    }
}

/// One profiles request over the console's unix socket. Answers JSON.
pub fn request(words: &[&str]) -> String {
    match words {
        [] | ["status"] => status(),
        ["identities"] => identities(),
        ["groups"] => groups(),
        ["current"] => current(),
        ["token"] => token(),
        ["token", name, password] => login(name, password),
        ["pair"] => pair(),
        ["switch", name] => switch(name).body,
        _ => error("unknown profiles request"),
    }
}

/// One profiles request over HTTP, under `/api/profiles`.
pub fn http(method: &str, path: &str, body: &[u8]) -> Option<(u16, String, Vec<u8>)> {
    let clean = path.split('?').next().unwrap_or("");
    let rest = clean.strip_prefix("/api/profiles")?;
    let words: Vec<&str> = rest.split('/').filter(|word| !word.is_empty()).collect();
    let text = String::from_utf8_lossy(body).to_string();
    let answer = match (method, words.as_slice()) {
        ("GET", []) | ("GET", ["status"]) => Answer::new(200, status()),
        ("GET", ["identities"]) => Answer::new(200, identities()),
        ("GET", ["groups"]) => Answer::new(200, groups()),
        ("GET", ["current"]) => Answer::new(200, current()),
        ("GET", ["token"]) => Answer::new(200, token()),
        ("GET", ["pair"]) => Answer::new(200, pair()),
        ("POST", ["switch"]) => match crate::terminal::json_string(&text, "name") {
            Some(name) => switch(&name),
            None => Answer::error(400, "switch needs {\"name\":\"profile\"}"),
        },
        ("POST", ["token"]) => {
            match (
                crate::terminal::json_string(&text, "name"),
                crate::terminal::json_string(&text, "password"),
            ) {
                (Some(name), Some(password)) => Answer::new(200, login(&name, &password)),
                _ => Answer::error(400, "token needs {\"name\":...,\"password\":...}"),
            }
        }
        ("GET", _) | ("POST", _) => Answer::error(405, &format!("no {method} route")),
        _ => Answer::error(405, "method not allowed"),
    };
    Some((
        answer.code,
        String::from("application/json; charset=utf-8"),
        answer.body.into_bytes(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_strings_are_quoted_and_escaped() {
        assert_eq!(toml_string("plain"), "\"plain\"");
        assert_eq!(toml_string("a\"b"), "\"a\\\"b\"");
        assert_eq!(toml_string("a\\b"), "\"a\\\\b\"");
        assert_eq!(toml_string("a\nb"), "\"a\\nb\"");
    }

    #[test]
    fn the_config_keeps_everything_under_its_directory() {
        let text = server_toml(Path::new("/home/u/.config/profiles/identity"), 8443);
        assert!(text.contains("bindaddress = \"127.0.0.1:8443\""));
        assert!(text.contains("origin = \"https://localhost:8443\""));
        assert!(text.contains("db_path = \"/home/u/.config/profiles/identity/kanidm.db\""));
        assert!(text.contains("tls_chain = \"/home/u/.config/profiles/identity/chain.pem\""));
        assert!(text.contains("tls_key = \"/home/u/.config/profiles/identity/key.pem\""));
    }

    #[test]
    fn a_port_override_reaches_the_address_and_the_origin() {
        let text = server_toml(Path::new("/d"), 9443);
        assert!(text.contains("127.0.0.1:9443"));
        assert!(text.contains("https://localhost:9443"));
    }

    #[test]
    fn lines_become_a_json_array() {
        assert_eq!(json_lines("a\n\nb\n"), "[\"a\",\"b\"]");
        assert_eq!(json_lines(""), "[]");
        assert_eq!(json_lines("with \"quote\""), "[\"with \\\"quote\\\"\"]");
    }

    #[test]
    fn a_state_names_and_messages_itself() {
        assert_eq!(State::Running.name(), "running");
        assert!(State::Started.up());
        assert!(!State::Failed(String::from("no binary")).up());
        assert!(State::Failed(String::from("no binary"))
            .message()
            .contains("no binary"));
    }

    #[test]
    fn other_paths_are_not_profiles_routes() {
        assert!(http("GET", "/api/terminal/sessions", b"").is_none());
        assert!(http("GET", "/index.html", b"").is_none());
    }

    #[test]
    fn unknown_routes_answer_without_starting_the_server() {
        let (code, _, _) = http("GET", "/api/profiles/nope", b"").expect("a profiles route");
        assert_eq!(code, 405);
    }

    #[test]
    fn a_switch_without_a_name_is_a_bad_request() {
        let (code, _, body) =
            http("POST", "/api/profiles/switch", b"{}").expect("a profiles route");
        assert_eq!(code, 400);
        assert!(String::from_utf8_lossy(&body).contains("switch needs"));
    }

    #[test]
    fn a_token_without_a_password_is_a_bad_request() {
        let (code, _, _) =
            http("POST", "/api/profiles/token", b"{\"name\":\"admin\"}").expect("a profiles route");
        assert_eq!(code, 400);
    }

    #[test]
    fn the_socket_answers_unknown_requests_with_json() {
        let text = request(&["bogus"]);
        assert!(text.starts_with("{\"error\""));
    }
}
