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

pub fn system_manifest_dir(root: &Path) -> PathBuf {
    root.join("state/manifests")
}

/// The packages installed in the system: every prefix entry with a current
/// link, shown with the store version it points at.
pub fn system_status(_root: &Path) -> Vec<Pkg> {
    let prefix = data_home().join("state/prefix");
    let mut packages: Vec<Pkg> = fs::read_dir(&prefix)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_dir() {
                return None;
            }
            let name = path.file_name()?.to_string_lossy().into_owned();
            if name == "profiles" {
                return None;
            }
            let target = fs::canonicalize(path.join("current")).ok()?;
            let state = target
                .file_name()
                .map(|leaf| leaf.to_string_lossy().into_owned())
                .unwrap_or_else(|| String::from("installed"));
            Some(Pkg { name, state })
        })
        .collect();
    packages.sort_by(|a, b| a.name.cmp(&b.name));
    packages
}

pub fn system_manifest_path(root: &Path, name: &str) -> Option<PathBuf> {
    for ext in ["run", "rktd"] {
        let path = system_manifest_dir(root).join(format!("{name}.{ext}"));
        if path.is_file() {
            return Some(path);
        }
    }
    manifest_path(root, name, false)
}

pub fn manifest_path(root: &Path, name: &str, ecosystem: bool) -> Option<PathBuf> {
    let dirs = if ecosystem {
        vec![manifest_dir(root, true)]
    } else {
        vec![manifest_dir(root, false), manifest_dir(root, true)]
    };
    for dir in dirs {
        for ext in ["run", "rktd"] {
            let path = dir.join(format!("{name}.{ext}"));
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

pub fn status(root: &Path, ecosystem: bool) -> Vec<Pkg> {
    let mut source_is_ecosystem = ecosystem;
    let mut names = manifest_names(root, ecosystem);
    if !ecosystem && names.is_empty() {
        source_is_ecosystem = true;
        names = manifest_names(root, true);
    }
    names.sort();
    let mut packages: Vec<Pkg> = names
        .into_iter()
        .map(|name| {
            let state = package_state(root, &name, source_is_ecosystem);
            Pkg { name, state }
        })
        .collect();
    if !ecosystem && source_is_ecosystem {
        packages.retain(|package| package.state != "not installed");
    }
    packages
}

fn manifest_names(root: &Path, ecosystem: bool) -> Vec<String> {
    fs::read_dir(manifest_dir(root, ecosystem))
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
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(changed)
}

pub fn record_fingerprint(root: &Path, name: &str) -> std::io::Result<()> {
    let current = fingerprint(root, name)?;
    write_fingerprint(name, &current)
}

/// Stops every process still running an older version of a package, so what
/// the user opens next uses the code just recorded instead of the copy that
/// was loaded into memory when it started.
///
/// A running program keeps the binary it started with; installing and
/// recording a new one changes nothing for it. Only processes whose
/// executable is inside this package's store are touched, never one running
/// the current version, and never this process or the ones that started it
/// (the terminal that runs the install is often a process of the package).
pub fn stop_stale_processes(name: &str) -> Vec<u32> {
    let store = data_home().join("state/store").join(name);
    let store = store.to_string_lossy().to_string();
    if !Path::new(&store).is_dir() {
        return Vec::new();
    }
    let current = fs::read_link(data_home().join("state/prefix").join(name).join("current"))
        .map(|target| target.to_string_lossy().to_string())
        .unwrap_or_default();
    let keep = ancestors_and_self();
    let mut stopped = Vec::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|text| text.parse::<u32>().ok())
        else {
            continue;
        };
        if keep.contains(&pid) {
            continue;
        }
        let Ok(exe) = fs::read_link(entry.path().join("exe")) else {
            continue;
        };
        let exe = exe.to_string_lossy().to_string();
        if !exe.starts_with(&store) {
            continue;
        }
        if !current.is_empty() && exe.starts_with(&current) {
            continue;
        }
        let pid_text = pid.to_string();
        let _ = std::process::Command::new("kill")
            .args(["-TERM", &pid_text])
            .status();
        std::thread::sleep(std::time::Duration::from_millis(300));
        if Path::new(&format!("/proc/{pid}")).exists() {
            let _ = std::process::Command::new("kill")
                .args(["-KILL", &pid_text])
                .status();
        }
        stopped.push(pid);
    }
    stopped
}

/// This process and every process that started it, which must never be
/// stopped: the install usually runs inside a terminal of the same package.
fn ancestors_and_self() -> Vec<u32> {
    let mut out = vec![std::process::id()];
    let mut pid = std::process::id();
    loop {
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            break;
        };
        let Some(rest) = stat.rsplit_once(')').map(|(_, rest)| rest) else {
            break;
        };
        let Some(parent) = rest.split_whitespace().nth(1).and_then(|p| p.parse::<u32>().ok())
        else {
            break;
        };
        if parent == 0 || out.contains(&parent) {
            break;
        }
        out.push(parent);
        pid = parent;
    }
    out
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
    let runpm_dir = root.join("runpm/manifests");
    if ecosystem {
        let runpm_ecosystem = runpm_dir.join("subnet-ecosystem");
        if runpm_ecosystem.is_dir() {
            runpm_ecosystem
        } else {
            root.join("state/manifests/subnet-ecosystem")
        }
    } else {
        let state_dir = root.join("state/manifests");
        let chosen = match manifest_choice().as_str() {
            "subnet-ecosystem" | "ecosystem" => runpm_dir.join("subnet-ecosystem"),
            _ => runpm_dir.join("critical"),
        };
        if chosen.is_dir() {
            chosen
        } else if has_manifests(&runpm_dir) || !has_manifests(&state_dir) {
            runpm_dir
        } else {
            state_dir
        }
    }
}

/// The manifest the main screens read: `critical` unless the choice file says
/// otherwise. `install.sh` writes it after its five second prompt.
fn manifest_choice() -> String {
    let path = match std::env::var("HOME") {
        Ok(home) => PathBuf::from(home).join(".config/run/pm-manifest"),
        Err(_) => return "critical".to_string(),
    };
    fs::read_to_string(path)
        .map(|text| text.trim().to_string())
        .unwrap_or_else(|_| "critical".to_string())
}

fn has_manifests(dir: &Path) -> bool {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            matches!(
                entry.path().extension().and_then(|ext| ext.to_str()),
                Some("run") | Some("rktd")
            )
        })
}

fn package_state(root: &Path, name: &str, ecosystem: bool) -> String {
    let current = data_home().join("state/prefix").join(name).join("current");
    let state = match fs::canonicalize(current) {
        Ok(path) => path
            .file_name()
            .map(|leaf| leaf.to_string_lossy().into_owned())
            .unwrap_or_else(|| "installed".to_string()),
        Err(_) => {
            let legacy_prefix = data_home().join("state/prefix/console/current");
            let legacy_installed = manifest_path(root, name, ecosystem)
                .is_some_and(|manifest| delivered_files(&manifest).iter().any(|target| {
                    legacy_prefix.join(target).exists()
                }));
            if legacy_installed {
                String::from("installed · console prefix")
            } else if name == "runpm"
                && std::env::var_os("PATH")
                .map(|path| {
                    std::env::split_paths(&path)
                        .any(|dir| dir.join(name).is_file())
                })
                .unwrap_or(false)
            {
                String::from("installed")
            } else {
                String::from("not installed")
            }
        }
    };
    if state != "not installed" && !fingerprint_file(name).is_file() {
        format!("{state} · untracked")
    } else {
        state
    }
}

fn delivered_files(manifest: &Path) -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(manifest) else {
        return Vec::new();
    };
    let mut in_deliver = false;
    let mut targets = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line == "deliver start" {
            in_deliver = true;
        } else if line == "deliver end" {
            break;
        } else if in_deliver {
            let Some((_, destination)) = line.split_once("->") else {
                continue;
            };
            let destination = PathBuf::from(destination.trim().trim_matches('"'));
            if destination.is_absolute()
                || destination
                    .components()
                    .any(|component| component == std::path::Component::ParentDir)
            {
                continue;
            }
            targets.push(destination);
        }
    }
    targets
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
    fn walk(
        path: &Path,
        relative: &Path,
        hash: &mut u64,
        package: &str,
    ) -> std::io::Result<()> {
        let mut entries: Vec<_> = fs::read_dir(path)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name();
            let name_text = name.to_string_lossy();
            let runpm_manifest =
                package == "runpm" && relative.as_os_str().is_empty() && name_text == "manifests";
            if matches!(name_text.as_ref(), ".git" | "target" | "compiled" | "node_modules")
                || name_text.starts_with("target")
                || runpm_manifest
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
                walk(&full, &relative, hash, package)?;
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
    walk(&source, Path::new(""), &mut hash, name)?;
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
        let installed = p.state.starts_with(|c: char| c.is_ascii_digit())
            || p.state.starts_with("installed");
        if installed {
            *m.entry("installed").or_insert(0) += 1;
            if p.state.contains("untracked") {
                *m.entry("untracked").or_insert(0) += 1;
            }
        } else {
            *m.entry(p.state.as_str()).or_insert(0) += 1;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_manifest_lookup_falls_back_to_ecosystem() {
        let root = std::env::temp_dir().join(format!(
            "runpm-manifest-fallback-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("runpm/manifests/subnet-ecosystem");
        fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("sample.run");
        fs::write(&manifest, "kind: package\n").unwrap();

        assert_eq!(manifest_path(&root, "sample", false), Some(manifest));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn delivered_files_ignores_paths_outside_the_deliver_block() {
        let path = std::env::temp_dir().join(format!(
            "runpm-deliver-targets-{}.run",
            std::process::id()
        ));
        fs::write(
            &path,
            "origin start\n  local src\norigin end\ndeliver start\n  build/app -> bin/app\n  build/escape -> ../escape\ndeliver end\n",
        )
        .unwrap();

        assert_eq!(delivered_files(&path), vec![PathBuf::from("bin/app")]);

        fs::remove_file(path).unwrap();
    }
}
