use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Folder names the listing never shows.
pub const TABS_SKIPPED: &[&str] = &["compiled", "node_modules", "target", "run-compiled"];

pub fn tabs_last(p: &Path) -> String {
    match p.components().next_back() {
        Some(component) => component.as_os_str().to_string_lossy().into_owned(),
        None => String::new(),
    }
}

pub fn tabs_parent(p: &Path) -> Option<PathBuf> {
    p.parent().map(Path::to_path_buf)
}

pub fn tabs_labels<P: AsRef<Path>>(files: &[P]) -> Vec<String> {
    let names: Vec<String> = files.iter().map(|f| tabs_last(f.as_ref())).collect();
    files
        .iter()
        .zip(names.iter())
        .map(|(f, n)| {
            if names.iter().filter(|name| *name == n).count() > 1 {
                let parent = tabs_parent(f.as_ref()).unwrap_or_default();
                format!("{}/{}", tabs_last(&parent), n)
            } else {
                n.clone()
            }
        })
        .collect()
}

pub fn tabs_root(file: &Path) -> PathBuf {
    if let Some(given) = env::var_os("CONSOLE_ROOT") {
        let given = PathBuf::from(given);
        if given.is_dir() {
            return given;
        }
    }
    let mut dir = tabs_parent(file);
    loop {
        match dir {
            None => {
                return tabs_parent(file)
                    .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            }
            Some(d) => {
                if d.join("state").join("manifests").is_dir() {
                    return d;
                }
                dir = tabs_parent(&d);
            }
        }
    }
}

pub fn tabs_project(file: &Path, root: &Path) -> String {
    let rel = find_relative_path(root, file);
    let parts: Vec<Component> = match rel.as_ref() {
        Some(r) if r.is_relative() => r.components().collect(),
        _ => Vec::new(),
    };
    if parts.len() > 1 {
        if let Some(component) = parts.first() {
            return component.as_os_str().to_string_lossy().into_owned();
        }
    }
    tabs_last(&tabs_parent(file).unwrap_or_default())
}

pub fn tabs_project_dir(file: &Path, root: &Path) -> PathBuf {
    let candidate = root.join(tabs_project(file, root));
    if candidate.is_dir() {
        candidate
    } else {
        tabs_parent(file)
            .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }
}

/// Hidden ones and the skipped ones.
pub fn tabs_dirs(dir: &Path) -> Vec<String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => return Vec::new(),
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.path().is_dir()
            && !name.starts_with('.')
            && !TABS_SKIPPED.contains(&name.as_str())
        {
            names.push(name);
        }
    }
    names.sort();
    names
}

/// The path of `path` relative to `base`, or `None` when `path` is not
/// inside `base` (the result never contains `..` elements).
fn find_relative_path(base: &Path, path: &Path) -> Option<PathBuf> {
    let base_components: Vec<Component> = base.components().collect();
    let path_components: Vec<Component> = path.components().collect();
    let mut common = 0;
    while common < base_components.len()
        && common < path_components.len()
        && base_components[common] == path_components[common]
    {
        common += 1;
    }
    if common < base_components.len() {
        return None;
    }
    let mut rel = PathBuf::new();
    for component in &path_components[common..] {
        rel.push(component.as_os_str());
    }
    Some(rel)
}
