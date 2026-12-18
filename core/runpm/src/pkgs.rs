use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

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
            let root = PathBuf::from(r);
            return normalize_root(root);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let f = PathBuf::from(home).join(".config/run/pm-root");
    let p = PathBuf::from(fs::read_to_string(f).ok()?.trim());
    normalize_root(p)
}

fn normalize_root(path: PathBuf) -> Option<PathBuf> {
    let root = if path.join("runpm/manifests/subnet-ecosystem").is_dir() {
        path
    } else if path.join("state/manifests/subnet-ecosystem").is_dir() {
        path
    } else if path.join("../runpm/manifests/subnet-ecosystem").is_dir() {
        path.join("..")
    } else {
        return None;
    };
    Some(root)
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

pub fn manifest_path(root: &Path, name: &str, ecosystem: bool) -> Option<PathBuf> {
    let dir = manifest_dir(root, ecosystem);
    for ext in ["run", "rktd"] {
        let path = dir.join(format!("{name}.{ext}"));
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

pub fn status(root: &Path, ecosystem: bool) -> Vec<Pkg> {
    let dir = manifest_dir(root, ecosystem);
    let mut names: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            match path.extension().and_then(|ext| ext.to_str()) {
                Some("run") | Some("rktd") => {
                    path.file_stem().map(|name| name.to_string_lossy().into_owned())
                }
                _ => None,
            }
        })
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let state = package_state(&name);
            Pkg { name, state }
        })
        .collect()
}

pub fn changed_packages(root: &Path, packages: &[Pkg]) -> std::io::Result<Vec<String>> {
    let mut changed = Vec::new();
    for package in packages {
        if package.state == "not installed" {
            continue;
        }
        let current = fingerprint(root, &package.name)?;
        match fs::read_to_string(fingerprint_file(&package.name)) {
            Ok(stored) if stored.trim() != current => changed.push(package.name.clone()),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                changed.push(package.name.clone());
            }
            Err(error) => return Err(error),
        }
    }
    Ok(changed)
}

pub fn record_fingerprint(root: &Path, name: &str) -> std::io::Result<()> {
    let current = fingerprint(root, name)?;
    write_fingerprint(name, &current)
}

pub fn package_source(root: &Path, manifest: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(manifest).ok()?;
    let mut in_origin = false;
    for line in text.lines() {
        let line = line.trim();
        if line == "origin start" {
            in_origin = true;
        } else if line == "origin end" {
            break;
        } else if in_origin {
            let relative = line.strip_prefix("local ")?.trim().trim_matches('"');
            let path = PathBuf::from(relative);
            return Some(if path.is_absolute() {
                path
            } else {
                root.join(path)
            });
        }
    }
    None
}

fn manifest_dir(root: &Path, ecosystem: bool) -> PathBuf {
    let dir = root.join("runpm/manifests");
    if ecosystem {
        dir.join("subnet-ecosystem")
    } else {
        dir
    }
}

fn package_state(name: &str) -> String {
    let current = data_home().join("state/prefix").join(name).join("current");
    match fs::canonicalize(current) {
        Ok(path) => path
            .file_name()
            .map(|leaf| leaf.to_string_lossy().into_owned())
            .unwrap_or_else(|| "installed".to_string()),
        Err(_) if matches!(name, "runpm" | "subnet-pm") => {
            if std::env::var_os("PATH")
                .map(|path| {
                    std::env::split_paths(&path)
                        .any(|dir| dir.join(name).is_file())
                })
                .unwrap_or(false)
            {
                "installed".to_string()
            } else {
                "not installed".to_string()
            }
        }
        Err(_) => "not installed".to_string(),
    }
}

fn fingerprint_file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join(".local/state/runpm/fingerprints")
        .join(name)
}

fn fingerprint(root: &Path, name: &str) -> std::io::Result<String> {
    let manifest = manifest_path(root, name, true)
        .or_else(|| manifest_path(root, name, false))
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no manifest for package {name}"),
            )
        })?;
    let source = package_source(root, &manifest).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("no source defined for package {name}"),
        )
    })?;
    if !source.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("source directory for {name} does not exist: {}", source.display()),
        ));
    }
    fn walk(path: &Path, relative: &Path, hash: &mut u64) -> std::io::Result<()> {
        let mut entries: Vec<_> = fs::read_dir(path)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let name_text = name.to_string_lossy();
            if matches!(name_text.as_ref(), ".git" | "target" | "compiled" | "node_modules")
                || name_text.starts_with("target")
            {
                continue;
            }
            let full = entry.path();
            let relative = relative.join(&name);
            let metadata = fs::symlink_metadata(&full)?;
            hash_bytes(hash, relative.to_string_lossy().as_bytes());
            if metadata.file_type().is_symlink() {
                hash_bytes(hash, b"link");
            } else if metadata.is_dir() {
                hash_bytes(hash, b"dir");
                walk(&full, &relative, hash)?;
            } else if metadata.is_file() {
                hash_bytes(hash, b"file");
                hash_bytes(hash, &metadata.len().to_le_bytes());
                if let Ok(modified) = metadata.modified() {
                    if let Ok(since_epoch) = modified.duration_since(UNIX_EPOCH) {
                        hash_bytes(hash, &since_epoch.as_nanos().to_le_bytes());
                    }
                }
                let mut file = fs::File::open(full)?;
                let mut buffer = [0; 8192];
                loop {
                    let count = file.read(&mut buffer)?;
                    if count == 0 {
                        break;
                    }
                    hash_bytes(hash, &buffer[..count]);
                }
            }
        }
        Ok(())
    }
    fn hash_bytes(hash: &mut u64, bytes: &[u8]) {
        for byte in bytes {
            *hash ^= u64::from(*byte);
            *hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    let mut hash = 0xcbf29ce484222325;
    walk(&source, Path::new(""), &mut hash)?;
    Ok(format!("{hash:016x}"))
}

fn write_fingerprint(name: &str, value: &str) -> std::io::Result<()> {
    let path = fingerprint_file(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, value)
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
