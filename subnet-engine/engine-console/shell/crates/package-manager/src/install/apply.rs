//! apply.rs -- the journaled plan interpreter (ENGINE.org
//! backends/apply, E-11).
//!
//! No special cases: every action in the plan (fetch through
//! set-current, in lowering order) runs through the given performer,
//! bracketed by journal start/end records under the plan's input
//! hash. A step whose recorded end hash still matches is skipped, so
//! a killed run resumes exactly where it stopped; anything else
//! re-runs. Cancellation raises `Status::Cancelled` between steps,
//! never mid-step. One writer lock (E-12c, G-02): a writer `(id, note)`
//! takes closure-lock's try-only lock on the install root first,
//! failing fast naming the holder; try-only never blocks, so it is
//! safe even in-process (P-04). `state_apply` takes the SAME lock, and
//! takes it before the first thing that changes the machine, so the
//! lock covers the whole closure rather than one package. Readers
//! (journal queries) never lock; jobs keep queue-time concerns.
//! A manifest plus a manifest entry upsert the declaration on success
//! only: apply is the only manifest writer (E-14).
//!
//! D-041: every phase here that can block says so FIRST through
//! narration's `wait_for` -- the specs scan, the lock read, resolve
//! and derive, the staging clear, the writer lock, each journalled
//! step's read/start/perform/end, each action, the manifest read and
//! write, and the collection. The reasons are per ACTION KIND, so a
//! park names what was unfinished ("readers must not see the new
//! version until the flip is atomic") and not just an index. There is
//! no off-switch.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::errors::error_type::{raise_state_error, ErrorKind, StateError};
use crate::git::vault::{vault_init, vault_namespace};
use crate::install::closure_lock::call_with_closure_lock;
use crate::install::local_perform::perform_action;
use crate::machine::directories::{roots_data, scope_roots, Scope};
use crate::narration::narration::{skip, step, wait_for, with_op};
use crate::queue::journal::{
    journal_file, journal_record_end, journal_record_start, journal_step_done,
};
use crate::spec::plan::{
    list_to_plan, lower_package_plan, package_plan_input_hash, package_plan_name,
    package_plan_slot, package_plan_store_dir, plan_actions, plan_to_text, Action, PackagePlan,
    Plan,
};
use crate::spec::run_file::spec_file_name;
use crate::spec::spec::{source_commit, source_url, spec_name, spec_source, spec_version, Spec};
use crate::spec::spec_read::read_spec_file;
use crate::spec::version::version_to_string;
use crate::store::local_source_pin::pin_local_sources;
use crate::store::lockfile::{
    lock_entry_commit, lock_entry_name, lock_entry_version, lockfile_entries, read_lockfile,
    LockEntry,
};
use crate::store::manifest::{
    manifest_read, manifest_upsert, manifest_write, Manifest, ManifestEntry,
};
use crate::spec::plan::{check_spec_conflicts, derive_plans};
use crate::store::query::verify_source;

/// A cancellation event. The Racket side accepts any synchronizable
/// event; the nearest std-only equivalent is a shared flag polled
/// between steps, or a machine cancel source when one is handed in.
#[derive(Clone)]
pub struct Cancel(CancelInner);

#[derive(Clone)]
enum CancelInner {
    Flag(Arc<AtomicBool>),
    Event(crate::machine::cancel::CancelEvent),
}

impl Default for Cancel {
    fn default() -> Self {
        Self(CancelInner::Flag(Arc::new(AtomicBool::new(false))))
    }
}

impl std::fmt::Debug for Cancel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cancel").finish_non_exhaustive()
    }
}

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Follow a machine cancel source instead of a private flag.
    pub fn from_event(event: &crate::machine::cancel::CancelEvent) -> Self {
        Self(CancelInner::Event(event.clone()))
    }

    pub fn cancel(&self) {
        if let CancelInner::Flag(flag) = &self.0 {
            flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn is_cancelled(&self) -> bool {
        match &self.0 {
            CancelInner::Flag(flag) => flag.load(Ordering::SeqCst),
            CancelInner::Event(event) => event.ready(),
        }
    }
}

/// The coarse outcome of one package or one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Planned,
    Applied,
    Skipped,
    Failed,
}

/// One step's row in a package result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyRow {
    pub id: String,
    pub status: Status,
    pub ms: i64,
    pub message: String,
}

/// One package's result from `state_apply` / `apply_one`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageOutcome {
    pub name: String,
    pub status: Status,
    pub rows: Vec<ApplyRow>,
}

/// Optional arguments of `apply_plan`.
#[derive(Clone, Copy)]
pub struct ApplyPlanOptions<'a> {
    pub state: &'a Path,
    pub package: &'a str,
    pub slot: &'a str,
    pub cancel: Option<&'a Cancel>,
    pub writer: Option<(&'a str, &'a str)>,
    pub manifest: Option<&'a Path>,
    pub manifest_entry: Option<&'a ManifestEntry>,
}

/// Optional arguments of `state_apply`.
#[derive(Clone, Copy, Default)]
pub struct StateApplyOptions<'a> {
    pub state: Option<&'a Path>,
    pub manifest: Option<&'a Path>,
    pub prefix: Option<&'a Path>,
    pub vault: Option<&'a Path>,
    pub lock: Option<&'a Path>,
    pub dry_run: bool,
    pub cancel: Option<&'a Cancel>,
}

/// action -> string, stable kind label for journal step names. Index
/// plus kind names the step; plans lower deterministically, so the
/// name is stable across the runs that resume each other.
fn action_kind(a: &Action) -> Result<&'static str, StateError> {
    Ok(match a {
        Action::Fetch(_) => "fetch",
        Action::Extract(_) => "extract",
        Action::RunStep(_) => "run-step",
        Action::InstallFile(_) => "install-file",
        Action::WriteFile(_) => "write-file",
        Action::Symlink(_) => "symlink",
        Action::RemovePath(_) => "remove-path",
        Action::Export(_) => "export",
        Action::Check(_) => "check",
        Action::MarkIncomplete(_) => "mark-incomplete",
        Action::ClearIncomplete(_) => "clear-incomplete",
        Action::SetCurrent(_) => "set-current",
        _ => {
            return Err(raise_state_error!(
                ErrorKind::Internal,
                "apply-plan",
                "not an action",
                vec![("value".to_string(), format!("{a:?}"))],
                None,
            ))
        }
    })
}

/// action -> string, why THIS kind must finish before the next action
/// starts. One line per kind the lowerer emits, so a WAIT record names
/// the reason and not just an index: a park on the current flip says
/// "readers must not see the new version" instead of "step-5".
fn action_why(a: &Action) -> &'static str {
    match a {
        Action::Export(_) => "nothing can be built until the pin is exported into staging",
        Action::Extract(_) => "nothing can be built from a commit that is not on disk yet",
        Action::Fetch(_) => "the pin must be in the mirror before anything can read it",
        Action::MarkIncomplete(_) => {
            "a crash after this point must leave the store marked incomplete"
        }
        Action::RunStep(_) => "the files this step makes do not exist until it exits zero",
        Action::InstallFile(_) => "the file is not under the prefix until the copy lands",
        Action::WriteFile(_) => "the file is not under the prefix until the atomic write lands",
        Action::Symlink(_) => "no reader can resolve the link until it exists",
        Action::RemovePath(_) => "a later action must not see a path this one removes",
        Action::Check(_) => "the package is not proven good until this check exits zero",
        Action::ClearIncomplete(_) => {
            "the store must not read complete while this marker still stands"
        }
        Action::SetCurrent(_) => {
            "readers must not see the new version until the flip is atomic"
        }
        _ => "the plan requires this action to finish before the next one starts",
    }
}

/// plan, input hash, performer -> (), one journaled pass over the plan,
/// under the writer lock when a writer names one.
pub fn apply_plan(
    p: &Plan,
    input_hash: &str,
    performer: &mut dyn FnMut(&Action) -> Result<(), StateError>,
    options: ApplyPlanOptions<'_>,
) -> Result<(), StateError> {
    let ApplyPlanOptions {
        state,
        package,
        slot,
        cancel,
        writer,
        manifest,
        manifest_entry,
    } = options;

    let mut run = || -> Result<(), StateError> {
        let actions = plan_actions(p);
        // G-07: a landed step is not re-verified and not re-applied, and
        // the SKIP says WHERE the landed record is, not only that it
        // landed. A reader who asks "why was this not performed" gets the
        // input hash AND the journal entry it was read from, so the skip
        // is checkable rather than merely asserted.
        let journal_entry = journal_file(&as_dir(state), package, slot)?
            .to_string_lossy()
            .into_owned();
        // D-036: the whole apply is one narrated operation, and EVERY
        // action is narrated -- including the ones the journal says are
        // already done, which is the skip reason a resumed run must show.
        let inputs = actions
            .iter()
            .map(|a| action_kind(a).map(ToOwned::to_owned))
            .collect::<Result<Vec<String>, StateError>>()?;
        with_op(
            "apply",
            format!("{} action(s)", actions.len()),
            "the plan's actions must all reach their recorded end state",
            Some(format!("input hash {input_hash}").as_str()),
            &inputs,
            || {
                for (i, a) in actions.iter().enumerate() {
                    let step_id = format!("step-{i}-{}", action_kind(a)?);
                    if let Some(cancel) = cancel {
                        if cancel.is_cancelled() {
                            return Err(raise_state_error!(
                                ErrorKind::Cancelled,
                                "apply-plan",
                                "cancelled between steps",
                                vec![("step".to_string(), step_id.clone())],
                                None,
                            ));
                        }
                    }
                    // D-041: each of the four phases around one action says
                    // itself BEFORE it blocks. The journal read decides
                    // skip-vs-run, the start record must be durable before the
                    // performer runs, the performer is the only phase that
                    // spawns, and the end record is what the NEXT run reads.
                    let done = wait_for(
                        "apply",
                        &step_id,
                        "the journal must say whether this step ran under this hash",
                        Some(format!("read journal {package}/{slot}").as_str()),
                        &[],
                        || journal_step_done(&as_dir(state), package, slot, &step_id, input_hash),
                    )?;
                    if done {
                        skip(
                            "apply",
                            &step_id,
                            &format!(
                                "input hash {input_hash} already landed in {journal_entry} as {step_id}"
                            ),
                        );
                    } else {
                        step(
                            "apply",
                            &step_id,
                            "the journal has no end record for this input hash",
                            Some(format!("input hash {input_hash}").as_str()),
                         &[]);
                        wait_for(
                            "apply",
                            &step_id,
                            "the start record must be on disk before the step runs",
                            Some(format!("journal start {step_id}").as_str()),
                            &[],
                            || journal_record_start(&as_dir(state), package, slot, &step_id, input_hash),
                        )?;
                        wait_for(
                            "apply",
                            &step_id,
                            "this step cannot be journalled done until the performer finishes",
                            Some(format!("perform {}", action_kind(a)?).as_str()),
                            &[],
                            || performer(a),
                        )?;
                        wait_for(
                            "apply",
                            &step_id,
                            "the end record is the only proof the next run reads",
                            Some(format!("journal end {step_id}").as_str()),
                            &[],
                            || journal_record_end(&as_dir(state), package, slot, &step_id, input_hash),
                        )?;
                    }
                }
                if let (Some(manifest), Some(entry)) = (manifest, manifest_entry) {
                    step(
                        "apply",
                        "manifest",
                        "the plan declared a manifest entry to write",
                        None,
                     &[]);
                    let existing = wait_for(
                        "apply",
                        "manifest-read",
                        "the upsert needs the entries already on disk",
                        Some(format!("read {}", manifest.display()).as_str()),
                        &[],
                        || manifest_read(manifest),
                    )?;
                    wait_for(
                        "apply",
                        "manifest-write",
                        "the declared entry is not recorded until the upsert lands",
                        Some(format!("write {}", manifest.display()).as_str()),
                        &[],
                        || {
                            let updated = manifest_upsert(existing.clone(), entry.clone());
                            manifest_write(manifest, &updated)
                        },
                    )?;
                }
                Ok(())
            },
        )
        .map_err(Into::into)
    };

    let result = if let Some((id, note)) = writer {
        // G-02: one apply holds one install root's closure for the whole
        // pass, taken before the first step and released after the last,
        // so a second apply on the same root cannot interleave anywhere
        // inside it. The lock is try-only, so the refusal is immediate
        // and names the holder; D-041 is why the attempt below says
        // itself before it is made.
        wait_for(
            "apply",
            "closure-lock",
            "only one apply may touch one install root, so the lock comes before any step",
            Some(format!(
                "lock the closure at {} as {id}",
                state.display()
            ).as_str()),
            &[],
            || call_with_closure_lock(state, id, note, run, None)
                .map_err(crate::errors::error_type::ExnFailState::from)?,
        )
        .map_err(Into::into)
    } else {
        run()
    };
    result?;

    // D-041 GC. Every spawned child leaves resources behind, and Rust
    // reclaims them when their owners are dropped. This is still narrated:
    // a park inside a collection is indistinguishable from a park in a
    // spawn, and the e2e fd census reads what is left over.
    wait_for(
        "apply",
        "gc",
        "the resources each spawned child left behind are reclaimed here",
        Some("collect-garbage after the pass"),
        &[],
        || Ok::<(), crate::narration::narration::OpError>(()),
    );

    Ok(())
}

// ---------------------------------------------------------------------------
// Derive on the spot (D-040): specs dir plus lock through scan,
// resolve, lower and apply_plan. No plan file is stored or read, so no
// stale plan can ever be applied.

/// -> path, the state root state commands use when none is given
pub fn default_state_dir() -> PathBuf {
    roots_data(scope_roots(Scope::User)).join("state")
}

/// path -> sorted spec files, no network
fn spec_files(dir: &Path) -> Result<Vec<PathBuf>, StateError> {
    let mut files = Vec::new();
    let entries = fs::read_dir(dir)
        .map_err(|e| io_failure("scan-specs", format!("list {}", dir.display()), e))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| io_failure("scan-specs", format!("list {}", dir.display()), e))?;
        let path = entry.path();
        if path.is_file() {
            if let Some(name) = path.file_name() {
                if spec_file_name(Path::new(name)) {
                    files.push(path);
                }
            }
        }
    }
    files.sort();
    Ok(files)
}

/// specs dir, vault -> specs. Scan reads every spec, refuses
/// collisions with both names, and preflights each source against the
/// vault (pin still resolves there). Read-only except the vault
/// presence it ensures, which fetch would do anyway; dry runs pass
/// `preflight = false` and change nothing at all.
pub fn scan_specs(
    specs_dir: &Path,
    vault_root: &Path,
    preflight: bool,
) -> Result<Vec<Spec>, StateError> {
    // Check the declaration directory BEFORE narrating the scan. Without
    // this, a path that does not exist escaped as a raw directory-list
    // error from deep inside the listing: not a refusal, no rule named,
    // and on the MCP surface it became an internal error that blamed the
    // server for the caller's typo.
    let specs_path = as_dir(specs_dir);
    if !specs_dir.is_dir() {
        return Err(raise_state_error!(
            ErrorKind::Config,
            "scan-specs",
            "specs directory not found",
            vec![("specs".to_string(), specs_path)],
            Some("point the command at a directory of .rktd spec files"),
        ));
    }

    with_op(
        "scan",
        specs_path.clone(),
        "every declaration is valid and every source resolves",
        None,
        &[specs_path],
        || -> Result<Vec<Spec>, StateError> {
            // D-041: the dir listing and every spec read are filesystem
            // waits, and the preflight below spawns git per package. Both
            // say so before they block.
            let specs = wait_for(
                "scan",
                "scan-specs",
                "no package can be derived until every spec in the dir is read",
                Some("read each spec in the specs dir"),
                &[],
                || -> Result<Vec<Spec>, StateError> {
                    let mut specs = Vec::new();
                    for file in spec_files(specs_dir)? {
                        let read_spec: Spec = read_spec_file(&file)?.try_into()?;
                        let mut pinned = pin_local_sources(vec![read_spec]);
                        let s = pinned.into_iter().next().ok_or_else(|| {
                            raise_state_error!(
                                ErrorKind::Internal,
                                "scan-specs",
                                "pin-local-sources returned no spec",
                                vec![("spec".to_string(), file.to_string_lossy().into_owned())],
                                None,
                            )
                        })?;
                        step(
                            "scan",
                            &format!(
                                "{} {}",
                                spec_name(&s),
                                spec_version(&s).to_string()
                            ),
                            "the spec parsed and passed every field check",
                            Some(as_dir(&file).as_str()),
                         &[]);
                        specs.push(s);
                    }
                    Ok(specs)
                },
            )?;

            step(
                "scan",
                "conflicts",
                "no two packages may claim one destination",
                None,
             &[]);
            let conflict_specs: Vec<crate::spec::plan_conflicts::Spec> =
                specs.iter().map(Into::into).collect();
            check_spec_conflicts(&conflict_specs)?;

            if preflight {
                for s in &specs {
                    let name = spec_name(s).to_string();
                    let src = spec_source(s);
                    let url = source_url(src);
                    let pin = source_commit(src).unwrap_or("");
                    wait_for(
                        "scan",
                        "vault-preflight",
                        "the pin must already resolve in the vault or the export below cannot work",
                        Some(format!("verify {name} at {pin}").as_str()),
                        &[],
                        || verify_source_unless_local(vault_root, &name, &url, pin),
                    )?;
                }
            }
            Ok(specs)
        },
    )
    .map_err(Into::into)
}

/// specs, lock path -> (), lock pins hold for every spec
fn check_lock(specs: &[Spec], lock_path: &Path) -> Result<(), StateError> {
    let table = wait_for(
        "apply",
        "lock-read",
        "a declaration can only be compared to a lockfile that has been read",
        Some(format!("read {}", lock_path.display()).as_str()),
        &[],
        || -> Result<HashMap<String, LockEntry>, StateError> {
            let lockfile = read_lockfile(lock_path)?;
            let mut table = HashMap::new();
            for e in lockfile_entries(&lockfile) {
                table.insert(lock_entry_name(&e).to_string(), e.clone());
            }
            Ok(table)
        },
    )?;

    for s in specs {
        let name = spec_name(s);
        if let Some(hit) = table.get(name) {
            let want_ver = lock_entry_version(hit).to_string();
            let want_pin = lock_entry_commit(hit);
            let got_ver = spec_version(s).to_string();
            let got_pin = source_commit(spec_source(s));
            if !(want_ver == got_ver && got_pin == Some(want_pin)) {
                return Err(raise_state_error!(
                    ErrorKind::Config,
                    "state-apply",
                    "declaration drifted from lock",
                    vec![
                        ("package".to_string(), name.to_string()),
                        ("lock".to_string(), format!("{want_ver} {want_pin}")),
                        ("spec".to_string(), format!("{got_ver} {}", got_pin.unwrap_or(""))),
                    ],
                    Some("update the lock or the spec so they agree"),
                ));
            }
        }
    }
    Ok(())
}

/// specs -> package plans, resolve then derive
fn resolve_and_derive(specs: &[Spec]) -> Result<Vec<PackagePlan>, StateError> {
    wait_for(
        "apply",
        "resolve-derive",
        "nothing can be applied until every package has a lowered plan in resolve order",
        Some(format!("derive {} package(s)", specs.len()).as_str()),
        &[],
        || -> Result<Vec<PackagePlan>, StateError> {
            let plans = derive_plans(specs, &Vec::new(), &Vec::new())?;
            Ok(plans.into_iter().map(Into::into).collect())
        },
    )
    .map_err(Into::into)
}

/// path -> string, scratch dir for one package. Created only when
/// missing, never cleared: the fetch action clones into an empty dir
/// and updates an existing mirror, so deleting here would break both
/// the clone decision and resume.
fn fresh_work_dir(state: &Path, name: &str) -> Result<String, StateError> {
    let d = state.join("work").join(name);
    if !d.is_dir() {
        wait_for(
            "apply",
            "work-dir",
            "the staging dir must exist before an action writes or clones into it",
            Some(format!("create {}", d.display()).as_str()),
            &[],
            || {
                fs::create_dir_all(&d).map_err(|e| {
                    io_failure("apply", format!("create {}", d.display()), e)
                })
            },
        )?;
    }
    Ok(as_dir(d))
}

/// specs dir -> (name, plan text), the whole plan rendered.
/// No vault touch, no dirs, no manifest: a dry run changes nothing.
pub fn state_apply_dry(
    specs_dir: &Path,
    lock: Option<&Path>,
) -> Result<Vec<(String, String)>, StateError> {
    let specs = scan_specs(specs_dir, Path::new(""), false)?;
    if let Some(lock) = lock {
        check_lock(&specs, lock)?;
    }
    let pps = resolve_and_derive(&specs)?;
    let temp = as_dir(std::env::temp_dir());
    let mut rows = Vec::with_capacity(pps.len());
    for pp in &pps {
        let actions = lower_package_plan(pp, "dry-run-no-url", &temp, &temp, &temp)?;
        rows.push((
            package_plan_name(pp).to_string(),
            plan_to_text(&list_to_plan(actions)),
        ));
    }
    Ok(rows)
}

/// specs dir -> results. Derive on the spot and apply for real, one
/// package at a time in resolve order, fail closed at the first
/// failure. G-02: the closure lock is taken BEFORE the first thing
/// this run changes and released after the last, so a second apply on
/// the same install root is refused at once, naming the holder,
/// instead of interleaving anywhere inside the first one. A dry run
/// takes no lock and makes no directories: it changes nothing, so
/// there is nothing for another apply to interleave with.
pub fn state_apply(
    specs_dir: &Path,
    options: StateApplyOptions<'_>,
) -> Result<Vec<PackageOutcome>, StateError> {
    let default_state = default_state_dir();
    let state_dir = options
        .state
        .map(as_dir)
        .unwrap_or_else(|| as_dir(&default_state));
    let manifest_path = options
        .manifest
        .map(as_dir)
        .unwrap_or_else(|| as_dir(Path::new(&state_dir).join("manifest.rktd")));
    let prefix_dir = options
        .prefix
        .map(as_dir)
        .unwrap_or_else(|| as_dir(Path::new(&state_dir).join("prefix")));
    let vault_git = options
        .vault
        .map(as_dir)
        .unwrap_or_else(|| as_dir(default_state.join("vault").join("vault.git")));

    with_op(
        "apply",
        as_dir(specs_dir),
        if options.dry_run {
            "the plan is shown and nothing changes"
        } else {
            "every package installs in resolve order"
        },
        None,
        &[],
        || {
            if options.dry_run {
                dry_run_rows(specs_dir, &vault_git, options.lock)
            } else {
                // D-041: the attempt says itself before it is made.
                // The closure lock is try-only so this cannot block,
                // and "cannot block" is a claim the feed keeps.
                wait_for(
                    "apply",
                    "closure-lock",
                    "only one apply may touch one install root, so the lock comes first",
                    Some(format!("lock the closure at {state_dir} as state-apply").as_str()),
                    &[],
                    || {
                        call_with_closure_lock(
                            Path::new(&state_dir),
                            "state-apply",
                            &format!("apply {}", as_dir(specs_dir)),
                            || {
                                live_apply(
                                    specs_dir,
                                    options.lock,
                                    &state_dir,
                                    &manifest_path,
                                    &prefix_dir,
                                    &vault_git,
                                    options.cancel,
                                )
                            },
                            None,
                        )
                        .map_err(crate::errors::error_type::ExnFailState::from)?
                    },
                )
                .map_err(Into::into)
            }
        },
    )
    .map_err(Into::into)
}

/// specs dir, vault, lock -> results. The dry branch of state_apply:
/// scan the declarations, compare them to the lockfile, derive, and
/// report what each package would be. No state root, no prefix dirs,
/// no vault write and no lock -- a dry run changes nothing, so there
/// is nothing in it for another apply to interleave with (D-040).
fn dry_run_rows(
    specs_dir: &Path,
    vault: &str,
    lock: Option<&Path>,
) -> Result<Vec<PackageOutcome>, StateError> {
    let specs = scan_specs(specs_dir, Path::new(vault), false)?;
    if let Some(lock) = lock {
        step(
            "apply",
            "lock",
            "the declaration must agree with the lockfile",
            None,
         &[]);
        check_lock(&specs, lock)?;
    }
    let pps = resolve_and_derive(&specs)?;
    Ok(pps
        .iter()
        .map(|pp| PackageOutcome {
            name: package_plan_name(pp).to_string(),
            status: Status::Planned,
            rows: Vec::new(),
        })
        .collect())
}

/// specs dir, lock, state, manifest, prefix, vault, cancel -> results.
/// The whole live apply, every part of which the caller's closure lock
/// already covers (G-02): the state root, the empty vault, the specs
/// scan and its per-package preflight, the prefix dirs, the lockfile
/// comparison, the resolve, and then each package's journalled steps
/// in resolve order. This function takes no lock of its own: a second
/// acquisition would refuse against this same run.
#[allow(clippy::too_many_arguments)]
fn live_apply(
    specs_dir: &Path,
    lock: Option<&Path>,
    state: &str,
    manifest: &str,
    prefix: &str,
    vault: &str,
    cancel: Option<&Cancel>,
) -> Result<Vec<PackageOutcome>, StateError> {
    wait_for(
        "apply",
        "state-dir",
        "the state root must exist before a journal or a store dir can live under it",
        Some(format!("create {state}").as_str()),
        &[],
        || {
            fs::create_dir_all(state)
                .map_err(|e| io_failure("apply", format!("create {state}"), e))
        },
    )?;

    if !Path::new(vault).is_dir() {
        step(
            "apply",
            "vault-init",
            "the vault does not exist yet, so it is created empty",
            None,
            &[],
        );
        let vault_path = Path::new(vault);
        let vault_parent = vault_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(vault_path);
        wait_for(
            "apply",
            "vault-init",
            "the empty vault cannot exist until git has made the bare repo",
            Some(format!("vault-init {vault}").as_str()),
            &[],
            || {
                fs::create_dir_all(vault_parent).map_err(|e| {
                    io_failure(
                        "apply",
                        format!("create {}", vault_parent.display()),
                        e,
                    )
                })?;
                vault_init(Path::new(vault), &crate::git::vault::RunOptions::default())
                    .map_err(crate::errors::error_type::ExnFailState::from)
            },
        )?;
    }

    // scan_specs narrates its own dir listing, per-spec reads and
    // per-package vault preflight, so this only names the phase.
    let specs = scan_specs(specs_dir, Path::new(vault), true)?;

    wait_for(
        "apply",
        "prefix-dirs",
        "each package needs its own prefix dir before a current link can land there",
        Some(format!("create {prefix}/<package>").as_str()),
        &[],
        || {
            for s in &specs {
                let dir = Path::new(prefix).join(spec_name(s));
                fs::create_dir_all(&dir)
                    .map_err(|e| io_failure("apply", format!("create {}", dir.display()), e))?;
            }
            Ok::<(), StateError>(())
        },
    )?;

    if let Some(lock) = lock {
        step(
            "apply",
            "lock",
            "the declaration must agree with the lockfile",
            None,
         &[]);
        check_lock(&specs, lock)?;
    }

    let pps = resolve_and_derive(&specs)?;

    wait_for(
        "apply",
        "gc",
        "the resources each spawned child left behind are reclaimed here",
        Some("collect-garbage after the run"),
        &[],
        || Ok::<(), crate::narration::narration::OpError>(()),
    );

    let by_name: HashMap<&str, &Spec> =
        specs.iter().map(|s| (spec_name(s), s)).collect();
    let mut results = Vec::with_capacity(pps.len());
    for pp in &pps {
        let pkg_name = package_plan_name(pp);
        let slot = package_plan_slot(pp);
        let outcome = wait_for(
            "apply",
            &format!("apply-package {pkg_name}"),
            "one package is fully installed before the next one starts",
            Some(format!("package-plan slot {slot}").as_str()),
            &[],
            || {
                let spec = by_name.get(pkg_name).copied().ok_or_else(|| {
                    raise_state_error!(
                        ErrorKind::Internal,
                        "state-apply",
                        format!("no declaration for package {pkg_name}"),
                        vec![("package".to_string(), pkg_name.to_string())],
                        None,
                    )
                })?;
                apply_one(pp, spec, state, manifest, prefix, vault, cancel)
            },
        )?;
        results.push(outcome);
    }
    Ok(results)
}

/// spec, vault -> string, where an export reads its source from
fn export_origin(source: &crate::spec::spec::SpecSource, vault: &str) -> String {
    let url = source_url(source);
    if url.starts_with("local:") {
        url
    } else {
        vault.to_string()
    }
}

fn verify_source_unless_local(
    vault_root: &Path,
    name: &str,
    url: &str,
    pin: &str,
) -> Result<(), StateError> {
    if url.starts_with("local:") {
        Ok(())
    } else {
        verify_source(vault_root, name, url, pin)
    }
}

fn as_dir<P: AsRef<Path>>(d: P) -> String {
    d.as_ref().to_string_lossy().into_owned()
}

/// package plan, spec, state, manifest, prefix, vault, cancel -> result.
/// One package, fully installed, with per-action outcomes timed.
#[allow(clippy::too_many_arguments)]
fn apply_one(
    pp: &PackagePlan,
    spec: &Spec,
    state: &str,
    manifest: &str,
    prefix: &str,
    vault: &str,
    cancel: Option<&Cancel>,
) -> Result<PackageOutcome, StateError> {
    let name = package_plan_name(pp);
    let slot = package_plan_slot(pp);
    let src = spec_source(spec);

    // The vault already holds the pin (scan ensured it): the plan's own
    // fetch is filtered and the export tree starts empty, because one dir
    // cannot be both mirror and tree. A completed export is never
    // cleared: resume reuses its tree. Step ids below are over the
    // filtered actions, matching the journal.
    let versioned = as_dir(
        Path::new(state)
            .join("store")
            .join(package_plan_store_dir(pp)),
    );
    let linkto = as_dir(Path::new(prefix).join(name).join("current"));
    let staging = fresh_work_dir(Path::new(state), name)?;

    let actions: Vec<Action> = wait_for(
        "apply",
        "lower-plan",
        "no step id, and so no journal record, exists before the plan is lowered",
        Some(format!("lower {name}").as_str()),
        &[],
        || -> Result<Vec<Action>, StateError> {
            let url = source_url(src);
            let lowered =
                lower_package_plan(pp, &url, &staging, &versioned, &linkto)?;
            Ok(lowered
                .into_iter()
                .filter(|a| !matches!(a, Action::Fetch(_)))
                .collect())
        },
    )?;

    let export_id = actions
        .iter()
        .enumerate()
        .find_map(|(n, a)| matches!(a, Action::Export(_)).then(|| format!("step-{n}-export")));

    let input_hash = package_plan_input_hash(pp);

    // D-041: the staging clear is the one destructive thing this function
    // does, and it walks a whole exported tree. It says so first, and it
    // says WHICH package's tree it is about to remove.
    let export_done = match &export_id {
        Some(id) => journal_step_done(state, name, slot, id, &input_hash)?,
        None => false,
    };
    if export_id.is_none() || !export_done {
        if Path::new(&staging).is_dir() {
            wait_for(
                "apply",
                "clear-staging",
                "one dir cannot be both mirror and export tree, so a re-export needs an empty one",
                Some(format!("remove {staging}, keeping target dirs").as_str()),
                &[],
                || {
                    clear_staging_keeping_targets(Path::new(&staging)).map_err(|e| {
                        io_failure("apply", format!("remove {staging}"), e)
                    })
                },
            )?;
        }
        wait_for(
            "apply",
            "make-staging",
            "the export below writes into this dir and will not create it",
            Some(format!("create {staging}").as_str()),
            &[],
            || {
                fs::create_dir_all(&staging).map_err(|e| {
                    io_failure("apply", format!("create {staging}"), e)
                })
            },
        )?;
    }

    let plan = list_to_plan(actions.clone());
    let mut outcomes: HashMap<String, (Status, i64)> = HashMap::new();
    let mut current_id: Option<String> = None;
    let mut failed_id: Option<String> = None;
    let mut failed_message = String::new();

    // The performer prefix is the versioned dir, not the prefix root:
    // install dests land under versioned/, so confinement must measure
    // against it. The current link still goes under the shared prefix
    // root.
    let apply_result = {
        let commit = source_commit(src);
        let origin = export_origin(src, vault);
        let mut performer = |a: &Action| -> Result<(), StateError> {
            let id = step_id_for(&actions, a)?;
            current_id = Some(id.clone());
            let started = Instant::now();
            // D-041, per action: the reason is per KIND, so a park names
            // what was unfinished. The export, the marker, the build, the
            // copies, the check, the clear and the current flip each say
            // why they are still running before they block.
            wait_for(
                "apply",
                action_kind(a)?,
                action_why(a),
                Some(format!("{id} into {versioned}").as_str()),
                &[],
                || {
                    let local = crate::install::local_perform::Action::from(a);
                    perform_action(
                        &local,
                        Some(Path::new(&versioned)),
                        commit,
                        Some(Path::new(&origin)),
                    )
                },
            )?;
            let ms = (started.elapsed().as_secs_f64() * 1000.0).round() as i64;
            outcomes.insert(id, (Status::Applied, ms));
            Ok(())
        };

        let namespace = vault_namespace(name).map_err(|error| {
            raise_state_error!(
                ErrorKind::Internal,
                "apply-plan",
                "cannot name the vault namespace",
                vec![("cause".to_string(), error.to_string())],
            )
        })?;
        let entry = ManifestEntry {
            name: name.to_string(),
            url: source_url(src),
            namespace,
            added: current_seconds(),
            last_fetched: None,
            fsck_allow: Vec::new(),
            allow_large: false,
        };
        let result = wait_for(
            "apply",
            "apply-plan",
            "the package is not installed until every journalled step has reached its end state",
            Some(format!("{} action(s) for {name}", actions.len()).as_str()),
            &[],
            || {
                apply_plan(
                    &plan,
                    &input_hash,
                    &mut performer,
                    ApplyPlanOptions {
                        state: Path::new(state),
                        package: name,
                        slot,
                        cancel,
                        writer: None,
                        manifest: Some(Path::new(manifest)),
                        manifest_entry: Some(&entry),
                    },
                )
            },
        );
        drop(performer);
        result
    };

    if let Err(e) = apply_result {
        if let Some(id) = current_id.clone() {
            failed_id = Some(id);
            failed_message = e.to_string();
        }
        return Err(e.into());
    }

    let journal_path = journal_file(state, name, slot)?;
    let mut rows = Vec::with_capacity(actions.len());
    for (i, a) in actions.iter().enumerate() {
        let id = format!("step-{i}-{}", action_kind(a)?);
        let row = if failed_id.as_deref() == Some(id.as_str()) {
            ApplyRow {
                id,
                status: Status::Failed,
                ms: 0,
                message: failed_message.clone(),
            }
        } else if let Some((status, ms)) = outcomes.get(&id) {
            ApplyRow {
                id,
                status: *status,
                ms: *ms,
                message: "performed for real".to_string(),
            }
        } else {
            // G-07: the row says WHICH hash and WHICH journal entry, so a
            // row is enough to check the skip without re-reading the
            // journal by hand.
            ApplyRow {
                id,
                status: Status::Skipped,
                ms: 0,
                message: format!(
                    "input hash {input_hash} matches the journal entry {}",
                    journal_path.display()
                ),
            }
        };
        rows.push(row);
    }

    let status = if rows.iter().all(|r| r.status == Status::Skipped) {
        Status::Skipped
    } else {
        Status::Applied
    };
    Ok(PackageOutcome {
        name: name.to_string(),
        status,
        rows,
    })
}

/// actions, action -> string, the journal step id for one action
fn step_id_for(actions: &[Action], a: &Action) -> Result<String, StateError> {
    for (i, x) in actions.iter().enumerate() {
        if x == a {
            return Ok(format!("step-{i}-{}", action_kind(a)?));
        }
    }
    Err(raise_state_error!(
        ErrorKind::Internal,
        "state-apply",
        "action not in its own plan",
        vec![("action".to_string(), format!("{a:?}"))],
        None,
    ))
}

/// Empty the staging tree for a re-export but keep every `target*`
/// directory: the build cache inside it is worth far more than the
/// source copy it sits beside, and a wiped target means a full
/// dependency rebuild on the next apply.
fn clear_staging_keeping_targets(path: &Path) -> io::Result<()> {
    if !path.is_dir() {
        return delete_directory_files(path);
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        let target_dir = name.to_string_lossy().starts_with("target") && entry.file_type()?.is_dir();
        if !target_dir {
            delete_directory_files(&entry.path())?;
        }
    }
    Ok(())
}

fn delete_directory_files(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn io_failure(context: &'static str, what: impl std::fmt::Display, e: io::Error) -> StateError {
    raise_state_error!(
        ErrorKind::Internal,
        context,
        format!("{what}: {e}"),
        &[],
        None,
    )
}

fn current_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
