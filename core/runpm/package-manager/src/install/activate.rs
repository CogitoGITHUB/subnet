//! Profile generation activation.
//!
//! A profile owns numbered generations and one current link. Each
//! generation is a directory of absolute symlinks named after the profile
//! with a zero-padded generation number (`profile-001`, `profile-002`, ...).
//!
//! Activation validates every entry first, builds the next generation
//! beside the existing ones, and only then swaps the profile link with an
//! atomic rename. A conflict therefore leaves the profile untouched.
//! Holds live in `holds.rktd` beside the generations so they survive a
//! flip.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::symlink;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Fallback prefix for generation directories.
pub const GENERATION_PREFIX: &str = "profile";

/// Name of the link that points at the active generation.
pub const CURRENT_LINK: &str = "current";

/// Older name accepted for the active-generation link.
pub const LEGACY_PROFILE_LINK: &str = "profile";

/// File holding slot pins, beside the generations.
pub const HOLDS_FILE: &str = "holds.rktd";

/// File holding one generation's provenance.
pub const PROVENANCE_FILE: &str = "provenance";

/// Exit status documented for activation conflicts.
pub const ACTIVATE_EXIT_CODE: i32 = 9;

/// Error kind documented for activation conflicts.
pub const ACTIVATE_KIND: &str = "activate";

const LOCK_FILE: &str = ".lock";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// One entry of a generation: a link name, its absolute target, and opaque
/// metadata carried through unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub target: PathBuf,
    pub extra: Vec<String>,
}

impl Entry {
    pub fn new(name: impl Into<String>, target: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            target: target.into(),
            extra: Vec::new(),
        }
    }
}

impl From<(String, PathBuf, Vec<String>)> for Entry {
    fn from((name, target, extra): (String, PathBuf, Vec<String>)) -> Self {
        Self {
            name,
            target,
            extra,
        }
    }
}

impl From<Entry> for (String, PathBuf, Vec<String>) {
    fn from(entry: Entry) -> Self {
        (entry.name, entry.target, entry.extra)
    }
}

/// Provenance recorded for a generation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Provenance {
    pub run_id: Option<String>,
    pub interface: String,
    pub specs: Vec<String>,
    pub lock: Option<String>,
}

/// Activation failures. Every variant is an `activate` failure for the
/// command-line contract; the exit code is [`ACTIVATE_EXIT_CODE`].
#[derive(Debug)]
pub enum ActivateError {
    Io(io::Error),
    Conflict(String),
    Invalid(String),
}

impl ActivateError {
    pub fn kind(&self) -> &'static str {
        ACTIVATE_KIND
    }

    pub fn exit_code(&self) -> i32 {
        ACTIVATE_EXIT_CODE
    }
}

impl From<io::Error> for ActivateError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for ActivateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Conflict(message) => write!(f, "activate conflict: {message}"),
            Self::Invalid(message) => write!(f, "activate: {message}"),
        }
    }
}

impl std::error::Error for ActivateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Conflict(_) | Self::Invalid(_) => None,
        }
    }
}

pub type ActivateResult<T> = Result<T, ActivateError>;

/// Options for [`profile_activate`].
#[derive(Clone, Debug)]
pub struct ActivateOptions<'a> {
    pub interface: &'a str,
    pub specs: &'a [String],
    pub lock: Option<&'a str>,
}

impl<'a> ActivateOptions<'a> {
    pub fn new(interface: &'a str, specs: &'a [String], lock: Option<&'a str>) -> Self {
        Self {
            interface,
            specs,
            lock,
        }
    }
}

/// Build the next generation from `entries` and make it current.
///
/// Everything is validated before the generation is created. The profile
/// link is flipped only after the new generation is complete.
pub fn profile_activate(
    entries: &[Entry],
    profile: &Path,
    options: ActivateOptions<'_>,
) -> ActivateResult<PathBuf> {
    let provenance = Provenance {
        run_id: None,
        interface: options.interface.to_string(),
        specs: options.specs.to_vec(),
        lock: options.lock.map(str::to_string),
    };
    create_generation(profile, entries, Some(&provenance))
}

/// All generations, oldest first, with the provenance of each.
pub fn profile_generations(
    profile: &Path,
) -> ActivateResult<Vec<(PathBuf, Option<Provenance>)>> {
    Ok(scan_generations(profile)?
        .into_iter()
        .map(|(_, path)| {
            let provenance = generation_provenance(&path);
            (path, provenance)
        })
        .collect())
}

/// Provenance of one generation, or `None`. Never raises.
pub fn generation_provenance(generation: &Path) -> Option<Provenance> {
    read_provenance(generation).ok().flatten()
}

/// Repoint the profile at generation number `generation`.
pub fn profile_rollback(profile: &Path, generation: i64) -> ActivateResult<PathBuf> {
    if generation < 0 {
        return Err(ActivateError::Invalid(format!(
            "generation must not be negative: {generation}"
        )));
    }
    let wanted = generation as u64;
    let root = profile_root(profile);
    fs::create_dir_all(&root)?;
    let _lock = ProfileLock::acquire(&root)?;
    let path = scan_generations(profile)?
        .into_iter()
        .find_map(|(number, path)| (number == wanted).then_some(path))
        .ok_or_else(|| {
            ActivateError::Conflict(format!("generation {generation} does not exist"))
        })?;
    flip_profile(profile, &path)?;
    Ok(path)
}

/// Build a generation with every entry named `name` removed, then make it
/// current. The new generation inherits the current generation's
/// provenance when there is one.
pub fn profile_remove(
    profile: &Path,
    name: &str,
    entries: &[Entry],
) -> ActivateResult<PathBuf> {
    validate_entries(entries)?;
    let mut remaining = Vec::with_capacity(entries.len());
    let mut removed = 0_usize;
    for entry in entries {
        if entry.name == name {
            removed += 1;
        } else {
            remaining.push(entry.clone());
        }
    }
    if removed == 0 {
        return Err(ActivateError::Conflict(format!(
            "no entry named {name:?} in this generation"
        )));
    }
    let provenance = current_generation(profile)
        .ok()
        .and_then(|generation| generation_provenance(&generation));
    create_generation(profile, &remaining, provenance.as_ref())
}

/// Pin `slot` of `name` against updates.
pub fn profile_hold(profile: &Path, name: &str, slot: &str) -> ActivateResult<()> {
    let root = profile_root(profile);
    fs::create_dir_all(&root)?;
    let _lock = ProfileLock::acquire(&root)?;
    let mut holds = read_holds_set(profile)?;
    if holds.insert((name.to_string(), slot.to_string())) {
        write_holds_set(profile, &holds)?;
    }
    Ok(())
}

/// Release a slot pin.
pub fn profile_unhold(profile: &Path, name: &str, slot: &str) -> ActivateResult<()> {
    let root = profile_root(profile);
    fs::create_dir_all(&root)?;
    let _lock = ProfileLock::acquire(&root)?;
    let mut holds = read_holds_set(profile)?;
    if holds.remove(&(name.to_string(), slot.to_string())) {
        write_holds_set(profile, &holds)?;
    }
    Ok(())
}

/// Whether `slot` of `name` is pinned.
pub fn profile_held(profile: &Path, name: &str, slot: &str) -> ActivateResult<bool> {
    Ok(read_holds_set(profile)?.contains(&(name.to_string(), slot.to_string())))
}

/// Where the profile link points today.
pub fn current_generation(profile: &Path) -> ActivateResult<PathBuf> {
    let link = current_link(profile, false)?;
    read_link_absolute(&link).map_err(ActivateError::Io)
}

/// All holds as `(name, slot)` pairs, sorted. An absent file means none.
pub fn read_holds(profile: &Path) -> ActivateResult<Vec<(String, String)>> {
    Ok(read_holds_set(profile)?.into_iter().collect())
}

/// Keep the newest `keep` generations (and the current one), deleting the
/// rest. Returns `(kept, deleted)`, both oldest first.
pub fn profile_gc(
    profile: &Path,
    keep: usize,
) -> ActivateResult<(Vec<PathBuf>, Vec<PathBuf>)> {
    if keep == 0 {
        return Err(ActivateError::Invalid(
            "keep must be a positive integer".to_string(),
        ));
    }
    let root = profile_root(profile);
    fs::create_dir_all(&root)?;
    let _lock = ProfileLock::acquire(&root)?;
    let generations = scan_generations(profile)?;
    if generations.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let current = current_generation(profile)
        .ok()
        .map(|path| normalize_path(&path));
    let keep_from = generations.len().saturating_sub(keep);
    let mut kept = Vec::new();
    let mut deleted = Vec::new();
    for (index, (_, path)) in generations.into_iter().enumerate() {
        let is_current = current
            .as_deref()
            .map(|current| current == normalize_path(&path))
            .unwrap_or(false);
        if index >= keep_from || is_current {
            kept.push(path);
        } else {
            fs::remove_dir_all(&path)?;
            deleted.push(path);
        }
    }
    Ok((kept, deleted))
}

fn validate_entries(entries: &[Entry]) -> ActivateResult<()> {
    let mut names = BTreeSet::new();
    for entry in entries {
        validate_entry_name(&entry.name)?;
        if !names.insert(entry.name.as_str()) {
            return Err(ActivateError::Conflict(format!(
                "duplicate entry name {:?}",
                entry.name
            )));
        }
        if !entry.target.is_absolute() {
            return Err(ActivateError::Invalid(format!(
                "entry {:?} target is not absolute: {}",
                entry.name,
                entry.target.display()
            )));
        }
    }
    Ok(())
}

fn validate_entry_name(name: &str) -> ActivateResult<()> {
    if name.is_empty() {
        return Err(ActivateError::Invalid("entry name is empty".to_string()));
    }
    if name == "." || name == ".." {
        return Err(ActivateError::Invalid(format!(
            "entry name is not a normal path component: {name:?}"
        )));
    }
    if name.contains('/') || name.contains('\0') {
        return Err(ActivateError::Invalid(format!(
            "entry name must be one path component: {name:?}"
        )));
    }
    Ok(())
}

fn create_generation(
    profile: &Path,
    entries: &[Entry],
    provenance: Option<&Provenance>,
) -> ActivateResult<PathBuf> {
    validate_entries(entries)?;

    let root = profile_root(profile);
    fs::create_dir_all(&root)?;
    let _lock = ProfileLock::acquire(&root)?;

    let prefix = generation_prefix(profile);
    let number = next_generation_number(profile)?;
    let final_dir = root.join(format!("{prefix}-{number:03}"));
    if final_dir.exists() {
        return Err(ActivateError::Conflict(format!(
            "generation already exists: {}",
            final_dir.display()
        )));
    }

    let temporary = temp_path(&root, &format!("{prefix}-{number:03}"));
    fs::create_dir(&temporary)?;

    let mut installed = false;
    let result = (|| -> ActivateResult<()> {
        for entry in entries {
            symlink(&entry.target, temporary.join(&entry.name))?;
        }
        if let Some(provenance) = provenance {
            write_provenance(&temporary, provenance)?;
        }
        fs::rename(&temporary, &final_dir)?;
        installed = true;
        flip_profile(profile, &final_dir)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&temporary);
        if installed {
            let _ = fs::remove_dir_all(&final_dir);
        }
    }
    result?;
    Ok(final_dir)
}

fn next_generation_number(profile: &Path) -> ActivateResult<u64> {
    Ok(scan_generations(profile)?
        .last()
        .map(|(number, _)| number + 1)
        .unwrap_or(1))
}

fn scan_generations(profile: &Path) -> ActivateResult<Vec<(u64, PathBuf)>> {
    let root = profile_root(profile);
    let prefix = generation_prefix(profile);
    let mut generations = Vec::new();
    let directory = match fs::read_dir(&root) {
        Ok(directory) => directory,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(generations),
        Err(error) => return Err(error.into()),
    };
    for entry in directory {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if let Some(number) = generation_number(name, &prefix) {
            generations.push((number, entry.path()));
        }
    }
    generations.sort_by_key(|(number, _)| *number);
    Ok(generations)
}

fn generation_number(name: &str, prefix: &str) -> Option<u64> {
    let rest = name.strip_prefix(prefix)?.strip_prefix('-')?;
    if rest.is_empty() || !rest.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    rest.parse().ok()
}

fn generation_prefix(profile: &Path) -> String {
    profile
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(GENERATION_PREFIX)
        .to_string()
}

fn profile_root(profile: &Path) -> PathBuf {
    match fs::symlink_metadata(profile) {
        Ok(metadata) if metadata.file_type().is_symlink() => parent_or_dot(profile),
        Ok(metadata) if metadata.is_dir() => profile.to_path_buf(),
        Ok(_) => parent_or_dot(profile),
        Err(_) => profile.to_path_buf(),
    }
}

fn parent_or_dot(path: &Path) -> PathBuf {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn holds_path(profile: &Path) -> PathBuf {
    profile_root(profile).join(HOLDS_FILE)
}

fn current_link(profile: &Path, create_hint: bool) -> ActivateResult<PathBuf> {
    if is_symlink(profile) {
        return Ok(profile.to_path_buf());
    }
    let current = profile.join(CURRENT_LINK);
    if is_symlink(&current) {
        return Ok(current);
    }
    let legacy = profile.join(LEGACY_PROFILE_LINK);
    if is_symlink(&legacy) {
        return Ok(legacy);
    }
    if create_hint {
        return Ok(current);
    }
    Err(ActivateError::Conflict(format!(
        "no profile link under {}",
        profile.display()
    )))
}

fn flip_profile(profile: &Path, generation: &Path) -> ActivateResult<()> {
    let link = current_link(profile, true)?;
    let parent = link.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let target = make_absolute(generation)?;
    let stem = link
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(GENERATION_PREFIX);
    let temporary = temp_path(parent, &format!("{stem}.link"));
    symlink(&target, &temporary)?;
    if let Err(error) = fs::rename(&temporary, &link) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    sync_dir(parent);
    Ok(())
}

fn is_symlink(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
}

fn read_link_absolute(link: &Path) -> io::Result<PathBuf> {
    let target = fs::read_link(link)?;
    let joined = if target.is_absolute() {
        target
    } else {
        link.parent()
            .unwrap_or_else(|| Path::new("."))
            .join(target)
    };
    make_absolute(&joined)
}

fn make_absolute(path: &Path) -> io::Result<PathBuf> {
    if path.is_absolute() {
        Ok(normalize_path(path))
    } else {
        Ok(normalize_path(&std::env::current_dir()?.join(path)))
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() && !normalized.has_root() {
                    normalized.push("..");
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn read_provenance(generation: &Path) -> io::Result<Option<Provenance>> {
    let primary = generation.join(PROVENANCE_FILE);
    let text = match fs::read_to_string(&primary) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let legacy = generation.join(format!("{PROVENANCE_FILE}.rktd"));
            match fs::read_to_string(legacy) {
                Ok(text) => text,
                Err(legacy_error) if legacy_error.kind() == io::ErrorKind::NotFound => {
                    return Ok(None)
                }
                Err(legacy_error) => return Err(legacy_error),
            }
        }
        Err(error) => return Err(error),
    };
    Ok(parse_provenance(&text))
}

fn parse_provenance(text: &str) -> Option<Provenance> {
    let mut run_id = None;
    let mut interface = None;
    let mut specs = Vec::new();
    let mut lock = None;
    let mut saw_field = false;

    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('\t') else {
            continue;
        };
        let value = unescape_field(value).ok()?;
        match key {
            "run-id" => {
                run_id = Some(value);
                saw_field = true;
            }
            "interface" => {
                interface = Some(value);
                saw_field = true;
            }
            "spec" => {
                specs.push(value);
                saw_field = true;
            }
            "lock" => {
                lock = Some(value);
                saw_field = true;
            }
            _ => {}
        }
    }

    if !saw_field {
        return None;
    }
    Some(Provenance {
        run_id,
        interface: interface?,
        specs,
        lock,
    })
}

fn write_provenance(generation: &Path, provenance: &Provenance) -> io::Result<()> {
    let path = generation.join(PROVENANCE_FILE);
    let mut file = File::create(path)?;
    if let Some(run_id) = &provenance.run_id {
        writeln!(file, "run-id\t{}", escape_field(run_id))?;
    }
    writeln!(file, "interface\t{}", escape_field(&provenance.interface))?;
    for spec in &provenance.specs {
        writeln!(file, "spec\t{}", escape_field(spec))?;
    }
    if let Some(lock) = &provenance.lock {
        writeln!(file, "lock\t{}", escape_field(lock))?;
    }
    file.sync_all()
}

fn read_holds_set(profile: &Path) -> ActivateResult<BTreeSet<(String, String)>> {
    let path = holds_path(profile);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(error.into()),
    };
    let mut holds = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, slot)) = line.split_once('\t') else {
            return Err(ActivateError::Invalid(format!(
                "{}:{}: expected name<TAB>slot",
                path.display(),
                index + 1
            )));
        };
        let name = unescape_field(name)?;
        let slot = unescape_field(slot)?;
        if name.is_empty() || slot.is_empty() {
            return Err(ActivateError::Invalid(format!(
                "{}:{}: empty hold name or slot",
                path.display(),
                index + 1
            )));
        }
        holds.insert((name, slot));
    }
    Ok(holds)
}

fn write_holds_set(
    profile: &Path,
    holds: &BTreeSet<(String, String)>,
) -> ActivateResult<()> {
    let root = profile_root(profile);
    fs::create_dir_all(&root)?;
    let mut text = String::new();
    for (name, slot) in holds {
        text.push_str(&escape_field(name));
        text.push('\t');
        text.push_str(&escape_field(slot));
        text.push('\n');
    }
    atomic_write(&holds_path(profile), text.as_bytes())?;
    Ok(())
}

fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("data");
    let temporary = temp_path(parent, stem);

    let write_result = (|| -> io::Result<()> {
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    sync_dir(parent);
    Ok(())
}

fn escape_field(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn unescape_field(value: &str) -> io::Result<String> {
    let mut unescaped = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            unescaped.push(character);
            continue;
        }
        match characters.next() {
            Some('\\') => unescaped.push('\\'),
            Some('t') => unescaped.push('\t'),
            Some('n') => unescaped.push('\n'),
            Some('r') => unescaped.push('\r'),
            Some(other) => {
                unescaped.push('\\');
                unescaped.push(other);
            }
            None => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "field ends with a dangling escape",
                ))
            }
        }
    }
    Ok(unescaped)
}

fn temp_path(parent: &Path, stem: &str) -> PathBuf {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let stem: String = stem
        .chars()
        .map(|character| {
            if character == '/' || character == '\\' {
                '_'
            } else {
                character
            }
        })
        .collect();
    parent.join(format!(
        ".{stem}.tmp.{}.{nanos}.{counter}",
        std::process::id()
    ))
}

fn sync_dir(directory: &Path) {
    if let Ok(file) = File::open(directory) {
        let _ = file.sync_all();
    }
}

struct ProfileLock {
    path: PathBuf,
}

impl ProfileLock {
    fn acquire(root: &Path) -> ActivateResult<Self> {
        let path = root.join(LOCK_FILE);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                let _ = file.sync_all();
                Ok(Self { path })
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                Err(ActivateError::Conflict(format!(
                    "profile is locked: {}",
                    path.display()
                )))
            }
            Err(error) => Err(error.into()),
        }
    }
}

impl Drop for ProfileLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl From<ActivateError> for crate::errors::error_type::ExnFailState {
    fn from(error: ActivateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let message = error.to_string();
        ExnFailState::new(message, StateKind::Activate, Vec::new(), None, Some(Box::new(error)))
    }
}
