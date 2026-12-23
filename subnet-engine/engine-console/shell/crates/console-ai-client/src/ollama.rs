//! Keeping the local Ollama daemon up for AI mode.
//!
//! A local model is useless when nothing serves it. [`OllamaDaemon`] checks
//! the port first, reuses a daemon that already runs, and only otherwise
//! starts `ollama serve` as a detached child: no stdin, its output in a log
//! under the state directory, and no waiting on its exit. It waits a few
//! seconds for the port, then reports whether the daemon answered.
//!
//! It never starts the daemon twice: the flag lives in the value, so every
//! later call only waits on (or reports) the first start.

use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Where Ollama listens by default.
pub const OLLAMA_ADDR: &str = "127.0.0.1:11434";

/// How long to wait for a started daemon to answer.
pub const OLLAMA_WAIT: Duration = Duration::from_secs(5);

/// Where the `ollama serve` output goes.
pub fn log_path() -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("state"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    state.join("console").join("ollama.log")
}

/// Whether something accepts a connection at `addr`.
pub fn listening(addr: &str) -> bool {
    let Ok(addrs) = addr.to_socket_addrs() else {
        return false;
    };
    addrs.into_iter().any(|socket| {
        TcpStream::connect_timeout(&socket, Duration::from_millis(200)).is_ok()
    })
}

/// What ensuring the daemon did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Daemon {
    /// It was already listening; nothing was started.
    Running,
    /// It was started and now answers.
    Started,
    /// It could not be started, or never answered.
    Failed(String),
}

impl Daemon {
    /// The line the status box shows.
    pub fn message(&self) -> String {
        match self {
            Self::Running => String::from("ollama ready"),
            Self::Started => String::from("ollama started"),
            Self::Failed(why) => {
                format!("ollama is not running and could not be started: {why}")
            }
        }
    }
}

/// The command that starts the daemon, and where its output goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Starter {
    /// The executable.
    pub program: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// The file its stdout and stderr are appended to.
    pub log: PathBuf,
}

impl Starter {
    /// `ollama serve`, logging under the state directory.
    pub fn ollama() -> Self {
        Self {
            program: String::from("ollama"),
            args: vec![String::from("serve")],
            log: log_path(),
        }
    }

    /// Any command, for tests or another local runtime.
    pub fn command(program: impl Into<String>, args: &[&str], log: PathBuf) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
            log,
        }
    }
}

/// The daemon's port, the command that serves it, and whether it was started.
pub struct OllamaDaemon {
    addr: String,
    starter: Starter,
    wait: Duration,
    started: bool,
    last: Option<Daemon>,
    probe: Box<dyn FnMut(&str) -> bool>,
}

impl Default for OllamaDaemon {
    fn default() -> Self {
        Self::new()
    }
}

impl OllamaDaemon {
    /// The real daemon: Ollama on its default port.
    pub fn new() -> Self {
        Self {
            addr: String::from(OLLAMA_ADDR),
            starter: Starter::ollama(),
            wait: OLLAMA_WAIT,
            started: false,
            last: None,
            probe: Box::new(listening),
        }
    }

    /// A daemon at another address, started by another command, waiting
    /// differently: what tests use.
    pub fn with(addr: impl Into<String>, starter: Starter, wait: Duration) -> Self {
        Self {
            addr: addr.into(),
            starter,
            wait,
            started: false,
            last: None,
            probe: Box::new(listening),
        }
    }

    /// Replace the port check, so a test can decide when it comes up.
    pub fn probe_with(mut self, probe: Box<dyn FnMut(&str) -> bool>) -> Self {
        self.probe = probe;
        self
    }

    /// Make sure the daemon answers, starting it at most once. Safe to call
    /// on every AI mode start: a running daemon is only checked.
    pub fn ensure(&mut self) -> Daemon {
        if (self.probe)(&self.addr) {
            let answer = Daemon::Running;
            self.last = Some(answer.clone());
            return answer;
        }
        if let Some(failed @ Daemon::Failed(_)) = &self.last {
            return failed.clone();
        }
        if self.started {
            return self.wait_for();
        }
        self.started = true;
        if let Err(error) = self.spawn() {
            let answer = Daemon::Failed(error);
            self.last = Some(answer.clone());
            return answer;
        }
        self.wait_for()
    }

    fn wait_for(&mut self) -> Daemon {
        let deadline = Instant::now() + self.wait;
        loop {
            if (self.probe)(&self.addr) {
                let answer = Daemon::Started;
                self.last = Some(answer.clone());
                return answer;
            }
            if Instant::now() >= deadline {
                let answer = Daemon::Failed(format!(
                    "{} did not answer within {}s",
                    self.addr,
                    self.wait.as_secs()
                ));
                self.last = Some(answer.clone());
                return answer;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Start the command detached: no stdin, output to the log, never wait.
    fn spawn(&self) -> Result<(), String> {
        if let Some(parent) = self.starter.log.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("cannot make {}: {error}", parent.display()))?;
        }
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.starter.log)
            .map_err(|error| format!("cannot open {}: {error}", self.starter.log.display()))?;
        let errors = log.try_clone().map_err(|error| error.to_string())?;
        let mut child = std::process::Command::new(self.starter.program.as_str())
            .args(&self.starter.args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::from(log))
            .stderr(std::process::Stdio::from(errors))
            .spawn()
            .map_err(|error| format!("cannot run {}: {error}", self.starter.program))?;
        // Reap it when it ends, without making this call wait for that.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::net::TcpListener;
    use std::rc::Rc;

    fn free_addr() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        listener.local_addr().expect("its address").to_string()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("console-ollama-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the temp dir");
        dir
    }

    #[test]
    fn a_listening_port_is_reused_without_starting_anything() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let addr = listener.local_addr().expect("its address").to_string();
        let starter = Starter::command("/nonexistent/ollama", &[], PathBuf::from("/tmp/unused.log"));
        let mut daemon = OllamaDaemon::with(addr, starter, Duration::from_millis(200));
        assert_eq!(daemon.ensure(), Daemon::Running);
    }

    #[test]
    fn it_starts_at_most_once() {
        let dir = temp_dir("once");
        let marker = dir.join("runs");
        let log = dir.join("serve.log");
        let command = format!("echo ran >> '{}'", marker.display());
        let starter = Starter::command("sh", &["-c", command.as_str()], log);
        let mut daemon = OllamaDaemon::with(free_addr(), starter, Duration::from_millis(150));
        assert!(matches!(daemon.ensure(), Daemon::Failed(_)));
        assert!(matches!(daemon.ensure(), Daemon::Failed(_)));
        std::thread::sleep(Duration::from_millis(100));
        let runs = std::fs::read_to_string(&marker).unwrap_or_default();
        assert_eq!(runs.lines().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_command_is_a_clear_error() {
        let dir = temp_dir("missing");
        let starter = Starter::command("/nonexistent/ollama", &[], dir.join("serve.log"));
        let mut daemon = OllamaDaemon::with(free_addr(), starter, Duration::from_millis(50));
        match daemon.ensure() {
            Daemon::Failed(why) => assert!(why.contains("cannot run")),
            other => panic!("expected a failure, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_port_that_comes_up_is_started() {
        let dir = temp_dir("comes-up");
        let calls = Rc::new(Cell::new(0));
        let seen = Rc::clone(&calls);
        let starter = Starter::command("sh", &["-c", "true"], dir.join("serve.log"));
        let mut daemon = OllamaDaemon::with("fake:1", starter, Duration::from_millis(500))
            .probe_with(Box::new(move |_| {
                seen.set(seen.get() + 1);
                seen.get() > 2
            }));
        assert_eq!(daemon.ensure(), Daemon::Started);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_failure_message_is_the_status_line() {
        assert_eq!(Daemon::Running.message(), "ollama ready");
        assert_eq!(Daemon::Started.message(), "ollama started");
        assert_eq!(
            Daemon::Failed(String::from("no binary")).message(),
            "ollama is not running and could not be started: no binary"
        );
    }

    #[test]
    fn the_log_lives_under_the_console_state() {
        assert!(log_path().ends_with("console/ollama.log"));
    }
}
