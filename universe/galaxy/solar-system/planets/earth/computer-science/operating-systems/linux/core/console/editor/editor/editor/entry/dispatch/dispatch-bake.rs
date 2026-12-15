//! Baking the hot path: rebuild it, check it, and report what happened.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The keyboard tables, shared between the editor and the bake.
pub type Keymaps = Arc<Mutex<HashMap<String, String>>>;

/// The report the hot-path build returns, read field by field with defaults.
#[derive(Debug, Clone, Default)]
pub struct RustReport {
    pub good: Option<bool>,
    pub ms: Option<u64>,
    pub log: Option<String>,
}

impl RustReport {
    pub fn good(&self) -> bool {
        self.good.unwrap_or(false)
    }

    pub fn ms(&self) -> u64 {
        self.ms.unwrap_or(0)
    }

    pub fn log(&self) -> &str {
        self.log.as_deref().unwrap_or("-")
    }
}

/// A bake's result: where it was written, whether it is good, and the build report.
#[derive(Debug, Clone)]
pub struct BakeResult {
    pub path: PathBuf,
    pub good: bool,
    pub rust: RustReport,
}

/// Loads the tables a baked artifact defines.
pub trait ModuleLoader {
    fn baked_tables(&self, path: &Path) -> Result<Keymaps, String>;
}

/// The build and last-good state used by [`bake_verb`].
pub trait BakeHost {
    fn bake(&mut self, keymaps: &Keymaps, baked_good: &dyn Fn(&Path) -> bool) -> BakeResult;

    fn last_good(&self) -> Option<PathBuf>;
}

/// The last bake that was good, shared like a mutable cell.
#[derive(Debug, Clone, Default)]
pub struct LastGood(Arc<Mutex<Option<PathBuf>>>);

impl LastGood {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self) -> Option<PathBuf> {
        self.0.lock().expect("last good").clone()
    }

    pub fn set(&self, path: Option<PathBuf>) {
        *self.0.lock().expect("last good") = path;
    }
}

/// Runs a build command and records its output.
pub struct ProcessBake {
    program: PathBuf,
    args: Vec<String>,
    output: PathBuf,
    last_good: LastGood,
}

impl ProcessBake {
    pub fn new(
        program: impl Into<PathBuf>,
        args: Vec<String>,
        output: impl Into<PathBuf>,
        last_good: LastGood,
    ) -> Self {
        Self {
            program: program.into(),
            args,
            output: output.into(),
            last_good,
        }
    }
}

impl BakeHost for ProcessBake {
    fn bake(&mut self, _keymaps: &Keymaps, baked_good: &dyn Fn(&Path) -> bool) -> BakeResult {
        let started = Instant::now();
        let output = Command::new(&self.program).args(&self.args).output();
        let ms = started.elapsed().as_millis() as u64;

        let (built, log) = match output {
            Ok(output) => {
                let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
                log.push_str(&String::from_utf8_lossy(&output.stderr));
                (output.status.success(), log)
            }
            Err(why) => (false, why.to_string()),
        };

        let good = built && baked_good(&self.output);
        if good {
            self.last_good.set(Some(self.output.clone()));
        }

        BakeResult {
            path: self.output.clone(),
            good,
            rust: RustReport {
                good: Some(good),
                ms: Some(ms),
                log: Some(log),
            },
        }
    }

    fn last_good(&self) -> Option<PathBuf> {
        self.last_good.get()
    }
}

pub fn baked_good(loader: &dyn ModuleLoader, path: &Path, keymaps: &Keymaps) -> bool {
    // A failed load is not good; the error is simply swallowed.
    match loader.baked_tables(path) {
        Ok(tables) => {
            let tables = tables.lock().expect("baked tables").clone();
            let keymaps = keymaps.lock().expect("keymaps").clone();
            tables == keymaps
        }
        Err(_) => false,
    }
}

pub fn bake_verb(
    loader: &dyn ModuleLoader,
    host: &mut dyn BakeHost,
    out: &mut dyn Write,
    _args: &[String],
    keymaps: &Keymaps,
) {
    let result = host.bake(keymaps, &|path: &Path| baked_good(loader, path, keymaps));
    let BakeResult { path, good, rust } = result;

    print_line(out, &format!("baked: {}", path.display()));

    if good {
        let last = host
            .last_good()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "#f".to_string());
        print_line(
            out,
            &format!("the bake is good and is now the last good: {last}"),
        );
    } else {
        let last = host
            .last_good()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "there is none".to_string());
        print_line(
            out,
            &format!("the bake is NOT good; the last good stays: {last}"),
        );
    }

    print_line(
        out,
        &format!(
            "the hot path was built: {} (in {} ms; the build said what it said in {})",
            if rust.good() { "yes" } else { "NO" },
            rust.ms(),
            rust.log()
        ),
    );
}

fn print_line(out: &mut dyn Write, line: &str) {
    writeln!(out, "{line}").expect("print-line");
}
