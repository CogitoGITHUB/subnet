use std::fs;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

struct Active {
    names: Vec<String>,
    opaque: Vec<String>,
    marks: Vec<String>,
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
        read_folder(&Path::new(env!("CARGO_MANIFEST_DIR")).join("blocktypes"))
            .expect("the default blocktypes folder next to the manifest is missing or empty")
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
    for path in blocktype_paths(folder) {
        let text = fs::read_to_string(&path).ok()?;
        let mut name: Option<String> = None;
        let mut is_opaque = false;
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("name:") {
                name = Some(v.trim().to_string());
            }
            if let Some(v) = line.strip_prefix("opaque:") {
                is_opaque = v.trim() == "yes";
            }
        }
        if let Some(name) = name {
            if is_opaque {
                opaque.push(name.clone());
            }
            names.push(name);
        }
    }
    let marks = read_marks_folder(&folder.join("marks"));
    if names.is_empty() && marks.is_empty() {
        None
    } else {
        Some(Active { names, opaque, marks })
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
                })
            } else {
                Active {
                    names: Vec::new(),
                    opaque: Vec::new(),
                    marks: Vec::new(),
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
            *ACTIVE.write().unwrap() = Some(active);
            let shown = if folder.is_dir() { folder } else { marks_folder };
            return Some(shown.display().to_string());
        }
        dir = d.parent().map(|p| p.to_path_buf());
    }
    None
}
