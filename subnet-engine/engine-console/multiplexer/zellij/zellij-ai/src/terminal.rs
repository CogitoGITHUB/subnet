//! Raw terminal mode, size and input waiting.
//!
//! Unix uses nix termios/poll; other platforms fall back to line input so the
//! crate still compiles everywhere the zellij workspace does.

use std::io;

pub const ENTER_SCREEN: &str = "\x1b[?1049h\x1b[?25l\x1b[?2004h";
pub const LEAVE_SCREEN: &str = "\x1b[?2004l\x1b[?25h\x1b[?1049l";

pub fn is_tty() -> bool {
    use std::io::IsTerminal;
    io::stdin().is_terminal()
}

#[cfg(unix)]
mod raw {
    use super::*;
    use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
    use nix::sys::termios::{
        tcgetattr, tcsetattr, ControlFlags, InputFlags, LocalFlags, OutputFlags, SetArg,
        SpecialCharacterIndices, Termios,
    };
    use std::io::{self, Read};
    use std::os::fd::AsFd;

    pub struct RawGuard {
        original: Termios,
    }

    impl RawGuard {
        pub fn enter() -> anyhow::Result<Self> {
            let stdin = io::stdin();
            let original = tcgetattr(&stdin)?;
            let mut raw = tcgetattr(&stdin)?;
            raw.local_flags &=
                !(LocalFlags::ECHO | LocalFlags::ICANON | LocalFlags::ISIG | LocalFlags::IEXTEN);
            raw.input_flags &= !(InputFlags::IXON | InputFlags::ICRNL);
            raw.output_flags |= OutputFlags::OPOST;
            raw.control_flags &= !ControlFlags::CSIZE;
            raw.control_flags |= ControlFlags::CS8;
            raw.control_chars[SpecialCharacterIndices::VMIN as usize] = 1;
            raw.control_chars[SpecialCharacterIndices::VTIME as usize] = 0;
            tcsetattr(&stdin, SetArg::TCSANOW, &raw)?;
            Ok(RawGuard { original })
        }
    }

    impl Drop for RawGuard {
        fn drop(&mut self) {
            let _ = tcsetattr(io::stdin(), SetArg::TCSANOW, &self.original);
        }
    }

    pub fn size() -> (u16, u16) {
        let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
        let ok = unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut ws) } == 0;
        if ok && ws.ws_col > 0 && ws.ws_row > 0 {
            (ws.ws_col, ws.ws_row)
        } else {
            (80, 24)
        }
    }

    /// Wait up to `timeout_ms` for input on stdin; true when there is some.
    pub fn wait_for_input(timeout_ms: u16) -> bool {
        let stdin = io::stdin();
        let mut fds = [PollFd::new(stdin.as_fd(), PollFlags::POLLIN)];
        matches!(poll(&mut fds, PollTimeout::from(timeout_ms)), Ok(n) if n > 0)
    }

    pub fn read_input(buf: &mut [u8]) -> io::Result<usize> {
        io::stdin().read(buf)
    }
}

#[cfg(not(unix))]
mod raw {
    use super::*;
    use std::io::{self, Read};

    pub struct RawGuard;

    impl RawGuard {
        pub fn enter() -> anyhow::Result<Self> {
            Ok(RawGuard)
        }
    }

    pub fn size() -> (u16, u16) {
        (80, 24)
    }

    pub fn wait_for_input(_timeout_ms: u16) -> bool {
        true
    }

    pub fn read_input(buf: &mut [u8]) -> io::Result<usize> {
        io::stdin().read(buf)
    }
}

pub use raw::{read_input, size, wait_for_input, RawGuard};
