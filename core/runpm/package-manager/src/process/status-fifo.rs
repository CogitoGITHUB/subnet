//! status-fifo -- the status fifo protocol: create the fifo, open the
//! read end, and say what a status line may contain. It must not spawn a
//! child, kill a tree, or decide what the line means.

use std::fmt;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread::{self, JoinHandle};

/// An exit line: `EXIT:` followed by the wrapper command's exit code.
pub const EXIT_LINE_PREFIX: &str = "EXIT:";

/// A killed line: the wrapper reported a signal instead of an exit.
pub const KILLED_LINE_PREFIX: &str = "KILLED:";

/// Never a line and never printed raw: it is what the channel carries when
/// opening the read end failed, so a failed open reads as a death with a
/// reason.
pub const OPENER_FAILED_PREFIX: &str = "OPENER-FAILED: ";

/// What can go wrong while creating the status fifo.
#[derive(Debug)]
pub enum StatusFifoError {
    /// The `mkfifo` helper could not be spawned or waited for.
    Io(io::Error),
    /// The fifo was not there after `mkfifo` returned.
    Config {
        message: &'static str,
        operation: String,
    },
}

impl fmt::Display for StatusFifoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::Config { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for StatusFifoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Config { .. } => None,
        }
    }
}

impl From<io::Error> for StatusFifoError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// The code an `EXIT` line carries, or `None` for every other line.
pub fn status_line_exit_code(line: &str) -> Option<u32> {
    let digits = line.strip_prefix(EXIT_LINE_PREFIX)?;

    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }

    digits.parse().ok()
}

/// Did the wrapper report a signal instead of an exit?
pub fn status_line_killed(line: &str) -> bool {
    line.starts_with(KILLED_LINE_PREFIX)
}

/// Create the status fifo with `mkfifo_exe`.
///
/// The three stdio pipes must be closed: this runs once per subprocess call,
/// and leaving them open leaks three file descriptors on every call.
pub fn make_status_fifo(
    mkfifo_exe: &Path,
    fifo_path: &Path,
    operation: &str,
) -> Result<(), StatusFifoError> {
    let mut child = Command::new(mkfifo_exe)
        .arg(fifo_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    drop(child.stdin.take());
    drop(child.stdout.take());
    drop(child.stderr.take());
    let _status = child.wait()?;

    if !fifo_path.exists() {
        return Err(StatusFifoError::Config {
            message: "could not create status fifo",
            operation: operation.to_owned(),
        });
    }

    Ok(())
}

/// Open the read end in its own thread and put the one line it reads on
/// `line_ch`.
///
/// Opening blocks until the wrapper's first act, so it cannot happen on the
/// caller's thread. Every exit goes on the channel, failure included:
/// `None` means end of file, and an `OPENER-FAILED: ...` line means the open
/// itself failed.
pub fn open_status_line(status_path: &Path, line_ch: Sender<Option<String>>) -> JoinHandle<()> {
    let status_path = status_path.to_path_buf();

    thread::spawn(move || {
        let message = match read_status_line(&status_path) {
            Ok(line) => line,
            Err(err) => Some(format!("{}{}", OPENER_FAILED_PREFIX, err)),
        };

        let _ = line_ch.send(message);
    })
}

fn read_status_line(status_path: &Path) -> io::Result<Option<String>> {
    let file = File::open(status_path)?;
    let mut reader = BufReader::new(file);

    read_line_any(&mut reader)
}

/// Read one line the way Racket's `read-line` in `'any` mode does: a line ends
/// at a linefeed, a carriage return, or a carriage-return linefeed.
fn read_line_any<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let mut terminated = false;

    loop {
        let buffer = reader.fill_buf()?;

        if buffer.is_empty() {
            break;
        }

        match buffer[0] {
            b'\n' => {
                reader.consume(1);
                terminated = true;
                break;
            }
            b'\r' => {
                reader.consume(1);
                terminated = true;

                if reader.fill_buf()?.first() == Some(&b'\n') {
                    reader.consume(1);
                }

                break;
            }
            byte => {
                bytes.push(byte);
                reader.consume(1);
            }
        }
    }

    if !terminated && bytes.is_empty() {
        Ok(None)
    } else {
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }
}
