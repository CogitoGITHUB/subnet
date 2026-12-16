// build-cache.rs -- the reuse decision: do we ALREADY have this exact
// build? On a hit the executor is skipped and the stored tree is handed
// back; on a miss the build runs once and what it produced is filed
// under the address it was built from. (FEATURE-binary-cache.org;
// plan/new-components/binary-cache.org, step 25.)
//
// The address arrives already computed. build/ may not depend on store/
// under the one-way ledger (MAY_USE
// build: process errors narration spec -- store is not on it, and
// FEATURE-binary-cache.org's "build sits above store" is not in that
// table yet), so the dependency is inverted instead of broken: the
// caller that may see both areas hashes the tree with
// store/content-address and hands the digest over. That is also why
// hash_of is a parameter rather than a call: one hashing implementation
// in this project, injected, never copied. The ledger line this wants
// is one row in that table; until it is added the inversion stands.
//
// HASH_OF is the caller's tree-hash: Fn(&Path) -> String. It is used
// twice and nowhere else, both times to answer the only question a
// cache may be asked: do these bytes still hash to what the entry says
// they hash to.
//
// WHAT THE KEY IS. The address, and nothing else, and the address is
// computed over the source tree's content, the recipe, the prefix and
// the pinned toolchain (store/content-address lists every covered and
// excluded input). This file never widens or narrows that set, and it
// never keys on mtime, on the work dir or on the tree's path: a key
// that added one of those would miss every time it should hit.
//
// NEVER A HIT WITHOUT A MATCH. A hit requires an entry that exists, whose
// recorded address is the one asked for, and whose stored tree STILL
// hashes to the digest recorded when it was filed. Anything else -- a
// missing record, a short read, a digest that disagrees -- is narrated
// as a WARN and answered as a MISS, never as a failure and never as a
// hit (FEATURE refusals). A cache that guesses here installs the wrong
// bytes and blames the package.
//
// WRITES. Every write goes under the cache root the caller derives from
// the scope seam (D-029, machine/directories's roots-cache), never into
// the source tree, and every one of them is inside store_artifact -- the
// single choke point, so there is exactly one place to audit. An entry
// is built in staging and moved into place with one rename, so a reader
// sees either no entry or a whole one, and a killed run leaves a staging
// dir rather than a half entry. The live vault lock is never in this
// path, and never overwritten.
//
// REBUILD IS NEVER AN ERROR. Nothing here reaches the network, and a miss
// only costs a build.

#![allow(dead_code)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

// The narration seam: `warn`, `step`, `decide` and `skip` are the
// narration module's calls, kept under their own names. They write to
// stderr so a cache decision is visible without changing what the cache
// returns.

fn warn(area: &str, message: &str) {
    eprintln!("warning [{area}]: {message}");
}

fn step(area: &str, name: &str, message: &str, how: &str, inputs: &[&str]) {
    eprintln!(
        "[{area}] {name}: {message} (how: {how}; inputs: {})",
        inputs.join(", ")
    );
}

fn decide(area: &str, name: &str, message: &str, chosen: &str, alternatives: &[&str]) {
    eprintln!(
        "[{area}] decide {name}: {message} (chosen: {chosen}; alternatives: {})",
        alternatives.join(", ")
    );
}

fn skip(area: &str, what: &str, message: &str) {
    eprintln!("[{area}] skip {what}: {message}");
}

// ---------------------------------------------------------------------------
// Where entries live: <cache-root>/state/build-cache/{entries,staging},
// the app dir under the cache root, exactly as the data root carries
// state/events and state/vault.

fn cache_dir(cache_root: &Path) -> PathBuf {
    cache_root.join("state").join("build-cache")
}

fn entries_dir(cache_root: &Path) -> PathBuf {
    cache_dir(cache_root).join("entries")
}

fn staging_dir(cache_root: &Path) -> PathBuf {
    cache_dir(cache_root).join("staging")
}

// The leaf an address is filed under. Twelve hex characters, the width
// package-plan-store-dir already uses (spec/plan-hash, D-023): a short
// leaf keeps the tree browsable, and a collision is caught by the
// recorded address check rather than by pretending 12 hex cannot clash.
fn address_leaf(address: &str) -> String {
    address.chars().take(12).collect()
}

const ARTIFACT_LEAF: &str = "artifact";

// The record beside the stored tree: one line of plain data,
// `entry <address> <artifact-digest>`.
const RECORD_LEAF: &str = "entry.record";

pub fn cache_entry_dir(cache_root: &Path, address: &str) -> PathBuf {
    entries_dir(cache_root).join(address_leaf(address))
}

// A fresh name for a staging directory, the equivalent of a gensym: a
// counter plus the process id, so two runs never share a staging path.
fn unique_name(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{n}", std::process::id())
}

// ---------------------------------------------------------------------------
// The entry record: (entry ADDRESS ARTIFACT-DIGEST), plain data, written
// once when the entry is filed. ARTIFACT-DIGEST is the digest of the
// tree as stored, so a later verify can re-hash and name both sides; the
// source tree's own digest is not repeated here, because ADDRESS already
// commits to it.

#[derive(Debug, Clone, PartialEq, Eq)]
struct EntryRecord {
    address: String,
    artifact_digest: String,
}

// The record's text -> Some(entry-record) when it is exactly one entry
// datum, None otherwise.
fn read_record(d: &str) -> Option<EntryRecord> {
    let mut parts = d.split_whitespace();
    if parts.next()? != "entry" {
        return None;
    }
    let address = parts.next()?;
    let artifact_digest = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    Some(EntryRecord {
        address: address.to_string(),
        artifact_digest: artifact_digest.to_string(),
    })
}

// entry dir -> Option<entry-record>, a damaged or missing record reads
// as nothing, which the caller answers as a miss.
fn load_record(entry: &Path) -> Option<EntryRecord> {
    let text = fs::read_to_string(entry.join(RECORD_LEAF)).ok()?;
    read_record(&text)
}

// ---------------------------------------------------------------------------
// Lookup: the only place a hit is claimed.

pub fn cache_lookup(
    cache_root: &Path,
    address: &str,
    hash_of: &dyn Fn(&Path) -> String,
) -> Option<PathBuf> {
    let entry = cache_entry_dir(cache_root, address);
    if !entry.is_dir() {
        return None;
    }

    let rec = load_record(&entry);
    let tree = entry.join(ARTIFACT_LEAF);

    let Some(rec) = rec else {
        warn(
            "build",
            &format!(
                "{}: no readable record; the entry is not trusted",
                entry.display()
            ),
        );
        return None;
    };

    if rec.address != address {
        warn(
            "build",
            &format!(
                "{}: this leaf records another address ({} vs {}); the entry is not trusted",
                entry.display(),
                rec.address,
                address
            ),
        );
        return None;
    }

    if !tree.is_dir() {
        warn(
            "build",
            &format!(
                "{}: the entry has no stored tree; it is not trusted",
                tree.display()
            ),
        );
        return None;
    }

    // The re-hash: a cache is never a source of truth, so the bytes are
    // read again and compared before they are handed out.
    let on_disk = hash_of(&tree);
    if on_disk == rec.artifact_digest {
        step(
            "build",
            "cache-hit",
            "the stored tree re-hashes to the digest recorded for it",
            address,
            &[&on_disk],
        );
        Some(tree)
    } else {
        warn(
            "build",
            &format!(
                "{}: the stored tree does not hash to its record ({} recorded, {} on disk); the entry is not trusted",
                tree.display(),
                rec.artifact_digest,
                on_disk
            ),
        );
        None
    }
}

// ---------------------------------------------------------------------------
// Store: the one write choke point in this file.

// cache-root address built-tree digest -> entry path, file what the build
// produced under ADDRESS and answer the entry. The staging entry gets
// the built bytes AND the record before the rename, so an entry is
// never visible without the digest that vouches for it.
fn store_artifact(
    cache_root: &Path,
    address: &str,
    built_tree: &Path,
    digest: &str,
) -> io::Result<PathBuf> {
    let staging_entry = staging_dir(cache_root).join(unique_name("entry"));
    let entry = cache_entry_dir(cache_root, address);

    fs::create_dir_all(&staging_entry)?;
    fs::rename(built_tree, staging_entry.join(ARTIFACT_LEAF))?;
    write_record(&staging_entry, address, digest)?;
    fs::create_dir_all(entries_dir(cache_root))?;

    // An entry for this address is either absent or one whose bytes did
    // not hash to its record -- the caller is here because it missed -- so
    // replacing it is the whole repair. Content addressing makes the
    // replacement harmless: both sides claim the same inputs.
    if entry.is_dir() {
        fs::remove_dir_all(&entry)?;
    }
    fs::rename(&staging_entry, &entry)?;

    step(
        "build",
        "cache-store",
        "the built tree is filed under the address it was built from",
        address,
        &[&entry.display().to_string()],
    );
    Ok(entry)
}

// staging-entry address digest -> the record beside the stored tree
fn write_record(staging_entry: &Path, address: &str, digest: &str) -> io::Result<()> {
    fs::write(
        staging_entry.join(RECORD_LEAF),
        format!("entry {address} {digest}\n"),
    )
}

// ---------------------------------------------------------------------------
// The decision.

// cache-root address produce hash-of -> (cached?, tree)
pub fn cache_with_build(
    cache_root: &Path,
    address: &str,
    produce: &dyn Fn(&Path) -> PathBuf,
    hash_of: &dyn Fn(&Path) -> String,
) -> io::Result<(bool, PathBuf)> {
    // The lookup gets HASH-OF: without it there is no re-hash to do, and
    // a hit would rest on the record alone, which is the guess this file
    // refuses to make (NEVER A HIT WITHOUT A MATCH).
    if let Some(hit) = cache_lookup(cache_root, address, hash_of) {
        decide(
            "build",
            "reuse",
            "the cache already holds a tree for these exact inputs",
            &hit.display().to_string(),
            &["rebuild"],
        );
        skip(
            "build",
            &hit.display().to_string(),
            "the executor does not run; the stored tree is reused",
        );
        return Ok((true, hit));
    }

    let staging_tree = staging_dir(cache_root)
        .join(unique_name("tree"))
        .join(ARTIFACT_LEAF);

    // The tree is there before the build starts: a step that copies into
    // it must find the directory waiting.
    fs::create_dir_all(&staging_tree)?;
    let built = produce(&staging_tree);

    // The digest is over what the build produced, which is not
    // necessarily the path it was handed.
    let digest = hash_of(&built);
    let entry = store_artifact(cache_root, address, &built, &digest)?;

    decide(
        "build",
        "rebuild",
        "no cache entry holds these inputs, so the build ran once",
        &entry.display().to_string(),
        &["reuse"],
    );
    Ok((false, entry.join(ARTIFACT_LEAF)))
}
