use std::collections::HashMap;
use std::fs;
use std::sync::Mutex;
use std::time::Instant;

type Seen = HashMap<u32, (u64, Instant, u64)>;

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

fn read(path: &str) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn field(text: &str, key: &str) -> String {
    text.lines()
        .find_map(|l| l.strip_prefix(key))
        .map(|v| v.trim().to_string())
        .unwrap_or_default()
}

fn mb(text: &str, key: &str) -> u64 {
    field(text, key)
        .split_whitespace()
        .next()
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(0)
        / 1024
}

pub fn cores() -> String {
    let c = read("/sys/devices/system/cpu/present");
    match c.trim() {
        "" => String::from("0-7"),
        t => t.to_string(),
    }
}

fn name(pid: u32) -> Option<String> {
    let raw = read(&format!("/proc/{pid}/cmdline"));
    let args: Vec<&str> = raw.split('\0').collect();
    let exe = args[0].rsplit('/').next()?;
    if exe == "rustc" {
        let i = args.iter().position(|a| *a == "--crate-name")?;
        return args.get(i + 1).map(|s| s.to_string());
    }
    let tool = ["ld.lld", "lld", "clang", "clang++"].contains(&exe)
        || exe.starts_with("build-script");
    tool.then(|| exe.to_string())
}

pub fn rows() -> Vec<String> {
    let Ok(mut guard) = SEEN.lock() else {
        return Vec::new();
    };
    let seen = guard.get_or_insert_with(HashMap::new);
    let mut list: Vec<(u64, String)> = Vec::new();
    let mut live: Vec<u32> = Vec::new();
    let mut allowed = String::from("-");
    for e in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let file = e.file_name();
        let Ok(pid) = file.to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Some(who) = name(pid) else { continue };
        let stat = read(&format!("/proc/{pid}/stat"));
        let Some((_, rest)) = stat.rsplit_once(')') else {
            continue;
        };
        let f: Vec<&str> = rest.split_whitespace().collect();
        if f.len() < 17 {
            continue;
        }
        let ticks = f[11].parse::<u64>().unwrap_or(0)
            + f[12].parse::<u64>().unwrap_or(0);
        let now = Instant::now();
        let old = seen.entry(pid).or_insert((ticks, now, 0));
        let dt = old.1.elapsed().as_secs_f64();
        if dt >= 1.0 {
            let used = ticks.saturating_sub(old.0) as f64;
            *old = (ticks, Instant::now(), (used / dt) as u64);
        }
        let pct = old.2;
        let st = read(&format!("/proc/{pid}/status"));
        allowed = field(&st, "Cpus_allowed_list:");
        live.push(pid);
        let ram = mb(&st, "VmRSS:");
        let swap = mb(&st, "VmSwap:");
        list.push((
            pct,
format!("{:<16} {:>4} {:>6} {:>6}", who.chars().take(16).collect::<String>(), format!("{pct}%"), format!("{ram}M"), format!("{swap}M")),
        ));
    }
    seen.retain(|p, _| live.contains(p));
    list.sort_by(|a, b| b.0.cmp(&a.0));
    let busy = list.iter().map(|x| x.0).sum::<u64>() as f64 / 100.0;
    let m = read("/proc/meminfo");
    let free = mb(&m, "MemAvailable:");
    let total = mb(&m, "MemTotal:");
    let st = mb(&m, "SwapTotal:");
    let su = st.saturating_sub(mb(&m, "SwapFree:"));
    let all = cores();
    let mut out = vec![
        format!("cores  {busy:.1} busy, on {allowed} of {all}"),
        format!("ram    {free}MB free of {total}MB"),
        format!("swap   {su}MB used of {st}MB"),
    ];
if !list.is_empty() {
out.push(format!("{:<16} {:>4} {:>6} {:>6}", "crate", "cpu", "ram", "swap"));
out.push("─".repeat(35));
}
out.extend(list.into_iter().take(6).map(|x| x.1));
    out
}
