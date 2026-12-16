use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

pub struct Pkg {
    pub name: String,
    pub state: String,
}

pub fn data_home() -> PathBuf {
    match std::env::var("XDG_DATA_HOME") {
        Ok(d) if !d.is_empty() => PathBuf::from(d),
        _ => PathBuf::from(std::env::var("HOME").unwrap_or_default())
            .join(".local/share"),
    }
}

pub fn root() -> Option<PathBuf> {
    if let Ok(r) = std::env::var("CONSOLE_SOURCE_ROOT") {
        if !r.is_empty() {
            return Some(PathBuf::from(r));
        }
    }
    let home = std::env::var("HOME").ok()?;
    let f = PathBuf::from(home).join(".config/run/pm-root");
    let p = PathBuf::from(fs::read_to_string(f).ok()?.trim());
    if p.is_dir() { Some(p) } else { None }
}

pub fn parse_status(lines: &[String]) -> Vec<Pkg> {
    let mut out = Vec::new();
    for l in lines {
        let mut it = l.split_whitespace();
        let name = match it.next() {
            Some(n) if !n.starts_with('"') => n.to_string(),
            _ => continue,
        };
        let state = it.collect::<Vec<&str>>().join(" ");
        if !state.is_empty() {
            out.push(Pkg { name, state });
        }
    }
    out
}

pub fn counts(pkgs: &[Pkg]) -> String {
    let mut m: BTreeMap<&str, usize> = BTreeMap::new();
    for p in pkgs {
        *m.entry(if p.state.starts_with(|c: char| c.is_ascii_digit()) { "installed" } else { p.state.as_str() }).or_insert(0) += 1;
    }
    let mut parts = vec![format!("{} packages", pkgs.len())];
    for (s, n) in m {
        parts.push(format!("{n} {s}"));
    }
    parts.join("  ")
}



pub fn dev_log() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let dir = PathBuf::from(home).join(".local/state/console");
    for n in ["devwatch.log", "devmode.log"] {
        if let Ok(t) = fs::read_to_string(dir.join(n)) {
            let lines: Vec<String> = t
                .lines()
                .map(crate::build::plain)
                .filter(|l| !l.trim().is_empty())
                .collect();
            let skip = lines.len().saturating_sub(200);
            return lines.into_iter().skip(skip).collect();
        }
    }
    Vec::new()
}
