//! doctor-report.rs -- the health-check document for `state doctor`:
//! what was checked, what its state is, the path it looked at, and what
//! a reader should do about it. READ-ONLY, and that is the whole point
//! (plan/FEATURE-doctor.org, plan/new-components/state-doctor.org):
//!
//! THIS MODULE WRITES NOTHING. It opens no output file, creates no
//! directory, takes no lock, spawns no git, and changes nothing in
//! the store, the profile or the vault. It does not even open a
//! narration run: begin-run/end-run belong to the caller, so the
//! only thing this module can produce is narration on the feed the
//! caller already opened. A repair is a different verb, and a gated
//! one.
//!
//! What it reads is the state that goes stale on its own: the profile
//! link and its generations, the store's incomplete markers, the
//! lockfile, the vault manifest, the lock record beside the vault, and
//! the vault refs the lockfile names. Every finding names the path it
//! came from, so a reader can go and look at the same thing doctor
//! looked at.
//!
//! The report is DATA (DoctorFinding, below) rendered by one printer,
//! so the CLI, the MCP tool and the skill read the same document
//! (D-057: one report file per verb family). This module prints
//! nothing through its result; the narration printer's display-result
//! does.
//!
//! Two decisions the design left open, taken here and named:
//!   - FEATURE-doctor.org asks "FAIL or WARN?". It is answered by the
//!     FAILING_KINDS table: each kind carries its level as data, so the
//!     exit-code decision stays with the caller and this module never
//!     has to know what an exit code means. A kind missing from that
//!     table is a bug and raises kind 'internal rather than defaulting.
//!   - The lockfile and the manifest have no home in the tree (every
//!     other command takes them as operands) and doctor takes zero
//!     operands, so their default leaves under the state root are named
//!     HERE, once, and every finding repeats the path it used. A wrong
//!     home is visible in the report, never silent.
//!
//! Areas used, all below entry/ and so legal by the one-way law:
//! errors (the refusal type), narration (the one operation path),
//! machine (scope roots, the lockfile reader), store (the marker probe
//! and the manifest), install (generations and the live link), git (the
//! namespace naming). The vault default is taken from the documents
//! module rather than derived a second time.

use std::env;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// The finding

/// The rule a finding says was broken. Every variant is a key of
/// FAILING_KINDS, which carries its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FindingKind {
    ProfileAbsent,
    ProfileLinkMissing,
    ProfileLinkBroken,
    ProfileGenerationMissing,
    StoreMarkerStuck,
    LockfileUnreadable,
    ManifestUnreadable,
    VaultAbsent,
    VaultCloneMissing,
    LockfileAbsent,
    ManifestAbsent,
    ManifestNamespaceAbsent,
    VaultLockLeftBehind,
}

impl FindingKind {
    /// The symbol name the document uses for this kind.
    pub fn as_str(self) -> &'static str {
        match self {
            FindingKind::ProfileAbsent => "profile-absent",
            FindingKind::ProfileLinkMissing => "profile-link-missing",
            FindingKind::ProfileLinkBroken => "profile-link-broken",
            FindingKind::ProfileGenerationMissing => "profile-generation-missing",
            FindingKind::StoreMarkerStuck => "store-marker-stuck",
            FindingKind::LockfileUnreadable => "lockfile-unreadable",
            FindingKind::ManifestUnreadable => "manifest-unreadable",
            FindingKind::VaultAbsent => "vault-absent",
            FindingKind::VaultCloneMissing => "vault-clone-missing",
            FindingKind::LockfileAbsent => "lockfile-absent",
            FindingKind::ManifestAbsent => "manifest-absent",
            FindingKind::ManifestNamespaceAbsent => "manifest-namespace-absent",
            FindingKind::VaultLockLeftBehind => "vault-lock-left-behind",
        }
    }
}

/// How serious a finding is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Fail,
    Warn,
}

/// What one check found. Four fields, in the order
/// plan/FEATURE-doctor.org fixes for the JSON document: what was
/// checked, the rule it broke, the path it looked at, and what a reader
/// should do.
///
/// - `name`: the check that looked, e.g. "profile-link"
/// - `kind`: the rule broken, a key of FAILING_KINDS
/// - `path`: the path this finding is about, never empty
/// - `detail`: what a reader should do about it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoctorFinding {
    pub name: String,
    pub kind: FindingKind,
    pub path: String,
    pub detail: String,
}

/// kind -> FAIL or WARN. The FEATURE's open question, answered as
/// data so no caller re-decides it per command. A kind that is not here
/// is a bug, not a default.
pub const FAILING_KINDS: &[(FindingKind, Level)] = &[
    (FindingKind::ProfileAbsent, Level::Fail),
    (FindingKind::ProfileLinkMissing, Level::Fail),
    (FindingKind::ProfileLinkBroken, Level::Fail),
    (FindingKind::ProfileGenerationMissing, Level::Fail),
    (FindingKind::StoreMarkerStuck, Level::Fail),
    (FindingKind::LockfileUnreadable, Level::Fail),
    (FindingKind::ManifestUnreadable, Level::Fail),
    (FindingKind::VaultAbsent, Level::Fail),
    (FindingKind::VaultCloneMissing, Level::Fail),
    (FindingKind::LockfileAbsent, Level::Warn),
    (FindingKind::ManifestAbsent, Level::Warn),
    (FindingKind::ManifestNamespaceAbsent, Level::Warn),
    (FindingKind::VaultLockLeftBehind, Level::Warn),
];

/// The level of a finding kind, or a panic naming the gap.
pub fn finding_level(kind: FindingKind) -> Level {
    match FAILING_KINDS.iter().find(|(k, _)| *k == kind) {
        Some((_, level)) => *level,
        None => {
            let error = StateError::new("internal", "finding-level", "finding kind has no declared level")
                .with_fields(vec![("kind".to_string(), kind.as_str().to_string())])
                .with_hint("every kind a check raises is listed in FAILING_KINDS before it is raised");
            panic!("{} (hint: {})", error, error.hint.as_deref().unwrap_or(""));
        }
    }
}

/// How many findings are at FAIL level. The caller turns that into the
/// exit code; a report never exits by itself.
pub fn doctor_fail_count(findings: &[DoctorFinding]) -> usize {
    findings
        .iter()
        .filter(|finding| finding_level(finding.kind) == Level::Fail)
        .count()
}

// ---------------------------------------------------------------------------
// The refusal type

/// The error a refusal carries: a kind, the operation that refused, a
/// message, optional named fields and an optional hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateError {
    pub kind: &'static str,
    pub context: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
}

impl StateError {
    pub fn new(kind: &'static str, context: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            context,
            message: message.into(),
            fields: Vec::new(),
            hint: None,
        }
    }

    pub fn with_fields(mut self, fields: Vec<(String, String)>) -> Self {
        self.fields = fields;
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StateError {}

// ---------------------------------------------------------------------------
// Shared helpers

/// The one constructor for a finding, so no check can invent a field
/// order or skip a path of its own.
pub fn found(name: &str, path: &Path, detail: &str, kind: FindingKind) -> DoctorFinding {
    DoctorFinding {
        name: name.to_string(),
        kind,
        path: dir_text(path),
        detail: detail.to_string(),
    }
}

/// The text form of a path, used everywhere a report names one.
pub fn dir_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The scope whose roots are being resolved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    User,
    System,
}

/// The three roots a scope has: data, config and cache.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    pub data: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
}

/// The roots of a scope, following the XDG layout for the user scope.
pub fn scope_roots(scope: Scope) -> Roots {
    match scope {
        Scope::User => Roots {
            data: env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home_dir().join(".local/share"))
                .join("runpm"),
            config: env::var_os("XDG_CONFIG_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home_dir().join(".config"))
                .join("runpm"),
            cache: env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home_dir().join(".cache"))
                .join("runpm"),
        },
        Scope::System => Roots {
            data: PathBuf::from("/var/lib/runpm"),
            config: PathBuf::from("/etc/runpm"),
            cache: PathBuf::from("/var/cache/runpm"),
        },
    }
}

/// The data root of a set of roots.
pub fn roots_data(roots: Roots) -> PathBuf {
    roots.data
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The state root every default path below hangs off. It is the seam the
/// apply and documents code already use, so doctor names the same place
/// they do rather than adding a third convention.
pub fn default_state_root() -> PathBuf {
    roots_data(scope_roots(Scope::User)).join("state")
}

/// The default vault root, taken from the same documents convention.
pub fn default_vault_dir() -> PathBuf {
    roots_data(scope_roots(Scope::User)).join("vault")
}

/// The immediate subdirectory names of `dir`, sorted, or an empty list
/// when `dir` is not there. Callers check for the directory first;
/// absence is an answer here, not an error.
pub fn subdirectories(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

/// The sibling of `file` named `name`. The rule the vault lock follows,
/// named once here so doctor finds the lock beside a vault by the same
/// arithmetic its writer used.
pub fn sibling_named(file: &Path, name: &str) -> PathBuf {
    match file.parent() {
        Some(base) if !base.as_os_str().is_empty() => base.join(name),
        _ => PathBuf::from(name),
    }
}

// ---------------------------------------------------------------------------
// Narration

/// Run one narrated operation. The caller owns the run itself; this
/// helper only emits the step that introduces the operation and then
/// performs it.
pub fn with_op<T>(verb: &str, area: &str, why: &str, how: &str, operation: impl FnOnce() -> T) -> T {
    step(verb, area, why, how);
    operation()
}

/// One step of narration: a named check and what it establishes.
pub fn step(verb: &str, name: &str, what: &str, how: &str) {
    eprintln!("{verb}: {name}: {what} ({how})");
}

/// One informational line of narration.
pub fn note(verb: &str, text: &str) {
    eprintln!("{verb}: {text}");
}

// ---------------------------------------------------------------------------
// Profile state

/// One generation listed under a profile root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileGeneration {
    pub path: PathBuf,
}

/// The generations listed under a profile root. A missing root reads as
/// empty rather than raising.
pub fn profile_generations(profile: &Path) -> Vec<ProfileGeneration> {
    subdirectories(profile)
        .into_iter()
        .filter(|name| name != "profile")
        .map(|name| ProfileGeneration {
            path: profile.join(name),
        })
        .collect()
}

/// The generation the profile link currently points at. Raises a
/// config error when the link is absent or dangles.
pub fn current_generation(profile: &Path) -> Result<PathBuf, StateError> {
    let link = profile.join("profile");
    let target = fs::read_link(&link).map_err(|error| {
        StateError::new(
            "config",
            "current-generation",
            format!("the profile link {} could not be read: {error}", dir_text(&link)),
        )
    })?;
    let resolved = if target.is_absolute() {
        target
    } else {
        profile.join(target)
    };
    if resolved.is_dir() {
        Ok(resolved)
    } else {
        Err(StateError::new(
            "config",
            "current-generation",
            format!(
                "the profile link points at {}, which is not there",
                dir_text(&resolved)
            ),
        ))
    }
}

// ---------------------------------------------------------------------------
// Store state

/// Whether a versioned store directory still holds the marker a killed
/// materialisation leaves behind.
pub fn store_marker_present(dir: &Path) -> bool {
    fs::symlink_metadata(dir.join(".state-incomplete")).is_ok()
}

// ---------------------------------------------------------------------------
// Lockfile

/// One pinned package: the name the lock row uses and the commit it
/// pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockEntry {
    pub name: String,
    pub commit: String,
}

/// The lockfile's entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lockfile {
    pub entries: Vec<LockEntry>,
}

/// Read the lockfile. Each non-empty, non-comment line is one pin:
/// `name commit`.
pub fn read_lockfile(path: &Path) -> Result<Lockfile, StateError> {
    let text = fs::read_to_string(path).map_err(|error| {
        StateError::new(
            "state",
            "read-lockfile",
            format!("could not read {}: {error}", dir_text(path)),
        )
    })?;
    let mut entries = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap_or("").trim_matches('"');
        let commit = fields.next().ok_or_else(|| {
            StateError::new(
                "state",
                "read-lockfile",
                format!(
                    "line {} of {} names a package but no commit",
                    index + 1,
                    dir_text(path)
                ),
            )
        })?;
        entries.push(LockEntry {
            name: name.to_string(),
            commit: commit.trim_matches('"').to_string(),
        });
    }
    Ok(Lockfile { entries })
}

/// The entries of a lockfile.
pub fn lockfile_entries(lockfile: &Lockfile) -> &[LockEntry] {
    &lockfile.entries
}

/// The package name of a lock row.
pub fn lock_entry_name(entry: &LockEntry) -> &str {
    &entry.name
}

/// The commit a lock row pins.
pub fn lock_entry_commit(entry: &LockEntry) -> &str {
    &entry.commit
}

// ---------------------------------------------------------------------------
// Manifest

/// One entry of the vault manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestEntry {
    pub name: String,
    pub namespace: String,
}

/// Read the vault manifest. Each non-empty, non-comment line is one
/// entry: `name namespace`; a line with only a name has no namespace.
pub fn manifest_read(path: &Path) -> Result<Vec<ManifestEntry>, StateError> {
    let text = fs::read_to_string(path).map_err(|error| {
        StateError::new(
            "state",
            "manifest-read",
            format!("could not read {}: {error}", dir_text(path)),
        )
    })?;
    let mut entries = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap_or("").trim_matches('"');
        let namespace = fields.next().unwrap_or("").trim_matches('"');
        entries.push(ManifestEntry {
            name: name.to_string(),
            namespace: namespace.to_string(),
        });
    }
    Ok(entries)
}

/// The package name of a manifest entry.
pub fn manifest_entry_name(entry: &ManifestEntry) -> &str {
    &entry.name
}

/// The namespace a manifest entry declares.
pub fn manifest_entry_namespace(entry: &ManifestEntry) -> &str {
    &entry.namespace
}

// ---------------------------------------------------------------------------
// Vault

/// The namespace the vault keeps for a package. The namespace naming is
/// taken on strings (D-8), one namespace per package name.
pub fn vault_namespace(package: &str) -> String {
    package.to_string()
}

/// Whether the bare repo carries `reference`. The loose ref first, then
/// packed-refs: both are plain reads, and git is never spawned, because
/// spawning would be a subprocess and this module writes nothing.
pub fn vault_holds_ref(vault: &Path, reference: &str) -> bool {
    if fs::symlink_metadata(vault.join(reference)).is_ok() {
        return true;
    }
    match fs::read_to_string(vault.join("packed-refs")) {
        Ok(text) => text
            .lines()
            .any(|line| line.trim_end().ends_with(&format!(" {reference}"))),
        Err(_) => false,
    }
}

// ---------------------------------------------------------------------------
// Checks. Each returns findings and never raises for a broken machine:
// a problem is the answer, not an exception. Each narrates, one STEP for
// the category and one INFO per finding.

/// The profile root, every generation under it, and the one link that
/// says which is live.
pub fn profile_link_findings(profile: &Path) -> Vec<DoctorFinding> {
    with_op(
        "doctor",
        "profile",
        "a profile link can go stale on its own",
        &dir_text(profile),
        || {
            if !profile.is_dir() {
                vec![found(
                    "profile-link",
                    profile,
                    "there is no profile directory here, so no generation is active for it",
                    FindingKind::ProfileAbsent,
                )]
            } else {
                let mut findings = missing_generation_findings(profile);
                findings.extend(live_link_findings(profile));
                findings
            }
        },
    )
}

/// Every generation the profile root lists must still be on disk. An
/// empty list means a profile with no generations yet, which is not a
/// problem and is not reported.
pub fn missing_generation_findings(profile: &Path) -> Vec<DoctorFinding> {
    let rows = profile_generations(profile);
    step(
        "doctor",
        "generations",
        "every generation under the profile root is on disk",
        &dir_text(profile),
    );
    rows.into_iter()
        .filter(|generation| !generation.path.is_dir())
        .map(|generation| {
            found(
                "profile-generation",
                &generation.path,
                "this generation is listed under the profile root but is not there; it was removed from under the profile",
                FindingKind::ProfileGenerationMissing,
            )
        })
        .collect()
}

/// The live link is either absent (nothing is active) or points at a
/// generation that must still exist. Both failures are findings here,
/// never refusals: a broken profile link is what doctor is for.
pub fn live_link_findings(profile: &Path) -> Vec<DoctorFinding> {
    let link = profile.join("profile");
    let is_link = fs::symlink_metadata(&link)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false);
    if !is_link {
        return vec![found(
            "profile-link",
            &link,
            "no generation is active; the profile link is absent, so nothing on PATH is on the caller's search path",
            FindingKind::ProfileLinkMissing,
        )];
    }
    match current_generation(profile) {
        Ok(generation) => {
            note(
                "doctor",
                &format!("the live generation is {}", dir_text(&generation)),
            );
            Vec::new()
        }
        Err(error) => vec![found(
            "profile-link",
            &link,
            &format!(
                "the profile link points at a generation that is not there ({error})"
            ),
            FindingKind::ProfileLinkBroken,
        )],
    }
}

/// A `.state-incomplete` left in a versioned store directory means a
/// materialisation died part-way.
pub fn store_marker_findings(state_root: &Path) -> Vec<DoctorFinding> {
    let store_dir = state_root.join("store");
    with_op(
        "doctor",
        "store",
        "a dead materialisation leaves its marker behind",
        &dir_text(&store_dir),
        || {
            if !store_dir.is_dir() {
                Vec::new()
            } else {
                step(
                    "doctor",
                    "incomplete markers",
                    "a versioned directory with no marker is a finished materialisation",
                    &dir_text(&store_dir),
                );
                stuck_marker_findings(&store_dir)
            }
        },
    )
}

/// The marker only ever lives in a versioned directory, and a versioned
/// directory name is name/slot/version-hash12 (the store's own layout),
/// so the walk is exactly three levels and never has to guess.
pub fn stuck_marker_findings(store_dir: &Path) -> Vec<DoctorFinding> {
    let mut versioned = Vec::new();
    for name in subdirectories(store_dir) {
        let name_dir = store_dir.join(name);
        for slot in subdirectories(&name_dir) {
            let slot_dir = name_dir.join(slot);
            for version in subdirectories(&slot_dir) {
                versioned.push(slot_dir.join(version));
            }
        }
    }
    let mut findings = Vec::new();
    for dir in versioned {
        if store_marker_present(&dir) {
            note(
                "doctor",
                &format!("an incomplete marker is still in {}", dir_text(&dir)),
            );
            findings.push(found(
                "store-marker",
                &dir,
                "this store directory still holds .state-incomplete, so the run that was filling it never finished; remove the directory by hand and let the next install rebuild it",
                FindingKind::StoreMarkerStuck,
            ));
        }
    }
    findings
}

/// A lockfile that does not read leaves every install state above it
/// unverifiable. ABSENT and UNREADABLE are two kinds and two levels:
/// FAILING_KINDS says a machine with no lockfile yet is a WARN (nothing
/// has been pinned), while a file that is there and does not parse is a
/// FAIL.
pub fn lockfile_findings(lockfile: &Path) -> Vec<DoctorFinding> {
    with_op(
        "doctor",
        "lockfile",
        "a lock that cannot be read is not a pin",
        &dir_text(lockfile),
        || {
            if !lockfile.is_file() {
                vec![found(
                    "lockfile",
                    lockfile,
                    "there is no lockfile here, so nothing is pinned yet; every install until one is written is unpinned",
                    FindingKind::LockfileAbsent,
                )]
            } else {
                match read_lockfile(lockfile) {
                    Err(error) => vec![found(
                        "lockfile",
                        lockfile,
                        &format!("the lockfile could not be read: {error}"),
                        FindingKind::LockfileUnreadable,
                    )],
                    Ok(lockfile_value) => {
                        note(
                            "doctor",
                            &format!(
                                "{} pin(s) in the lockfile",
                                lockfile_entries(&lockfile_value).len()
                            ),
                        );
                        Vec::new()
                    }
                }
            }
        },
    )
}

/// The manifest is the vault's inventory: does it exist, does it read,
/// does every entry name the namespace the vault is supposed to hold.
pub fn manifest_findings(manifest: &Path) -> Vec<DoctorFinding> {
    with_op(
        "doctor",
        "manifest",
        "the manifest names what the vault holds",
        &dir_text(manifest),
        || {
            if !manifest.is_file() {
                vec![found(
                    "manifest",
                    manifest,
                    "there is no vault manifest here, so nothing has been declared into the vault",
                    FindingKind::ManifestAbsent,
                )]
            } else {
                match manifest_read(manifest) {
                    Err(error) => vec![found(
                        "manifest",
                        manifest,
                        &format!("the manifest could not be read: {error}"),
                        FindingKind::ManifestUnreadable,
                    )],
                    Ok(entries) => {
                        note(
                            "doctor",
                            &format!("{} entr(ies) in the manifest", entries.len()),
                        );
                        entries
                            .iter()
                            .filter(|entry| manifest_entry_namespace(entry).is_empty())
                            .map(|entry| {
                                found(
                                    "manifest",
                                    manifest,
                                    &format!(
                                        "entry {} names no namespace, so the vault cannot answer for it",
                                        manifest_entry_name(entry)
                                    ),
                                    FindingKind::ManifestNamespaceAbsent,
                                )
                            })
                            .collect()
                    }
                }
            }
        },
    )
}

/// The lock record sits BESIDE the vault root, and its owner record
/// beside that. A record there outliving its run is the normal reading;
/// doctor resolves it no further, because taking the lock to find out
/// would write, which is the one thing forbidden here.
pub fn vault_lock_findings(vault: &Path) -> Vec<DoctorFinding> {
    let lock = sibling_named(vault, "vault.lock");
    let owner = PathBuf::from(format!("{}.owner", dir_text(&lock)));
    with_op(
        "doctor",
        "locks",
        "a lock record left beside the vault outlived its run",
        &dir_text(&lock),
        || {
            // Not a link check: the record is a plain file, so only a
            // regular file can fire this finding.
            if !lock.is_file() {
                Vec::new()
            } else {
                note(
                    "doctor",
                    &format!("a lock record is present at {}", dir_text(&lock)),
                );
                let owner_note = if owner.is_file() {
                    format!("; its owner record is {}", dir_text(&owner))
                } else {
                    String::new()
                };
                vec![found(
                    "vault-lock",
                    &lock,
                    &format!(
                        "this lock file is present, so no other state run can touch the vault until a human removes it{owner_note}"
                    ),
                    FindingKind::VaultLockLeftBehind,
                )]
            }
        },
    )
}

/// The agreement between the lockfile and the vault: every pin the lock
/// names needs a namespace ref in the vault, or that pin cannot be
/// fetched.
pub fn vault_clone_findings(vault: &Path, lockfile: &Path) -> Vec<DoctorFinding> {
    with_op(
        "doctor",
        "vault agreement",
        "a pin the vault cannot serve is not a pin",
        &dir_text(vault),
        || {
            if !vault.is_dir() {
                vec![found(
                    "vault-clone",
                    vault,
                    "there is no vault here, so nothing can be fetched and no pin can be honoured",
                    FindingKind::VaultAbsent,
                )]
            } else {
                // A lockfile that does not read is the lockfile check's
                // finding, not this one's: it is reported once, by the
                // check that owns it, and doctor keeps going.
                let entries = read_lockfile(lockfile)
                    .map(|lockfile_value| lockfile_value.entries)
                    .unwrap_or_default();
                step(
                    "doctor",
                    "namespace refs",
                    "every locked package names a ref the vault holds",
                    &dir_text(vault),
                );
                entries
                    .iter()
                    .filter(|entry| {
                        // A lock row names its package with a symbol; the
                        // namespace naming is taken on strings (D-8).
                        !vault_holds_ref(vault, &vault_namespace(lock_entry_name(entry)))
                    })
                    .map(|entry| {
                        found(
                            "vault-clone",
                            vault,
                            &format!(
                                "the lock pins {} at {} but the vault holds no ref for it",
                                lock_entry_name(entry),
                                lock_entry_commit(entry)
                            ),
                            FindingKind::VaultCloneMissing,
                        )
                    })
                    .collect()
            }
        },
    )
}

// ---------------------------------------------------------------------------
// The run

/// The optional operands of the doctor verb. Every field defaults to the
/// state-root-relative place the checks name, and a caller (a test, or a
/// CLI flag) may point one elsewhere.
#[derive(Clone, Debug, Default)]
pub struct DoctorOptions {
    pub state_root: Option<PathBuf>,
    pub profile: Option<PathBuf>,
    pub vault: Option<PathBuf>,
    pub lockfile: Option<PathBuf>,
    pub manifest: Option<PathBuf>,
}

/// The whole verb: it reads the state once, narrates every category,
/// and hands back DATA. It never prints a report, never repairs, and
/// never raises for a broken machine -- a broken machine is what it is
/// for.
pub fn doctor_findings(options: DoctorOptions) -> Vec<DoctorFinding> {
    let root = options.state_root.unwrap_or_else(default_state_root);
    let profile_dir = options.profile.unwrap_or_else(|| root.join("profile"));
    let vault_dir = options.vault.unwrap_or_else(default_vault_dir);
    let lock = options.lockfile.unwrap_or_else(|| root.join("state.lock"));
    let manifest = options.manifest.unwrap_or_else(|| root.join("manifest.rktd"));
    with_op(
        "doctor",
        "health check",
        "the machine's install state is asked whether it is coherent",
        &dir_text(&root),
        || {
            let mut findings = Vec::new();
            findings.extend(profile_link_findings(&profile_dir));
            findings.extend(store_marker_findings(&root));
            findings.extend(lockfile_findings(&lock));
            findings.extend(manifest_findings(&manifest));
            findings.extend(vault_lock_findings(&vault_dir));
            findings.extend(vault_clone_findings(&vault_dir, &lock));
            for finding in &findings {
                note(
                    "doctor",
                    &format!(
                        "{}: {} at {} -- {}",
                        finding.name,
                        finding.kind.as_str(),
                        finding.path,
                        finding.detail
                    ),
                );
            }
            step(
                "doctor",
                "finding count",
                "every finding is counted, and the FAIL ones are the findings that make the install incoherent",
                &dir_text(&root),
            );
            findings
        },
    )
}

/// A JSON value, in the small std-only shape the document needs. Objects
/// keep their insertion order, because the document's key order is part
/// of its contract.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(i64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl fmt::Display for Json {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(value) => write!(f, "{value}"),
            Json::Number(value) => write!(f, "{value}"),
            Json::String(value) => write!(f, "\"{}\"", escape_json(value)),
            Json::Array(items) => {
                f.write_str("[")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str("]")
            }
            Json::Object(fields) => {
                f.write_str("{")?;
                for (index, (key, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "\"{}\":{}", escape_json(key), value)?;
                }
                f.write_str("}")
            }
        }
    }
}

fn escape_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The optional operands of the JSON document.
#[derive(Clone, Debug)]
pub struct DoctorDocumentOptions<'a> {
    pub format: &'a str,
    pub operands: &'a [String],
}

impl<'a> Default for DoctorDocumentOptions<'a> {
    fn default() -> Self {
        Self {
            format: "json",
            operands: &[],
        }
    }
}

/// The `--format json` document. The key order is the one
/// plan/FEATURE-doctor.org fixes: name, format, operands, findings,
/// count, clean. Each finding is {name, kind, path, detail} in that
/// order; its level is read from FAILING_KINDS rather than duplicated
/// into the record, so a kind's level is stated once in this file.
pub fn doctor_document(findings: &[DoctorFinding], options: DoctorDocumentOptions<'_>) -> Json {
    let finding_documents = findings
        .iter()
        .map(|finding| {
            Json::Object(vec![
                ("name".to_string(), Json::String(finding.name.clone())),
                (
                    "kind".to_string(),
                    Json::String(finding.kind.as_str().to_string()),
                ),
                ("path".to_string(), Json::String(finding.path.clone())),
                ("detail".to_string(), Json::String(finding.detail.clone())),
            ])
        })
        .collect();
    Json::Object(vec![
        ("name".to_string(), Json::String("doctor".to_string())),
        (
            "format".to_string(),
            Json::String(options.format.to_string()),
        ),
        (
            "operands".to_string(),
            Json::Array(
                options
                    .operands
                    .iter()
                    .cloned()
                    .map(Json::String)
                    .collect(),
            ),
        ),
        ("findings".to_string(), Json::Array(finding_documents)),
        ("count".to_string(), Json::Number(findings.len() as i64)),
        ("clean".to_string(), Json::Bool(findings.is_empty())),
    ])
}

/// The text the ONE printer shows. Nothing here prints; display-result
/// does, so doctor reaches the screen the way every other command does
/// (V-3).
pub fn doctor_report_text(findings: &[DoctorFinding]) -> Vec<String> {
    let mut lines: Vec<String> = findings
        .iter()
        .map(|finding| {
            format!(
                "{}: {} -- {}\n  at: {}",
                finding.name,
                finding.kind.as_str(),
                finding.detail,
                finding.path
            )
        })
        .collect();
    lines.push(format!(
        "{} finding(s), {} at FAIL level; nothing was changed",
        findings.len(),
        doctor_fail_count(findings)
    ));
    lines
}
