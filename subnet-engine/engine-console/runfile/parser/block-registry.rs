use std::fs;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

struct Active {
    names: Vec<String>,
    opaque: Vec<String>,
    marks: Vec<String>,
    styles: Vec<(String, Vec<u32>)>,
    centers: Vec<String>,
}

static ACTIVE: RwLock<Option<Active>> = RwLock::new(None);
static DEFAULT_ACTIVE: OnceLock<Active> = OnceLock::new();

fn with_active<T>(read: impl Fn(&Active) -> T) -> T {
    if let Some(active) = ACTIVE.read().unwrap().as_ref() {
        return read(active);
    }
    read(default_active())
}

fn default_active() -> &'static Active {
    DEFAULT_ACTIVE.get_or_init(|| {
        // The binary may run far from the tree it was built in (installed
        // under a prefix, or copied into a package), so the compiled-in
        // manifest dir is only one of the places the folder can be.
        let mut candidates: Vec<std::path::PathBuf> = Vec::new();
        if let Ok(me) = std::env::current_exe() {
            if let Some(dir) = me.parent() {
                candidates.push(dir.join("blocktypes"));
                candidates.push(dir.join("../share/console/blocktypes"));
            }
        }
        candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("blocktypes"));
        candidates.push(std::path::PathBuf::from("blocktypes"));
        for folder in candidates {
            if let Some(active) = read_folder(&folder) {
                return active;
            }
        }
        panic!("no blocktypes folder found: looked next to the executable, in the manifest dir and in the current dir")
    })
}

pub fn is_registered(name: &str) -> bool {
    with_active(|a| a.names.iter().any(|n| n == name))
}

pub fn is_opaque_name(name: &str) -> bool {
    with_active(|a| a.opaque.iter().any(|n| n == name))
}

pub fn registered_names() -> Vec<String> {
    with_active(|a| a.names.clone())
}

/// True when `name` is a mark kind, such as rule or step.
pub fn is_mark_kind(name: &str) -> bool {
    with_active(|a| a.marks.iter().any(|n| n == name))
}

/// Every mark kind, from the default folder and the nearest one.
pub fn mark_kinds() -> Vec<String> {
    with_active(|a| a.marks.clone())
}

/// The drawing color codes a type declares, if it declares any.
pub fn style_codes(name: &str) -> Option<Vec<u32>> {
    with_active(|a| {
        a.styles
            .iter()
            .find(|s| s.0 == name)
            .map(|s| s.1.clone())
    })
}

/// True when a type declares that its label is centered.
pub fn is_centered(name: &str) -> bool {
    with_active(|a| a.centers.iter().any(|n| n == name))
}

fn blocktype_paths(folder: &Path) -> Vec<std::path::PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("blocktype"))
        .collect();
    paths.sort();
    paths
}

fn name_of(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("name:") {
            return Some(v.trim().to_string());
        }
    }
    None
}

/// Mark kinds are .blocktype files in a marks folder, one name each.
fn read_marks_folder(folder: &Path) -> Vec<String> {
    let mut marks: Vec<String> = Vec::new();
    for path in blocktype_paths(folder) {
        if let Some(name) = name_of(&path) {
            if !marks.contains(&name) {
                marks.push(name);
            }
        }
    }
    marks
}

fn read_folder(folder: &Path) -> Option<Active> {
    let mut names: Vec<String> = Vec::new();
    let mut opaque: Vec<String> = Vec::new();
    let mut styles: Vec<(String, Vec<u32>)> = Vec::new();
    let mut centers: Vec<String> = Vec::new();
    for path in blocktype_paths(folder) {
        let text = fs::read_to_string(&path).ok()?;
        let mut name: Option<String> = None;
        let mut is_opaque = false;
        let mut color: Option<Vec<u32>> = None;
        let mut centered = false;
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("name:") {
                name = Some(v.trim().to_string());
            }
            if let Some(v) = line.strip_prefix("opaque:") {
                is_opaque = v.trim() == "yes";
            }
            if let Some(v) = line.strip_prefix("color:") {
                let codes: Vec<u32> = v
                    .split_whitespace()
                    .filter_map(|c| c.parse().ok())
                    .collect();
                if !codes.is_empty() {
                    color = Some(codes);
                }
            }
            if let Some(v) = line.strip_prefix("center:") {
                centered = v.trim() == "yes";
            }
        }
        if let Some(name) = name {
            if is_opaque {
                opaque.push(name.clone());
            }
            if let Some(c) = color {
                styles.push((name.clone(), c));
            }
            if centered {
                centers.push(name.clone());
            }
            names.push(name);
        }
    }
    let marks = read_marks_folder(&folder.join("marks"));
    if names.is_empty() && marks.is_empty() {
        None
    } else {
        Some(Active { names, opaque, marks, styles, centers })
    }
}

/// Load the block and mark types nearest to `file`, on top of the defaults.
pub fn load_near(file: &Path) -> Option<String> {
    let start = fs::canonicalize(file).ok()?;
    let mut dir = start.parent().map(|p| p.to_path_buf());
    while let Some(d) = dir {
        let folder = d.join(".runfile").join("blocktypes");
        let marks_folder = d.join(".runfile").join("marks");
        if folder.is_dir() || marks_folder.is_dir() {
            let mut active = if folder.is_dir() {
                read_folder(&folder).unwrap_or(Active {
                    names: Vec::new(),
                    opaque: Vec::new(),
                    marks: Vec::new(),
                    styles: Vec::new(),
                    centers: Vec::new(),
                })
            } else {
                Active {
                    names: Vec::new(),
                    opaque: Vec::new(),
                    marks: Vec::new(),
                    styles: Vec::new(),
                    centers: Vec::new(),
                }
            };
            for m in read_marks_folder(&marks_folder) {
                if !active.marks.contains(&m) {
                    active.marks.push(m);
                }
            }
            for n in &default_active().names {
                if !active.names.contains(n) {
                    active.names.push(n.clone());
                    if default_active().opaque.contains(n) {
                        active.opaque.push(n.clone());
                    }
                }
            }
            for m in &default_active().marks {
                if !active.marks.contains(m) {
                    active.marks.push(m.clone());
                }
            }
            for (n, codes) in &default_active().styles {
                if !active.styles.iter().any(|s| &s.0 == n) {
                    active.styles.push((n.clone(), codes.clone()));
                }
            }
            for n in &default_active().centers {
                if !active.centers.contains(n) {
                    active.centers.push(n.clone());
                }
            }
            *ACTIVE.write().unwrap() = Some(active);
            let shown = if folder.is_dir() { folder } else { marks_folder };
            return Some(shown.display().to_string());
        }
        dir = d.parent().map(|p| p.to_path_buf());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_file_carries_its_drawing() {
        let dir = std::env::temp_dir().join(format!("runfile-registry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("banner.blocktype"),
            "name: banner\ncolor: 1 36\ncenter: yes\nopaque: no\n",
        )
        .unwrap();
        let active = read_folder(&dir).unwrap();
        assert_eq!(active.styles, vec![("banner".to_string(), vec![1, 36])]);
        assert_eq!(active.centers, vec!["banner".to_string()]);
        assert!(active.names.contains(&"banner".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ai_blocks_are_registered() {
        for name in ["prompt", "answer", "thought", "tool", "permission"] {
            assert!(is_registered(name), "{name} is not a registered block");
        }
    }
}
