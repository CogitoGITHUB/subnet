// query.rs -- answer why, owner and verify. Read-only (E-17): no
// spawn beyond vault reads, no writes anywhere, no locks. Data plus
// rendered text per question; kind Config for a package or path the
// inputs do not know. Ownership parses store-layout link targets
// (mirrors activate.rs generation-owner-names); dev checkouts name
// nothing until E-19.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::errors::error_type::{raise_state_error, ErrorKind, StateError};
use crate::git::vault::{vault_add, vault_export_commit, VaultAddOptions};
use crate::install::activate::{current_generation, profile_held, read_holds};
use crate::narration::narration::{decide, skip, step, with_op, OpKind};
use crate::spec::version::version_to_string;
use crate::store::lockfile::LockEntry;
use crate::store::manifest::ManifestEntry;

/// lockentries manifest-entries string -> why-datum, spec/slot/pin
/// (name, version, slot, flags, commit, url)
pub type WhyDatum = (String, String, String, Vec<String>, String, String);

/// path-string string -> claim, owner and target
pub type Claim = (Option<String>, String);

/// vault current name pin -> verify-datum, tree against its pin
pub type VerifyDatum = (String, bool, Vec<String>);

/// profile locks -> status rows, one per installed package
pub type StatusRow = (String, String, String, bool, Vec<String>);

// string -> string, store-layout owner segment or None (dev trees: E-19)
fn target_owner(target: &str) -> Option<String> {
    const MARKER: &str = "/store/";
    let mut from = 0;
    while let Some(at) = target[from..].find(MARKER) {
        let start = from + at + MARKER.len();
        let rest = &target[start..];
        if let Some(end) = rest.find('/') {
            if end > 0 {
                return Some(rest[..end].to_string());
            }
        }
        from = start;
    }
    None
}

// lockentries manifest-entries string -> why-datum
pub fn query_why(
    locks: &[LockEntry],
    manifests: &[ManifestEntry],
    name: &str,
) -> Result<WhyDatum, StateError> {
    // D-036: a read-only query still narrates WHY it looked where it
    // looked, so "why is this installed" has an answer on the record and
    // not just on the screen.
    with_op(
        OpKind::Query.as_str(),
        name,
        "the user asked why this package is present",
        Some("lockfile first, then the manifest"),
        &[],
        || {
            step(
                OpKind::Query.as_str(),
                "lockfile",
                "the lockfile is authoritative for what is pinned",
             None, &[]);
            let lock_hit = locks.iter().find(|e| e.name().to_string() == name);
            let lock_hit = match lock_hit {
                Some(e) => e,
                None => {
                    skip(OpKind::Query.as_str(), name, "no lockfile entry names this package");
                    return Err(raise_state_error!(
                        ErrorKind::Config,
                        "query-why",
                        "package not in lockfile",
                        &[("package", name)],
                        None,
                    ));
                }
            };
            step(
                OpKind::Query.as_str(),
                "manifest",
                "the manifest says where the source came from",
             None, &[]);
            let manifest_hit = manifests.iter().find(|e| e.name().to_string() == name);
            let manifest_hit = match manifest_hit {
                Some(e) => e,
                None => {
                    skip(OpKind::Query.as_str(), name, "no manifest entry names this package");
                    return Err(raise_state_error!(
                        ErrorKind::Config,
                        "query-why",
                        "package not in manifest",
                        &[("package", name)],
                        None,
                    ));
                }
            };
            decide(
                OpKind::Query.as_str(),
                name,
                "both records agree, so the answer is certain",
                manifest_hit.url(),
                &["lockfile only".to_string(), "manifest only".to_string()],
            );
            Ok((
                name.to_string(),
                lock_hit.version().to_string(),
                lock_hit.slot().to_string(),
                lock_hit
                    .flags()
                    .iter()
                    .map(|(flag, value)| {
                        format!("{flag}={}", if *value { "#t" } else { "#f" })
                    })
                    .collect(),
                lock_hit.commit().to_string(),
                manifest_hit.url().to_string(),
            ))
        },
    )
    .map_err(Into::into)
}

// why-datum -> string
pub fn why_to_text(w: &WhyDatum) -> String {
    format!(
        "{} {} [{}] flags={:?} pin={} url={}",
        w.0, w.1, w.2, w.3, w.4, w.5
    )
}

// path-string string -> claim. The current generation is walked for
// links; rel must be relative and inside. Free paths answer None.
pub fn query_owner(profile_root: &Path, rel: &str) -> Result<Option<Claim>, StateError> {
    let p = Path::new(rel);
    if p.is_absolute() || p.components().any(|c| c == Component::ParentDir) {
        return Err(raise_state_error!(
            ErrorKind::Config,
            "query-owner",
            "path escapes the profile",
            &[("path", rel)],
            None,
        ));
    }
    let link = profile_root.join("profile");
    if !link_exists(&link) {
        return Err(raise_state_error!(
            ErrorKind::Config,
            "query-owner",
            "no active profile",
            &[],
            None,
        ));
    }
    let resolved = fs::canonicalize(&link)
        .map_err(|e| io_error("query-owner", "cannot resolve the profile", &e))?;
    // G-04: the ledger answers first. It is the record the generation
    // was built from; the tree walk below is only the fallback for
    // generations predating ledgers.
    let from_ledger = read_ledger(&resolved.join("ledger.rktd")).and_then(|triples| {
        triples
            .into_iter()
            .find(|t| t.2 == rel)
            .map(|t| (owner_name(&t.0), t.1))
    });
    if from_ledger.is_some() {
        return Ok(from_ledger);
    }
    walk_owner(&resolved, &resolved, rel)
}

fn walk_owner(dir: &Path, base: &Path, rel: &str) -> Result<Option<Claim>, StateError> {
    for full in
        directory_list(dir).map_err(|e| io_error("query-owner", "cannot list the generation", &e))?
    {
        if link_exists(&full) {
            let target = fs::canonicalize(&full)
                .ok()
                .map(|p| path_to_string(&p));
            let here = path_to_string(&find_relative_path(base, &full));
            if let Some(target) = target {
                if here == rel {
                    return Ok(Some((target_owner(&target), target)));
                }
            }
        } else if full.is_dir() {
            if let Some(hit) = walk_owner(&full, base, rel)? {
                return Ok(Some(hit));
            }
        }
    }
    Ok(None)
}

fn owner_name(text: &str) -> Option<String> {
    if text == "#f" {
        None
    } else {
        Some(text.to_string())
    }
}

// claim string -> string
pub fn owner_to_text(claim: Option<&Claim>, rel: &str) -> String {
    match claim {
        None => format!("{rel} is free"),
        Some((owner, target)) => match owner {
            None => format!("{rel} claimed by an unnamed tree (-> {target})"),
            Some(owner) => format!("{rel} owned by {owner}"),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InventoryKind {
    Link,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InventoryEntry {
    rel: String,
    kind: InventoryKind,
    payload: Vec<u8>,
}

// path -> (listof list), (rel kind payload) file inventory
fn tree_inventory(dir: &Path) -> io::Result<Vec<InventoryEntry>> {
    let mut out = Vec::new();
    walk_inventory(dir, ".", &mut out)?;
    Ok(out)
}

fn walk_inventory(base: &Path, rel: &str, out: &mut Vec<InventoryEntry>) -> io::Result<()> {
    for q in directory_list(&base.join(rel))? {
        let name = file_name(&q);
        let r = if rel == "." {
            name
        } else {
            format!("{rel}/{name}")
        };
        let full = base.join(&r);
        if link_exists(&full) {
            let target = fs::canonicalize(&full)
                .ok()
                .map(|p| os_bytes(p.as_os_str()));
            out.insert(
                0,
                InventoryEntry {
                    rel: r,
                    kind: InventoryKind::Link,
                    payload: target.unwrap_or_else(|| b"dangling".to_vec()),
                },
            );
        } else if full.is_dir() {
            walk_inventory(base, &r, out)?;
        } else if full.is_file() {
            let data = fs::read(&full)?;
            out.insert(
                0,
                InventoryEntry {
                    rel: r,
                    kind: InventoryKind::File,
                    payload: data,
                },
            );
        }
    }
    Ok(())
}

// vault current name pin -> verify-datum. The pin is exported to a
// temp staging dir and compared file by file; only equal bytes pass.
pub fn query_verify(
    vault_root: &Path,
    current: &Path,
    name: &str,
    pin: &str,
) -> Result<VerifyDatum, StateError> {
    if !current.is_dir() {
        let dir = path_to_string(current);
        return Err(raise_state_error!(
            ErrorKind::Config,
            "query-verify",
            "current tree missing",
            &[("dir", dir.as_str())],
            None,
        ));
    }
    let stage = make_temporary_directory("state-verify")
        .map_err(|e| io_error("query-verify", "cannot create a staging directory", &e))?;
    let tree = stage.join("tree");
    fs::create_dir(&tree)
        .map_err(|e| io_error("query-verify", "cannot create the staging tree", &e))?;
    let result = verify_diffs(vault_root, current, name, pin, &tree);
    let cleanup = delete_directory_files(&stage);
    let diffs = result?;
    cleanup
        .map_err(|e| io_error("query-verify", "cannot remove the staging directory", &e))?;
    Ok((name.to_string(), diffs.is_empty(), diffs))
}

fn verify_diffs(
    vault_root: &Path,
    current: &Path,
    name: &str,
    pin: &str,
    tree: &Path,
) -> Result<Vec<String>, StateError> {
    vault_export_commit(
        vault_root,
        name,
        pin,
        tree,
        &crate::git::vault::RunOptions::default(),
    )?;
    let want: HashMap<String, (InventoryKind, Vec<u8>)> = tree_inventory(tree)
        .map_err(|e| io_error("query-verify", "cannot read the exported tree", &e))?
        .into_iter()
        .map(|f| (f.rel, (f.kind, f.payload)))
        .collect();
    let current_inv = tree_inventory(current)
        .map_err(|e| io_error("query-verify", "cannot read the current tree", &e))?;
    let mut diffs_rev: Vec<String> = Vec::new();
    for f in &current_inv {
        match want.get(&f.rel) {
            None => diffs_rev.insert(0, format!("local-only: {}", f.rel)),
            Some(hit) => {
                if hit.0 != f.kind || hit.1 != f.payload {
                    diffs_rev.insert(0, format!("changed: {}", f.rel));
                }
            }
        }
    }
    let have: HashSet<&str> = current_inv.iter().map(|f| f.rel.as_str()).collect();
    for f in tree_inventory(tree)
        .map_err(|e| io_error("query-verify", "cannot read the exported tree", &e))?
    {
        if !have.contains(f.rel.as_str()) {
            diffs_rev.insert(0, format!("vault-only: {}", f.rel));
        }
    }
    Ok(diffs_rev)
}

// verify-datum -> string
pub fn verify_to_text(v: &VerifyDatum) -> String {
    if v.1 {
        format!("{}: verified", v.0)
    } else {
        format!("{}: MISMATCH {}", v.0, v.2.join("; "))
    }
}

// G-03: verify as its own stage. query-verify REPORTS diffs; these two
// REFUSE with kind Verify (exit 6). Source first, then tree: a moved
// source means the pin no longer names what was reviewed, and a
// changed tree means the bytes are not what the pin says.

// path-string path-string string string -> Result
pub fn verify_tree(
    vault_root: &Path,
    current: &Path,
    name: &str,
    pin: &str,
) -> Result<(), StateError> {
    with_op(
        OpKind::Verify.as_str(),
        &format!("{name} at {pin}"),
        "the live tree must be byte-identical to its pin",
        None,
        &[name.to_string(), pin.to_string()],
        || -> Result<(), StateError> {
            let v = query_verify(vault_root, current, name, pin)?;
            if v.1 {
                step(
                    OpKind::Verify.as_str(),
                    "match",
                    "every byte of the tree matches the pinned commit",
                 None, &[]);
                Ok(())
            } else {
                let diffs = v.2.join("; ");
                skip(
                    OpKind::Verify.as_str(),
                    &format!("{name} {pin}"),
                    &format!("the tree differs: {diffs}"),
                );
                Err(raise_state_error!(
                    ErrorKind::Verify,
                    "verify-tree",
                    &format!("{name}: tree does not match pin {pin}"),
                    &[("diffs", diffs.as_str())],
                    None,
                ))
            }
        },
    )
    .map_err(Into::into)
}

// path-string string string string -> Result
pub fn verify_source(
    vault_root: &Path,
    name: &str,
    url: &str,
    pin: &str,
) -> Result<(), StateError> {
    with_op(
        OpKind::Verify.as_str(),
        name,
        "the source must still resolve to the pinned commit",
        None,
        &[url.to_string(), pin.to_string()],
        || -> Result<(), StateError> {
            let added = vault_add(vault_root, name, url, &VaultAddOptions::default())?;
            let remote = added.pin;
            if remote.as_str() == pin {
                step(
                    OpKind::Verify.as_str(),
                    "pin",
                    "the source resolves to exactly the recorded commit",
                 None, &[]);
                Ok(())
            } else {
                skip(
                    OpKind::Verify.as_str(),
                    name,
                    &format!("the source moved from {pin} to {remote}"),
                );
                Err(raise_state_error!(
                    ErrorKind::Verify,
                    "verify-source",
                    &format!("{name}: source moved from {pin} to {remote}"),
                    &[("want", pin), ("got", remote.as_str())],
                    None,
                ))
            }
        },
    )
    .map_err(Into::into)
}

// ---------------------------------------------------------------------------
// Status (G-11). Installed comes from the generation ledger, held from
// the holds file, outdated from the vault via update-all. Each answers
// which source it consulted, so "what is installed" is never a guess.

// path -> (listof list) or None, ledger triples of one generation
fn ledger_triples(generation_dir: &Path) -> Option<Vec<(String, String, String)>> {
    read_ledger(&generation_dir.join("ledger.rktd"))
}

// path-string (listof lock-entry) -> status rows, one per installed
// package: (name version slot held? rels). The ledger is authoritative
// for what is installed; the lock supplies version and slot.
pub fn query_status(
    profile_root: &Path,
    locks: &[LockEntry],
) -> Result<Vec<StatusRow>, StateError> {
    let profile = path_to_string(profile_root);
    with_op(
        OpKind::Query.as_str(),
        &profile,
        "the user asked what is installed",
        Some("the current generation's ledger, slots from the lock"),
        &[profile.clone()],
        || -> Result<Vec<StatusRow>, StateError> {
            step(
                OpKind::Query.as_str(),
                "ledger",
                "the ledger is the record the generation was built from",
             None, &[]);
            let generation_dir = current_generation(profile_root)?;
            let triples = match ledger_triples(&generation_dir) {
                Some(t) => t,
                None => {
                    let generation = path_to_string(&generation_dir);
                    return Err(raise_state_error!(
                        ErrorKind::Config,
                        "query-status",
                        "generation predates ledgers",
                        &[("generation", generation.as_str())],
                        Some("re-activate to write a ledger"),
                    ));
                }
            };
            let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
            for t in &triples {
                by_name
                    .entry(t.0.clone())
                    .or_default()
                    .insert(0, t.2.clone());
            }
            step(
                OpKind::Query.as_str(),
                "holds",
                "a held slot stays installed on purpose, not by accident",
                None,
                &[]);
            let mut names: Vec<String> = by_name.keys().cloned().collect();
            names.sort();
            let mut rows = Vec::new();
            for name in names {
                let lock_hit = locks.iter().find(|e| e.name().to_string() == name);
                let slot = match lock_hit {
                    Some(e) => e.slot().to_string(),
                    None => "unknown".to_string(),
                };
                let version = match lock_hit {
                    Some(e) => e.version().to_string(),
                    None => "unknown".to_string(),
                };
                let held = slot != "unknown" && profile_held(profile_root, &name, &slot)?;
                let mut rels = by_name.get(&name).cloned().unwrap_or_default();
                rels.reverse();
                rows.push((name, version, slot, held, rels));
            }
            Ok(rows)
        },
    )
    .map_err(Into::into)
}

// path-string -> holds, (name slot) pairs as written by profile-hold
pub fn query_held(profile_root: &Path) -> Result<Vec<(String, String)>, StateError> {
    let profile = path_to_string(profile_root);
    with_op(
        OpKind::Query.as_str(),
        &profile,
        "the user asked what is held",
        Some("the profile holds file, absent reads as none held"),
        &[],
        || -> Result<Vec<(String, String)>, StateError> {
            let holds = read_holds(profile_root)?;
            step(
                OpKind::Query.as_str(),
                "holds",
                &format!("{} hold(s) on record", holds.len()),
             None, &[]);
            Ok(holds)
        },
    )
    .map_err(Into::into)
}

// ---------------------------------------------------------------------------
// Filesystem helpers: the nearest std equivalents of the Racket path and
// file operations this module used.

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn link_exists(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

// directory-list: entries sorted by name, as Racket returns them
fn directory_list(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        entries.push(entry?.path());
    }
    entries.sort();
    Ok(entries)
}

// find-relative-path: the shortest relative path from base to path
fn find_relative_path(base: &Path, path: &Path) -> PathBuf {
    let base_parts: Vec<Component> = base.components().collect();
    let path_parts: Vec<Component> = path.components().collect();
    let mut common = 0;
    while common < base_parts.len()
        && common < path_parts.len()
        && base_parts[common] == path_parts[common]
    {
        common += 1;
    }
    let mut out = PathBuf::new();
    for _ in common..base_parts.len() {
        out.push("..");
    }
    for part in &path_parts[common..] {
        out.push(part.as_os_str());
    }
    out
}

fn delete_directory_files(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn make_temporary_directory(prefix: &str) -> io::Result<PathBuf> {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    loop {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let candidate = std::env::temp_dir().join(format!(
            "{prefix}{}-{n}",
            std::process::id()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(unix)]
fn os_bytes(s: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    s.as_bytes().to_vec()
}

#[cfg(not(unix))]
fn os_bytes(s: &OsStr) -> Vec<u8> {
    s.to_string_lossy().into_owned().into_bytes()
}

fn io_error(who: &str, message: &str, err: &io::Error) -> StateError {
    raise_state_error!(
        ErrorKind::Config,
        who,
        &format!("{message}: {err}"),
        &[],
        None,
    )
}

// ---------------------------------------------------------------------------
// Ledger reading. A ledger is a Racket datum:
//   (ledger (name target rel) ...)
// so a small s-expression reader stands in for Racket's read.

#[derive(Clone, Debug, PartialEq, Eq)]
enum Sexp {
    Symbol(String),
    String(String),
    Bool(bool),
    List(Vec<Sexp>),
}

fn read_datum(path: &Path) -> Option<Sexp> {
    let text = fs::read_to_string(path).ok()?;
    let mut parser = DatumParser {
        text: text.as_bytes(),
        pos: 0,
    };
    parser.datum()
}

fn read_ledger(path: &Path) -> Option<Vec<(String, String, String)>> {
    let datum = read_datum(path)?;
    let items = match datum {
        Sexp::List(items) => items,
        _ => return None,
    };
    match items.first() {
        Some(Sexp::Symbol(head)) if head == "ledger" => {}
        _ => return None,
    }
    let mut triples = Vec::new();
    for entry in &items[1..] {
        if let Sexp::List(parts) = entry {
            if parts.len() == 3 {
                triples.push((
                    sexp_text(&parts[0]),
                    sexp_text(&parts[1]),
                    sexp_text(&parts[2]),
                ));
            }
        }
    }
    Some(triples)
}

fn sexp_text(s: &Sexp) -> String {
    match s {
        Sexp::Symbol(text) | Sexp::String(text) => text.clone(),
        Sexp::Bool(true) => "#t".to_string(),
        Sexp::Bool(false) => "#f".to_string(),
        Sexp::List(items) => format!(
            "({})",
            items
                .iter()
                .map(sexp_text)
                .collect::<Vec<_>>()
                .join(" ")
        ),
    }
}

struct DatumParser<'a> {
    text: &'a [u8],
    pos: usize,
}

impl<'a> DatumParser<'a> {
    fn skip_space(&mut self) {
        while self.pos < self.text.len() {
            match self.text[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' | b'\x0c' => self.pos += 1,
                b';' => {
                    while self.pos < self.text.len() && self.text[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                }
                _ => break,
            }
        }
    }

    fn datum(&mut self) -> Option<Sexp> {
        self.skip_space();
        match *self.text.get(self.pos)? {
            b'(' => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    if self.text.get(self.pos) == Some(&b')') {
                        self.pos += 1;
                        return Some(Sexp::List(items));
                    }
                    items.push(self.datum()?);
                }
            }
            b')' => None,
            b'"' => self.string(),
            b'#' => self.hash(),
            _ => self.symbol(),
        }
    }

    fn string(&mut self) -> Option<Sexp> {
        self.pos += 1;
        let mut out: Vec<u8> = Vec::new();
        while self.pos < self.text.len() {
            let b = self.text[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Some(Sexp::String(String::from_utf8_lossy(&out).into_owned())),
                b'\\' => {
                    let escaped = *self.text.get(self.pos)?;
                    self.pos += 1;
                    out.push(match escaped {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'r' => b'\r',
                        b'\\' => b'\\',
                        b'"' => b'"',
                        other => other,
                    });
                }
                other => out.push(other),
            }
        }
        None
    }

    fn hash(&mut self) -> Option<Sexp> {
        if self.text[self.pos..].starts_with(b"#t") {
            self.pos += 2;
            return Some(Sexp::Bool(true));
        }
        if self.text[self.pos..].starts_with(b"#f") {
            self.pos += 2;
            return Some(Sexp::Bool(false));
        }
        self.symbol()
    }

    fn symbol(&mut self) -> Option<Sexp> {
        let start = self.pos;
        while self.pos < self.text.len() {
            match self.text[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' | b'(' | b')' | b'"' | b';' => break,
                _ => self.pos += 1,
            }
        }
        if start == self.pos {
            return None;
        }
        Some(Sexp::Symbol(
            String::from_utf8_lossy(&self.text[start..self.pos]).into_owned(),
        ))
    }
}
