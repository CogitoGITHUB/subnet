//! Per-command process statistics.
//!
//! While a command runs its process is sampled from `/proc`: user and system
//! CPU, peak resident memory, thread count and the bytes it read and wrote.
//! The last sample is kept on the pair's [`PairInfo`] so the numbers stay
//! readable after the process exits. [`stamp`] is the one-line form for a box
//! edge, [`info_box`] the boxed table the info overlay shows.

use crate::box_frame::BoxFrame;
use crate::pair_screen::PairInfo;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcStats {
    pub pid: u32,
    pub user_cpu: Duration,
    pub sys_cpu: Duration,
    pub peak_rss_kb: u64,
    pub threads: u32,
    pub io_read: u64,
    pub io_write: u64,
}

fn clock_ticks() -> u64 {
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks > 0 { ticks as u64 } else { 100 }
}

fn page_size() -> u64 {
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if size > 0 { size as u64 } else { 4096 }
}

/// Read one number from `/proc/<pid>/status`, in kB.
fn status_kb(status: &str, name: &str) -> Option<u64> {
    status.lines().find_map(|line| {
        let rest = line.strip_prefix(name)?.trim();
        rest.split_whitespace().next()?.parse().ok()
    })
}

/// Read one byte count from `/proc/<pid>/io`.
fn io_bytes(io: &str, name: &str) -> Option<u64> {
    io.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        if key == name { value.trim().parse().ok() } else { None }
    })
}

/// Sample the process `pid`, or `None` when it is gone or unreadable.
pub fn read(pid: u32) -> Option<ProcStats> {
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid)).ok()?;
    let close = stat.rfind(')')?;
    let rest: Vec<&str> = stat[close + 1..].split_whitespace().collect();
    let field = |number: usize| -> Option<u64> { rest.get(number.checked_sub(3)?)?.parse().ok() };
    let hz = clock_ticks() as f64;
    let user_ticks = field(14).unwrap_or(0);
    let sys_ticks = field(15).unwrap_or(0);
    let threads = field(20).unwrap_or(0) as u32;
    let rss_pages = field(24).unwrap_or(0);
    let status = std::fs::read_to_string(format!("/proc/{}/status", pid)).unwrap_or_default();
    let rss_kb = status_kb(&status, "VmHWM:")
        .unwrap_or_else(|| rss_pages.saturating_mul(page_size()) / 1024);
    let io = std::fs::read_to_string(format!("/proc/{}/io", pid)).unwrap_or_default();
    let read = io_bytes(&io, "read_bytes")
        .or_else(|| io_bytes(&io, "rchar"))
        .unwrap_or(0);
    let write = io_bytes(&io, "write_bytes")
        .or_else(|| io_bytes(&io, "wchar"))
        .unwrap_or(0);
    Some(ProcStats {
        pid,
        user_cpu: Duration::from_secs_f64(user_ticks as f64 / hz),
        sys_cpu: Duration::from_secs_f64(sys_ticks as f64 / hz),
        peak_rss_kb: rss_kb,
        threads,
        io_read: read,
        io_write: write,
    })
}

/// Bytes in a short human form: `512B`, `1.2k`, `3.4M`.
pub fn human_bytes(count: u64) -> String {
    const UNITS: [&str; 5] = ["B", "k", "M", "G", "T"];
    let mut value = count as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{}B", count)
    } else {
        format!("{:.1}{}", value, UNITS[unit])
    }
}

/// `2.31s` when finished, `2.3s…` while still running.
pub fn time_text(info: &PairInfo) -> String {
    match info.duration {
        Some(span) => format!("{:.2}s", span.as_secs_f64()),
        None => format!("{:.1}s…", info.started.elapsed().as_secs_f64()),
    }
}

/// `exit 0`, `exit 2`, `stopped`, or empty while the exit is unknown.
pub fn exit_text(info: &PairInfo) -> String {
    match info.exit {
        Some(Some(number)) => format!("exit {}", number),
        Some(None) => String::from("stopped"),
        None => String::new(),
    }
}

/// `-` when nothing was sampled, else the peak memory.
fn memory_text(stats: &ProcStats) -> String {
    if stats.peak_rss_kb == 0 {
        String::from("-")
    } else {
        human_bytes(stats.peak_rss_kb * 1024)
    }
}

fn io_text(stats: &ProcStats) -> String {
    if stats.io_read + stats.io_write == 0 {
        String::from("-")
    } else {
        format!(
            "{} read  {} write",
            human_bytes(stats.io_read),
            human_bytes(stats.io_write)
        )
    }
}

/// The one-line stamp for a box edge: time, exit, then the process facts.
pub fn stamp(info: &PairInfo) -> String {
    let mut parts = vec![time_text(info)];
    let exit = exit_text(info);
    if !exit.is_empty() {
        parts.push(exit);
    }
    if let Some(stats) = &info.stats {
        parts.push(format!("{}thr", stats.threads));
        parts.push(format!("mem {}", memory_text(stats)));
        if stats.io_read + stats.io_write > 0 {
            parts.push(format!(
                "io {}/{}",
                human_bytes(stats.io_read),
                human_bytes(stats.io_write)
            ));
        }
    }
    parts.join(" · ")
}

/// The info table rows: one labelled line per fact.
pub fn info_lines(info: &PairInfo, rows: usize) -> Vec<String> {
    let dash = String::from("-");
    let cpu = match &info.stats {
        Some(stats) => format!(
            "{:.2}s user  {:.2}s sys",
            stats.user_cpu.as_secs_f64(),
            stats.sys_cpu.as_secs_f64()
        ),
        None => dash.clone(),
    };
    let memory = match &info.stats {
        Some(stats) => format!("{} peak", memory_text(stats)),
        None => dash.clone(),
    };
    let threads = match &info.stats {
        Some(stats) => stats.threads.to_string(),
        None => dash.clone(),
    };
    let io = match &info.stats {
        Some(stats) => io_text(stats),
        None => dash.clone(),
    };
    let pid = info.pid.map(|pid| pid.to_string()).unwrap_or(dash);
    let exit = match info.exit {
        Some(Some(number)) => number.to_string(),
        Some(None) => String::from("stopped"),
        None => String::from("-"),
    };
    vec![
        format!("time    {}", time_text(info)),
        format!("exit    {}", exit),
        format!("pid     {}", pid),
        format!("cpu     {}", cpu),
        format!("memory  {}", memory),
        format!("threads {}", threads),
        format!("io      {}", io),
        format!("by      {}", info.by),
        format!("cwd     {}", info.cwd),
        format!("rows    {}", rows),
    ]
}

/// The boxed info table for pair `index`.
pub fn info_box(index: usize, info: &PairInfo, rows: usize) -> BoxFrame {
    BoxFrame {
        title: format!("info {}", index + 1),
        rows: info_lines(info, rows),
    }
}
