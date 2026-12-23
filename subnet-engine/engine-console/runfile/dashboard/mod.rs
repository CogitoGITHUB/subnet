//! The dashboard of one indexed folder: every count and every problem the
//! index knows, gathered in one value. It reads `.runfile/index.db` and never
//! writes, so it works for any folder, not only the tutorial.

#[path = "render.rs"]
pub mod render;

use std::path::Path;

use crate::database_file_format::load;
use crate::database_index_links::broken_links;
use crate::database_store::Store;

/// One named count, as a panel shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Count {
    pub name: String,
    pub value: usize,
}

/// Everything a dashboard shows, read from one index.
#[derive(Clone, Debug, PartialEq)]
pub struct Dashboard {
    /// The folder that was read.
    pub folder: String,
    /// `.run` files in the index.
    pub files: usize,
    /// Blocks in the index.
    pub blocks: usize,
    /// Block names.
    pub names: usize,
    /// Links written.
    pub links: usize,
    /// Links whose target does not exist: (source, target).
    pub broken: Vec<(String, String)>,
    /// Mark kind -> count.
    pub marks: Vec<Count>,
    /// Tag -> count.
    pub tags: Vec<Count>,
    /// Todo blocks.
    pub todos: usize,
    /// References.
    pub references: usize,
    /// Layout items.
    pub layouts: usize,
    /// Track source -> steps.
    pub tracks: Vec<Count>,
    /// Target -> backlinks, the most linked first.
    pub hubs: Vec<Count>,
}

/// Reads `folder/.runfile/index.db` and gathers the dashboard.
pub fn collect(folder: &Path) -> Result<Dashboard, String> {
    let db = folder.join(".runfile").join("index.db");
    let store = load(&db).map_err(|e| format!("cannot read {}: {}", db.display(), e))?;
    Ok(from_store(folder, &store))
}

/// Every index at or under `folder`, folded into one dashboard: the folder
/// itself plus each child folder that has its own `.runfile/index.db`, so a
/// root reads all its packages.
pub fn collect_deep(folder: &Path) -> Result<Dashboard, String> {
    let own = folder.join(".runfile").join("index.db");
    let mut dashboard = if own.is_file() {
        collect(folder)?
    } else {
        from_store(folder, &Store::new())
    };
    let mut dirs = vec![folder.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            match path.file_name().and_then(|name| name.to_str()) {
                Some(".runfile") | Some("target") | Some("target-wasm") => continue,
                _ => {}
            }
            let db = path.join(".runfile").join("index.db");
            if db.is_file() {
                let store =
                    load(&db).map_err(|e| format!("cannot read {}: {}", db.display(), e))?;
                dashboard.absorb(&from_store(&path, &store));
            }
            dirs.push(path);
        }
    }
    Ok(dashboard)
}

impl Dashboard {
    /// Folds another dashboard in: counts add, panels merge by name, and the
    /// hubs stay the five most linked. Used by collect_deep.
    pub fn absorb(&mut self, other: &Dashboard) {
        self.files += other.files;
        self.blocks += other.blocks;
        self.names += other.names;
        self.links += other.links;
        self.todos += other.todos;
        self.references += other.references;
        self.layouts += other.layouts;
        self.broken.extend(other.broken.iter().cloned());
        for (mine, theirs) in [
            (&mut self.marks, &other.marks),
            (&mut self.tags, &other.tags),
            (&mut self.tracks, &other.tracks),
            (&mut self.hubs, &other.hubs),
        ] {
            for count in theirs {
                bump_by(mine, &count.name, count.value);
            }
            sort_counts(mine);
        }
        self.hubs.truncate(5);
    }
}

/// Writes `folder/dashboard.run` from the dashboard and gives back its path,
/// so every view that reads pages shows it without a dashboard renderer.
pub fn fill(folder: &Path, dashboard: &Dashboard) -> Result<String, String> {
    let path = folder.join("dashboard.run");
    std::fs::write(&path, render::page(dashboard))
        .map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    Ok(path.display().to_string())
}

/// Gathers the dashboard from an index already in memory.
pub fn from_store(folder: &Path, store: &Store) -> Dashboard {    let mut hubs: Vec<Count> = Vec::new();
    for record in store.of_kind("link") {
        if let Some(target) = record.field("target") {
            if !target.is_empty() {
                bump(&mut hubs, target);
            }
        }
    }
    sort_counts(&mut hubs);
    hubs.truncate(5);
    let mut tracks: Vec<Count> = Vec::new();
    for record in store.of_kind("track-item") {
        bump(&mut tracks, &record.source);
    }
    sort_counts(&mut tracks);
    Dashboard {
        folder: folder.display().to_string(),
        files: store.of_kind("file").len(),
        blocks: store.of_kind("block").len(),
        names: store.of_kind("name").len(),
        links: store.of_kind("link").len(),
        broken: broken_links(store),
        marks: group(store, "mark", "mark"),
        tags: group(store, "tag", "tag"),
        todos: store.of_kind("todo").len(),
        references: store.of_kind("reference").len(),
        layouts: store.of_kind("layout-item").len(),
        tracks,
        hubs,
    }
}

/// The counts of one record kind, grouped by a field and sorted by name.
fn group(store: &Store, kind: &str, field: &str) -> Vec<Count> {
    let mut counts: Vec<Count> = Vec::new();
    for record in store.of_kind(kind) {
        if let Some(value) = record.field(field) {
            bump(&mut counts, value);
        }
    }
    sort_counts(&mut counts);
    counts
}

/// Adds one to the count named `name`, making it when it is new.
fn bump(counts: &mut Vec<Count>, name: &str) {
    match counts.iter_mut().find(|count| count.name == name) {
        Some(count) => count.value += 1,
        None => counts.push(Count {
            name: name.to_string(),
            value: 1,
        }),
    }
}

/// Adds `value` to the count named `name`, making it when it is new.
fn bump_by(counts: &mut Vec<Count>, name: &str, value: usize) {
    match counts.iter_mut().find(|count| count.name == name) {
        Some(count) => count.value += value,
        None => counts.push(Count {
            name: name.to_string(),
            value,
        }),
    }
}

/// Most counted first, then by name, so the same index always reads the same.
fn sort_counts(counts: &mut [Count]) {
    counts.sort_by(|a, b| b.value.cmp(&a.value).then_with(|| a.name.cmp(&b.name)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::database_record::Record;

    #[test]
    fn counts_group_by_field_and_sort() {
        let mut store = Store::new();
        store.put(Record::new("mark", "a:1", "a.run").with_field("mark", "card"));
        store.put(Record::new("mark", "a:2", "a.run").with_field("mark", "card"));
        store.put(Record::new("mark", "a:3", "a.run").with_field("mark", "fact"));
        let dashboard = from_store(Path::new("."), &store);
        assert_eq!(
            dashboard.marks,
            vec![
                Count {
                    name: String::from("card"),
                    value: 2
                },
                Count {
                    name: String::from("fact"),
                    value: 1
                },
            ]
        );
    }

    #[test]
    fn hubs_keep_the_most_linked_first() {
        let mut store = Store::new();
        for (key, target) in [("a:1", "x.run"), ("a:2", "x.run"), ("a:3", "y.run")] {
            store.put(Record::new("link", key, "a.run").with_field("target", target));
        }
        let dashboard = from_store(Path::new("."), &store);
        assert_eq!(
            dashboard.hubs,
            vec![
                Count {
                    name: String::from("x.run"),
                    value: 2
                },
                Count {
                    name: String::from("y.run"),
                    value: 1
                },
            ]
        );
    }

    #[test]
    fn deep_folds_every_child_index() {
        let root =
            std::env::temp_dir().join(format!("runfile-dashboard-deep-{}", std::process::id()));
        let child = root.join("child");
        std::fs::create_dir_all(child.join(".runfile")).unwrap();
        let mut store = Store::new();
        store.put(Record::new("file", "a.run", "a.run"));
        crate::database_file_format::save(&store, &child.join(".runfile").join("index.db"))
            .unwrap();
        std::fs::create_dir_all(root.join(".runfile")).unwrap();
        crate::database_file_format::save(&Store::new(), &root.join(".runfile").join("index.db"))
            .unwrap();
        let dashboard = collect_deep(&root).unwrap();
        assert_eq!(dashboard.files, 1);
        std::fs::remove_dir_all(&root).ok();
    }
}
