//! Where records live, behind one trait.
//!
//! Why: the plan's store is SurrealDB (embedded), but nothing outside this
//! module may speak SurrealQL. So the rest of the package knows only this
//! trait, and the engine under it can change without touching a caller.
//! [`SurrealStore`] is the real store; [`FileStore`] stays as the fallback
//! for tests and for `CONSOLE_ORCHESTRATOR_STORE=file`.
//! Called by: cli.rs, mcp.rs.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use runfile::data::json::{json_object, json_to_text, parse_json, JsonValue};
use surrealdb::engine::local::{Db, SurrealKv};
use surrealdb::Surreal;
use tokio::runtime::Runtime;

use crate::error::{Error, Result};

/// One record store: put, get, list.
pub trait Store {
    fn put(&mut self, kind: &str, key: &str, value: JsonValue) -> Result<()>;
    fn get(&self, kind: &str, key: &str) -> Option<&JsonValue>;
    fn all(&self, kind: &str) -> Vec<(&str, &JsonValue)>;
}

/// Opens the one store for a command: SurrealDB by default, the file store
/// when `CONSOLE_ORCHESTRATOR_STORE=file`.
pub fn open(root: &Path) -> Result<Box<dyn Store>> {
    match std::env::var("CONSOLE_ORCHESTRATOR_STORE").as_deref() {
        Ok("file") => Ok(Box::new(FileStore::open(root)?)),
        _ => Ok(Box::new(SurrealStore::open(root)?)),
    }
}

/// Records as one JSON file per kind, opened from a folder.
pub struct FileStore {
    root: PathBuf,
    records: BTreeMap<(String, String), JsonValue>,
}

impl FileStore {
    /// Opens the store in `root`, making the folder and reading every file.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(&root)
            .map_err(|e| Error::new("orchestrator.store", format!("cannot make {}: {e}", root.display())))?;
        let mut records = BTreeMap::new();
        for entry in std::fs::read_dir(&root)
            .map_err(|e| Error::new("orchestrator.store", format!("cannot read {}: {e}", root.display())))?
            .flatten()
        {
            let path = entry.path();
            let kind = match path.file_stem().and_then(|s| s.to_str()) {
                Some(kind) if path.extension().and_then(|s| s.to_str()) == Some("json") => kind.to_string(),
                _ => continue,
            };
            let text = std::fs::read_to_string(&path)
                .map_err(|e| Error::new("orchestrator.store", format!("cannot read {}: {e}", path.display())))?;
            let value = parse_json(&text)
                .map_err(|e| Error::new("orchestrator.store", format!("{} is not JSON: {e}", path.display())))?;
            if let Some(object) = value.as_object() {
                for (key, record) in object.entries() {
                    records.insert((kind.clone(), key.to_string()), record.clone());
                }
            }
        }
        Ok(Self { root, records })
    }

    /// Writes one kind back to its file, keys in order.
    fn save(&self, kind: &str) -> Result<()> {
        let entries: Vec<(String, JsonValue)> = self
            .records
            .iter()
            .filter(|((k, _), _)| k == kind)
            .map(|((_, key), value)| (key.clone(), value.clone()))
            .collect();
        let path = self.root.join(format!("{kind}.json"));
        let text = json_to_text(&JsonValue::Object(json_object(entries)));
        std::fs::write(&path, text)
            .map_err(|e| Error::new("orchestrator.store", format!("cannot write {}: {e}", path.display())))
    }
}

impl Store for FileStore {
    fn put(&mut self, kind: &str, key: &str, value: JsonValue) -> Result<()> {
        self.records.insert((kind.to_string(), key.to_string()), value);
        self.save(kind)
    }

    fn get(&self, kind: &str, key: &str) -> Option<&JsonValue> {
        self.records.get(&(kind.to_string(), key.to_string()))
    }

    fn all(&self, kind: &str) -> Vec<(&str, &JsonValue)> {
        self.records
            .iter()
            .filter(|((k, _), _)| k == kind)
            .map(|((_, key), value)| (key.as_str(), value))
            .collect()
    }
}

/// Records in SurrealDB, embedded in this binary with the SurrealKV engine.
///
/// SurrealKV lets one process hold its folder, so this store holds it for its
/// whole life and other commands wait for it (see [`SurrealStore::open`]).
/// Reads come from a copy loaded at open - at this size the whole store fits
/// in memory - and every write goes to SurrealDB first, so a reopened store
/// sees it.
pub struct SurrealStore {
    runtime: Runtime,
    db: Surreal<Db>,
    records: BTreeMap<(String, String), JsonValue>,
}

impl SurrealStore {
    /// Opens (or makes) the store under `root/surreal`, waiting a few seconds
    /// for another command to let go of it.
    ///
    /// When the database is made for the first time, the JSON files an older
    /// file store left in `root` are copied in, so nothing already recorded is
    /// lost in the move.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref();
        let path = root.join("surreal");
        let fresh = !path.exists();
        std::fs::create_dir_all(&path).map_err(|e| {
            Error::new(
                "orchestrator.store",
                format!("cannot make {}: {e}", path.display()),
            )
        })?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_stack_size(10 * 1024 * 1024)
            .enable_all()
            .build()
            .map_err(|e| Error::new("orchestrator.store", format!("cannot start the store: {e}")))?;
        let db = connect(&runtime, &path)?;
        runtime
            .block_on(async { db.use_ns("console").use_db("orchestrator").await })
            .map_err(engine)?;
        let records = load(&runtime, &db)?;
        let mut store = Self {
            runtime,
            db,
            records,
        };
        if fresh {
            store.import_files(root)?;
        }
        Ok(store)
    }

    /// Copies the records of an older file store in, keeping anything the
    /// database already holds.
    fn import_files(&mut self, root: &Path) -> Result<()> {
        let Ok(entries) = std::fs::read_dir(root) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let kind = match path.file_stem().and_then(|s| s.to_str()) {
                Some(kind) => kind.to_string(),
                None => continue,
            };
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(value) = parse_json(&text) else {
                continue;
            };
            let Some(object) = value.as_object() else {
                continue;
            };
            for (key, record) in object.entries() {
                if self.get(&kind, key).is_none() {
                    self.put(&kind, key, record.clone())?;
                }
            }
        }
        Ok(())
    }

    /// Writes one record: the database first, then the copy read from.
    fn write(&mut self, kind: &str, key: &str, value: JsonValue) -> Result<()> {
        let body = json_to_text(&value);
        let runtime = &self.runtime;
        let db = &self.db;
        let kind = kind.to_string();
        let key = key.to_string();
        runtime
            .block_on(async {
                db.query(
                    "DELETE entries WHERE kind = $kind AND key = $key; \
                     CREATE entries CONTENT { kind: $kind, key: $key, body: $body };",
                )
                .bind(("kind", kind.clone()))
                .bind(("key", key.clone()))
                .bind(("body", body))
                .await?
                .check()?;
                Ok::<(), surrealdb::Error>(())
            })
            .map_err(engine)?;
        self.records.insert((kind, key), value);
        Ok(())
    }
}

impl Store for SurrealStore {
    fn put(&mut self, kind: &str, key: &str, value: JsonValue) -> Result<()> {
        self.write(kind, key, value)
    }

    fn get(&self, kind: &str, key: &str) -> Option<&JsonValue> {
        self.records.get(&(kind.to_string(), key.to_string()))
    }

    fn all(&self, kind: &str) -> Vec<(&str, &JsonValue)> {
        self.records
            .iter()
            .filter(|((k, _), _)| k == kind)
            .map(|((_, key), value)| (key.as_str(), value))
            .collect()
    }
}

impl Drop for SurrealStore {
    /// Lets the database go before the runtime stops, so the folder's lock is
    /// released and the next command can open it.
    fn drop(&mut self) {
        let _ = self.runtime.block_on(self.db.shutdown());
    }
}

/// Opens the embedded database, waiting while another command holds it.
///
/// SurrealKV locks its folder for one process, so a busy store is a moment
/// to wait for (the other command is short), not an error.
fn connect(runtime: &Runtime, path: &Path) -> Result<Surreal<Db>> {
    let mut last = String::new();
    for attempt in 0..40 {
        match runtime.block_on(async { Surreal::new::<SurrealKv>(path.to_path_buf()).await }) {
            Ok(db) => return Ok(db),
            Err(e) => {
                last = e.to_string();
                let busy = {
                    let text = last.to_lowercase();
                    text.contains("lock") || text.contains("in use") || text.contains("held")
                };
                if !busy || attempt == 39 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
    Err(Error::new(
        "orchestrator.store",
        format!("cannot open {}: {last}", path.display()),
    ))
}

/// Reads every record back as kind, key and the JSON body written for it.
fn load(runtime: &Runtime, db: &Surreal<Db>) -> Result<BTreeMap<(String, String), JsonValue>> {
    let rows: Vec<Vec<String>> = runtime
        .block_on(async {
            let mut response = db.query("SELECT VALUE [kind, key, body] FROM entries").await?;
            response.take::<Vec<Vec<String>>>(0)
        })
        .map_err(engine)?;
    let mut records = BTreeMap::new();
    for row in rows {
        let [kind, key, body]: [String; 3] = row.try_into().map_err(|_| {
            Error::new("orchestrator.store", "a stored record is not kind, key and body")
        })?;
        let value = parse_json(&body).map_err(|e| {
            Error::new(
                "orchestrator.store",
                format!("stored record {kind}/{key} is not JSON: {e}"),
            )
        })?;
        records.insert((kind, key), value);
    }
    Ok(records)
}

fn engine(error: surrealdb::Error) -> Error {
    Error::new("orchestrator.store", format!("surreal: {error}"))
}

/// A fresh temporary folder for one test, unique even when tests run in
/// parallel in the same process.
#[cfg(test)]
pub fn temp_root(prefix: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "console-orchestrator-{prefix}-{}-{n}",
        std::process::id()
    ));
    std::fs::remove_dir_all(&root).ok();
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_survives_reopening() {
        let root = crate::store::temp_root("store");
        {
            let mut store = FileStore::open(&root).unwrap();
            store.put("agent", "w1", JsonValue::String(String::from("worker"))).unwrap();
        }
        let store = FileStore::open(&root).unwrap();
        assert_eq!(store.get("agent", "w1"), Some(&JsonValue::String(String::from("worker"))));
        assert_eq!(store.all("agent").len(), 1);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_surreal_record_survives_reopening() {
        let root = temp_root("surreal");
        let expected = JsonValue::String(String::from("worker"));
        {
            let mut store = SurrealStore::open(&root).unwrap();
            store.put("agent", "w1", expected.clone()).unwrap();
        }
        {
            let store = SurrealStore::open(&root).unwrap();
            assert_eq!(store.get("agent", "w1"), Some(&expected));
            assert_eq!(store.all("agent").len(), 1);
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn old_json_records_are_copied_into_a_new_surreal_store() {
        let root = temp_root("surreal-import");
        let expected = JsonValue::String(String::from("old"));
        {
            let mut file = FileStore::open(&root).unwrap();
            file.put("agent", "kept", expected.clone()).unwrap();
        }
        let store = SurrealStore::open(&root).unwrap();
        assert_eq!(store.get("agent", "kept"), Some(&expected));
        std::fs::remove_dir_all(&root).ok();
    }
}
