//! Talking to the console server: one line out, one line back on its socket.
//!
//! The settings TUI never starts the identity server itself; it asks
//! console-server, which owns that, the same way every shell does.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

/// The console server's socket for a given home and override.
pub fn socket_at(home: &Path, override_path: Option<&str>) -> PathBuf {
    match override_path {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => home
            .join(".local")
            .join("state")
            .join("console")
            .join("server.sock"),
    }
}

/// The console server's socket, the same one every console program uses.
pub fn socket_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| String::from("."));
    let override_path = std::env::var("CONSOLE_SERVER_SOCKET").ok();
    socket_at(Path::new(&home), override_path.as_deref())
}

/// Send one request line and read the one answer line.
pub fn ask(line: &str) -> Result<String, String> {
    let path = socket_path();
    let mut stream =
        UnixStream::connect(&path).map_err(|e| format!("no server at {}: {e}", path.display()))?;
    stream
        .write_all(line.as_bytes())
        .and_then(|()| stream.write_all(b"\n"))
        .map_err(|e| e.to_string())?;
    let mut answer = String::new();
    BufReader::new(&stream)
        .read_line(&mut answer)
        .map_err(|e| e.to_string())?;
    Ok(answer.trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_socket_lives_under_the_console_state() {
        assert_eq!(
            socket_at(Path::new("/home/u"), None),
            PathBuf::from("/home/u/.local/state/console/server.sock")
        );
    }

    #[test]
    fn an_override_wins() {
        assert_eq!(
            socket_at(Path::new("/home/u"), Some("/tmp/s.sock")),
            PathBuf::from("/tmp/s.sock")
        );
        assert_eq!(
            socket_at(Path::new("/home/u"), Some("")),
            PathBuf::from("/home/u/.local/state/console/server.sock")
        );
    }
}
