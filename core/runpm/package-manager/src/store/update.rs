//! update.rs -- check, review, skip and apply-delegate (E-16). Own
//! module per ENGINE.org: review logic lives here, not in core or cli.
//!
//! check_package fetches a namespace (vault_add reports the remote
//! pin) and compares it to the lock pin: up-to-date, behind, or
//! fetch-failed. A cancelled fetch is never swallowed. update_all
//! classifies a lockfile: dev packages skip without fetching (they
//! have no pin to compare, DEV-MODE), held slots skip without
//! fetching, the rest check for real. update_report renders one info
//! line per package. update_apply delegates effects to apply_plan
//! with the manifest MANDATORY (updates always record); it adds no
//! machinery of its own. Exit codes never change on skips: skips are
//! data, and a run of pure skips still returns normally.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Condvar, Mutex};

use crate::errors::error_type::StateError;
use crate::git::vault::{
    vault_add, vault_init, vault_list, vault_namespace, RunOptions, VaultAddOptions,
};
use crate::install::activate::profile_held;
use crate::install::apply::{apply_plan, ApplyPlanOptions};
use crate::narration::narration::{skip, step, with_op};
use crate::spec::plan::{Action, Plan};
use crate::store::lockfile::LockEntry;
use crate::store::manifest::{manifest_read, ManifestEntry};

/// The status symbol carried by an update or fetch result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UpdateStatus {
    UpToDate,
    Behind,
    FetchFailed,
    DevSkipped,
    HeldSkipped,
    Present,
    New,
    Failed,
}

impl UpdateStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UpToDate => "up-to-date",
            Self::Behind => "behind",
            Self::FetchFailed => "fetch-failed",
            Self::DevSkipped => "dev-skipped",
            Self::HeldSkipped => "held-skipped",
            Self::Present => "present",
            Self::New => "new",
            Self::Failed => "failed",
        }
    }
}

/// One package's review result: its name, what happened, and the pin,
/// ref or error message that explains it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateResult {
    pub name: String,
    pub status: UpdateStatus,
    pub detail: String,
}

impl UpdateResult {
    fn new(
        name: impl Into<String>,
        status: UpdateStatus,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            status,
            detail: detail.into(),
        }
    }
}

/// The writer handed to apply_plan: an optional (path, text) pair.
pub type Writer = Option<(String, String)>;

/// The cancellation event handed to apply_plan.
pub type Cancel = Option<crate::install::apply::Cancel>;

/// path-string string string string -> result, fetch plus compare.
/// Cancelled escapes; every other state failure becomes fetch-failed.
pub fn check_package(
    vault_root: &Path,
    name: &str,
    url: &str,
    pin: &str,
) -> Result<UpdateResult, StateError> {
    match vault_add(vault_root, name, url, &VaultAddOptions::default()) {
        Ok(added) => {
            let remote = added.pin;
            if remote == pin {
                Ok(UpdateResult::new(name, UpdateStatus::UpToDate, pin))
            } else {
                Ok(UpdateResult::new(name, UpdateStatus::Behind, remote))
            }
        }
        Err(error) if error.is_cancelled() => Err(error.into()),
        Err(error) => Ok(UpdateResult::new(
            name,
            UpdateStatus::FetchFailed,
            error.to_string(),
        )),
    }
}

/// path-or-string -> string, for an event. These entry points are
/// called with both shapes (argv strings, test paths) and an event
/// field is a string.
pub fn as_text(value: impl AsRef<Path>) -> String {
    value.as_ref().to_string_lossy().into_owned()
}

/// path-string lockentries strings path-string -> results. Dev and
/// held packages skip without fetching; the rest check for real.
pub fn update_all(
    vault_root: &Path,
    entries: &[LockEntry],
    dev_names: &[String],
    profile_root: &Path,
) -> Result<Vec<UpdateResult>, StateError> {
    // D-036: an update is a check, not a change, so every package that is
    // NOT checked says why. A dev link and a held slot are the two
    // reasons this project has, and both are narrated rather than
    // silently returning a status string.
    with_op(
        "update",
        &as_text(vault_root),
        "every locked package is checked against the vault",
        Some(
            format!(
                "{} entr(ies), {} dev name(s)",
                entries.len(),
                dev_names.len()
            )
            .as_str(),
        ),
        &[],
        || -> Result<Vec<UpdateResult>, StateError> {
            let mut results = Vec::with_capacity(entries.len());
            for entry in entries {
                let name = entry.name.clone();
                let slot = entry.slot.clone();
                if dev_names.iter().any(|dev| dev == &name) {
                    skip(
                        "update",
                        &name,
                        "it is a dev link, so there is no pin to compare",
                    );
                    results.push(UpdateResult::new(
                        &name,
                        UpdateStatus::DevSkipped,
                        "no pin to compare",
                    ));
                } else if profile_held(profile_root, &name, &slot)? {
                    skip(
                        "update",
                        &format!("{name}/{slot}"),
                        "the slot is pinned by a hold, so it is not checked",
                    );
                    results.push(UpdateResult::new(
                        &name,
                        UpdateStatus::HeldSkipped,
                        "slot pinned",
                    ));
                } else {
                    step(
                        "update",
                        &name,
                        "the vault is asked whether this pin still matches",
                     None, &[]);
                    results.push(check_package(
                        vault_root,
                        &name,
                        &entry.url,
                        &entry.commit,
                    )?);
                }
            }
            Ok(results)
        },
    ).map_err(Into::into)
}

/// results -> strings, one info line per package, input order kept.
pub fn update_report(results: &[UpdateResult]) -> Vec<String> {
    results
        .iter()
        .map(|result| {
            format!(
                "{}: {} ({})",
                result.name,
                result.status.as_str(),
                result.detail
            )
        })
        .collect()
}

/// plan string performer -> void, apply with mandatory manifest.
#[allow(clippy::too_many_arguments)]
pub fn update_apply(
    plan: &Plan,
    input_hash: &str,
    performer: &dyn Fn(&Action),
    state: &Path,
    package: &str,
    slot: &str,
    manifest: &Path,
    manifest_entry: &ManifestEntry,
    writer: Writer,
    cancel: Cancel,
) -> Result<(), StateError> {
    let mut perform = |action: &Action| {
        performer(action);
        Ok(())
    };
    apply_plan(
        plan,
        input_hash,
        &mut perform,
        ApplyPlanOptions {
            state,
            package,
            slot,
            cancel: cancel.as_ref(),
            writer: writer.as_ref().map(|(a, b)| (a.as_str(), b.as_str())),
            manifest: Some(manifest),
            manifest_entry: Some(manifest_entry),
        },
    )
}

// ---------------------------------------------------------------------------
// string -> result, already in the vault. Reports the namespace ref:
// pins live under branch-qualified refs, so no single pin can resolve
// without fetching (which present entries skip by design).
fn resolve_present(name: &str) -> UpdateResult {
    let detail = match vault_namespace(name) {
        Ok(namespace) => namespace,
        Err(error) => error.to_string(),
    };
    UpdateResult::new(name, UpdateStatus::Present, detail)
}

/// path-string string string -> result, fetch plus pin.
fn fetch_new(vault_root: &Path, name: &str, url: &str) -> Result<UpdateResult, StateError> {
    match vault_add(vault_root, name, url, &VaultAddOptions::default()) {
        Ok(added) => Ok(UpdateResult::new(name, UpdateStatus::New, added.pin)),
        Err(error) if error.is_cancelled() => Err(error.into()),
        Err(error) => Ok(UpdateResult::new(
            name,
            UpdateStatus::Failed,
            error.to_string(),
        )),
    }
}

/// path-string path-string -> results, fetch missing namespaces only.
/// Present namespaces report their ref without fetching (branch-
/// qualified refs carry the pins; second runs work offline); the
/// manifest is read, never written (E-14).
pub fn state_fetch(
    vault_root: &Path,
    manifest_path: &Path,
) -> Result<Vec<UpdateResult>, StateError> {
    // D-036: a fetch of N packages says so, and each one says whether it
    // was fetched or already present -- the difference is exactly what an
    // operator (or an AI reading the feed) needs to know.
    with_op(
        "fetch",
        &as_text(manifest_path),
        "every package the manifest declares is fetched or found",
        None,
        &[],
        || -> Result<Vec<UpdateResult>, StateError> {
            if !vault_root.is_dir() {
                step(
                    "fetch",
                    "vault-init",
                    "the vault does not exist yet, so it is created empty",
                    None,
                    &[]);
                vault_init(vault_root, &RunOptions::default())?;
            }
            let present = match vault_list(vault_root) {
                Ok(present) => present,
                Err(_) => Vec::new(),
            };
            step(
                "fetch",
                "vault-list",
                "packages already in the vault are not fetched again",
             None, &[]);
            let mut results = Vec::new();
            for entry in manifest_read(manifest_path)? {
                if present.iter().any(|name| name == &entry.name) {
                    skip("fetch", &entry.name, "it is already in the vault");
                    results.push(resolve_present(&entry.name));
                } else {
                    step(
                        "fetch",
                        &entry.name,
                        "it is not in the vault, so it is fetched",
                        None,
                        &[]);
                    results.push(fetch_new(vault_root, &entry.name, &entry.url)?);
                }
            }
            Ok(results)
        },
    ).map_err(Into::into)
}

/// A counting semaphore, used to bound in-flight fetches.
struct Semaphore {
    permits: Mutex<usize>,
    available: Condvar,
}

impl Semaphore {
    fn new(permits: usize) -> Self {
        Self {
            permits: Mutex::new(permits),
            available: Condvar::new(),
        }
    }

    fn acquire(&self) -> SemaphoreGuard<'_> {
        let mut permits = self.permits.lock().unwrap();
        while *permits == 0 {
            permits = self.available.wait(permits).unwrap();
        }
        *permits -= 1;
        SemaphoreGuard { semaphore: self }
    }
}

struct SemaphoreGuard<'a> {
    semaphore: &'a Semaphore,
}

impl Drop for SemaphoreGuard<'_> {
    fn drop(&mut self) {
        *self.semaphore.permits.lock().unwrap() += 1;
        self.semaphore.available.notify_one();
    }
}

/// E-16c: the vault write path stays SERIALIZED through a process-wide
/// gate admitting one vault-add at a time, with the existing try-only
/// writer lock inside vault-add as the backstop rather than the mechanism.
static FETCH_VAULT_GATE: Mutex<()> = Mutex::new(());

/// E-16c: the same fetch, concurrent. One thread per missing package,
/// at most `limit` in flight; each thread waits only on its own fetch,
/// and one failure never stops the others. Recorded after reading
/// vault.rkt and vault-lock: one shared bare repo plus try-only locks
/// means threads bound in-flight work and isolate failures; they do not
/// speed the vault itself. Results come back in manifest order, never
/// in finish order, so the summary is deterministic.
pub fn state_fetch_parallel(
    vault_root: &Path,
    manifest_path: &Path,
    limit: usize,
) -> Result<Vec<UpdateResult>, StateError> {
    assert!(limit > 0, "the in-flight fetch limit must be positive");
    with_op(
        "fetch",
        &as_text(manifest_path),
        &format!("every missing package is fetched, at most {limit} at once"),
        None,
        &[],
        || -> Result<Vec<UpdateResult>, StateError> {
            if !vault_root.is_dir() {
                vault_init(vault_root, &RunOptions::default())?;
            }
            let present = match vault_list(vault_root) {
                Ok(present) => present,
                Err(_) => Vec::new(),
            };
            let missing: Vec<ManifestEntry> = manifest_read(manifest_path)?
                .into_iter()
                .filter(|entry| !present.iter().any(|name| name == &entry.name))
                .collect();
            for entry in &missing {
                skip(
                    "fetch",
                    &entry.name,
                    "parallel fetch defers the per-package reason to its thread",
                );
            }

            let semaphore = Semaphore::new(limit);
            let slots: Mutex<Vec<Option<Result<UpdateResult, StateError>>>> =
                Mutex::new((0..missing.len()).map(|_| None).collect());

            std::thread::scope(|scope| {
                for (index, entry) in missing.iter().enumerate() {
                    let semaphore = &semaphore;
                    let slots = &slots;
                    scope.spawn(move || {
                        let _permit = semaphore.acquire();
                        // The gate serializes the vault writes; the
                        // in-flight bound above is what stays parallel.
                        let _gate = FETCH_VAULT_GATE.lock().unwrap();
                        let result = fetch_new(vault_root, &entry.name, &entry.url);
                        slots.lock().unwrap()[index] = Some(result);
                    });
                }
            });

            // Each join waits only on its own thread: no polling, no
            // timers, and a failure in one slot never touches another.
            let mut fetched = Vec::with_capacity(missing.len());
            for slot in slots.into_inner().unwrap() {
                match slot.expect("fetch thread did not record a result") {
                    Ok(result) => fetched.push(result),
                    Err(error) => return Err(error),
                }
            }

            // Manifest order, never finish order, so the summary is
            // deterministic no matter which thread won the race.
            let done: HashMap<String, UpdateResult> = missing
                .iter()
                .map(|entry| entry.name.clone())
                .zip(fetched)
                .collect();
            let mut ordered = Vec::new();
            for entry in manifest_read(manifest_path)? {
                if present.iter().any(|name| name == &entry.name) {
                    ordered.push(resolve_present(&entry.name));
                } else {
                    ordered.push(
                        done.get(&entry.name)
                            .cloned()
                            .expect("a missing package has a fetch result"),
                    );
                }
            }
            Ok(ordered)
        },
    ).map_err(Into::into)
}
