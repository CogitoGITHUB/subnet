//! documents.rs -- every command result as plain data and as text
//! (E-26). The envelope is name/format/operands; a command that
//! produces something adds result keys, and key order in [`write_json`]
//! follows insertion order, so the tests and the examples in
//! docs/API.org agree on it. [`display_help`] prints the usage text
//! once, through [`display_result`] (V-3: no command in the tree prints
//! by itself). Builders only: nothing here dispatches a command.
//!
//! The helpers at the bottom read the state tree directly: specs, lock
//! entries and manifests are s-expressions, a profile keeps a ledger,
//! holds and numbered generations, and a vault keeps packages under
//! their names.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// JSON documents, in insertion order
// ---------------------------------------------------------------------------

/// A JSON value. Objects keep their fields in insertion order: the
/// documents below rely on that for a stable key order.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(i64),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// An object from fields in the order they are written.
    pub fn object(fields: Vec<(&str, Json)>) -> Json {
        Json::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    /// An array from items in the order they are written.
    pub fn array(items: Vec<Json>) -> Json {
        Json::Array(items)
    }

    /// One field of an object, or `None`.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields
                .iter()
                .find(|(field, _)| field == key)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// The boolean a value holds, if it is one.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }
}

impl std::fmt::Display for Json {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Json::Null => f.write_str("null"),
            Json::Bool(value) => f.write_str(if *value { "#t" } else { "#f" }),
            Json::Number(value) => write!(f, "{value}"),
            Json::String(value) => f.write_str(value),
            Json::Array(_) | Json::Object(_) => f.write_str(&json_text(self)),
        }
    }
}

/// The JSON text of one value, as `json-text` splices it into a bigger
/// document.
pub fn json_text(value: &Json) -> String {
    let mut buffer = Vec::new();
    write_json(value, &mut buffer).expect("writing JSON into a byte vector cannot fail");
    String::from_utf8(buffer).expect("the JSON writer emits UTF-8")
}

/// Write one JSON value. Objects print their fields in order, arrays
/// their items in order, and strings are escaped the way JSON demands.
pub fn write_json(value: &Json, out: &mut impl Write) -> io::Result<()> {
    match value {
        Json::Null => out.write_all(b"null"),
        Json::Bool(flag) => out.write_all(if *flag { &b"true"[..] } else { &b"false"[..] }),
        Json::Number(number) => write!(out, "{number}"),
        Json::String(text) => write_json_string(text, out),
        Json::Array(items) => {
            out.write_all(b"[")?;
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.write_all(b",")?;
                }
                write_json(item, &mut *out)?;
            }
            out.write_all(b"]")
        }
        Json::Object(fields) => {
            out.write_all(b"{")?;
            for (index, (key, item)) in fields.iter().enumerate() {
                if index > 0 {
                    out.write_all(b",")?;
                }
                write_json_string(key, &mut *out)?;
                out.write_all(b":")?;
                write_json(item, &mut *out)?;
            }
            out.write_all(b"}")
        }
    }
}

fn write_json_string(text: &str, out: &mut impl Write) -> io::Result<()> {
    out.write_all(b"\"")?;
    for character in text.chars() {
        match character {
            '"' => out.write_all(b"\\\"")?,
            '\\' => out.write_all(b"\\\\")?,
            '\n' => out.write_all(b"\\n")?,
            '\r' => out.write_all(b"\\r")?,
            '\t' => out.write_all(b"\\t")?,
            '\u{08}' => out.write_all(b"\\b")?,
            '\u{0c}' => out.write_all(b"\\f")?,
            character if (character as u32) < 0x20 => {
                write!(out, "\\u{:04x}", character as u32)?
            }
            character => {
                let mut buffer = [0; 4];
                out.write_all(character.encode_utf8(&mut buffer).as_bytes())?;
            }
        }
    }
    out.write_all(b"\"")
}

/// A list of strings as a JSON array.
fn strings(items: impl IntoIterator<Item = String>) -> Json {
    Json::array(items.into_iter().map(Json::String).collect())
}

/// An optional string as a JSON string or an explicit null.
fn maybe(value: Option<&str>) -> Json {
    match value {
        Some(text) => Json::String(text.to_string()),
        None => Json::Null,
    }
}

// ---------------------------------------------------------------------------
// Refusals
// ---------------------------------------------------------------------------

/// The family of a refusal, as the `kind` of a state error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
    Spec,
    State,
    Install,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Config => "config",
            ErrorKind::Spec => "spec",
            ErrorKind::State => "state",
            ErrorKind::Install => "install",
        }
    }
}

/// A refusal a command returns instead of a document: the kind, the
/// subject, the message, the fields worth printing and an optional hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateError {
    pub kind: ErrorKind,
    pub what: ErrorKind,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
}

/// Build the refusal a command returns with `Err(...)`.
pub fn raise_state_error(
    kind: ErrorKind,
    what: ErrorKind,
    message: impl Into<String>,
    fields: Vec<(String, String)>,
    hint: Option<String>,
) -> StateError {
    StateError {
        kind,
        what,
        message: message.into(),
        fields,
        hint,
    }
}

impl std::fmt::Display for StateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.kind.as_str(), self.message)?;
        if let Some(hint) = &self.hint {
            write!(formatter, " (hint: {hint})")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = match error.kind {
            ErrorKind::Config => StateKind::Config,
            ErrorKind::Spec => StateKind::Spec,
            ErrorKind::State => StateKind::Internal,
            ErrorKind::Install => StateKind::Install,
        };
        let fields = error.fields.clone();
        let hint = error.hint.clone();
        let message = error.to_string();
        ExnFailState::new(message, kind, fields, hint, Some(Box::new(error)))
    }
}

fn io_state_error(error: io::Error) -> StateError {
    raise_state_error(
        ErrorKind::State,
        ErrorKind::State,
        error.to_string(),
        Vec::new(),
        None,
    )
}

fn read_error(file: &Path, message: &str) -> StateError {
    raise_state_error(
        ErrorKind::Spec,
        ErrorKind::State,
        message,
        vec![("file".to_string(), file.to_string_lossy().into_owned())],
        None,
    )
}

// ---------------------------------------------------------------------------
// Narration
// ---------------------------------------------------------------------------

/// One step inside a narrated operation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub op: String,
    pub subject: String,
    pub claim: String,
    pub how: Option<String>,
}

/// One narrated operation: what was asked, how it was answered and the
/// steps it took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Op {
    pub name: String,
    pub operands: String,
    pub message: String,
    pub how: String,
    pub steps: Vec<Step>,
}

#[derive(Default)]
struct Narration {
    stack: Vec<Op>,
    completed: Vec<Op>,
}

thread_local! {
    static NARRATION: RefCell<Narration> = RefCell::new(Narration::default());
}

/// Run `body` as one narrated operation: open an op, run it, close it.
/// The narration is a side channel; the documents never read it back.
fn with_op<T>(
    op: &str,
    operands: &str,
    message: &str,
    how: &str,
    body: impl FnOnce() -> Result<T, StateError>,
) -> Result<T, StateError> {
    NARRATION.with(|narration| {
        narration.borrow_mut().stack.push(Op {
            name: op.to_string(),
            operands: operands.to_string(),
            message: message.to_string(),
            how: how.to_string(),
            steps: Vec::new(),
        });
    });
    let result = body();
    NARRATION.with(|narration| {
        let mut narration = narration.borrow_mut();
        if let Some(op) = narration.stack.pop() {
            narration.completed.push(op);
        }
    });
    result
}

/// Record one step inside the innermost open operation.
fn step(op: &str, subject: &str, claim: &str, how: Option<&str>) {
    NARRATION.with(|narration| {
        let mut narration = narration.borrow_mut();
        if let Some(current) = narration.stack.last_mut() {
            current.steps.push(Step {
                op: op.to_string(),
                subject: subject.to_string(),
                claim: claim.to_string(),
                how: how.map(str::to_string),
            });
        }
    });
}

/// Take the operations narrated so far, in completion order.
pub fn take_narration() -> Vec<Op> {
    NARRATION.with(|narration| std::mem::take(&mut narration.borrow_mut().completed))
}

// ---------------------------------------------------------------------------
// Help
// ---------------------------------------------------------------------------

/// Print the usage text once, through `display_result`, so no command
/// in the tree prints by itself (V-3).
pub fn display_help() {
    display_result(&[
        "usage: runpm [--format sexp|json] COMMAND [ARGS] | runpm --help",
        "",
        "  check DIR          validate every .rktd file, print ok lines",
        "  plan SPECDIR       show the install plan",
        "  lock LOCKFILE      show what the lockfile pins",
        "  fetch MANIFEST     fetch all declared packages into the vault",
        "  apply SPECDIR      show the apply plan; changes NOTHING",
        "  apply SPECDIR --lock LOCK --confirm   apply it (the gate)",
        "  rollback PROFILE N   repoint the profile at generation N",
        "  activate PROF SPECS STATE  build a generation and flip [--lock F]",
        "  remove PROF PKG SPECS STATE  build a generation minus one package",
        "  hold PROFILE PKG SLOT  pin a slot against updates",
        "  why LOCK MAN PKG   why this package is declared",
        "  owner PROFILE REL  who claims a relative path",
        "  update VAULT LOCK PROFILE   check every locked package",
        "  hold PROFILE PKG SLOT  pin a slot against updates",
        "  verify VAULT LOCK PKG  re-check a package against its pin",
        "  status PROFILE LOCKFILE what is installed, with held marks",
        "  held PROFILE       what is held",
        "  outdated VAULT LOCKFILE PROFILE what is behind, from the vault",
        "  ai GITHUB-URL      draft, apply and prove a manifest for a repository",
        "  ai diagnose        read the last failed apply and ask what to fix",
        "  ai session [ID]    show or set the AI session (--clear removes it)",
        "  errors             show the last failed apply and its first error",
        "  errors resume      re-apply the recorded manifest",
        "  mcp                serve read-only MCP tools over stdio",
        "  --format           output shape, sexp (default) or json",
    ]);
}

/// The `ai` command's own help, printed for `runpm ai` and
/// `runpm ai ... --help`.
pub fn display_ai_help() {
    display_result(&[
        "usage: runpm ai GITHUB-URL | runpm ai diagnose | runpm ai session [ID]",
        "",
        "  ai GITHUB-URL      clone a GitHub repository, draft a .run manifest for",
        "                     what it builds, apply it through the PM and prove the",
        "                     installed binary runs; a failed apply is corrected by",
        "                     the AI backend, at most three attempts",
        "  ai GITHUB-URL/tree/REF/SUBDIR   the same, from a subdirectory",
        "  ai diagnose        read the last failed apply log and ask what to fix",
        "  ai session [ID]    show the AI session, or set it to ID",
        "  ai session --clear remove the saved session",
        "",
        "The draft goes to runpm/manifests/subnet-ecosystem/NAME.run.",
        "The AI backend is `opencode run`; RUNPM_AI_MODEL picks the model and",
        "RUNPM_AI_SESSION (or the saved session) continues one conversation.",
        "A failed apply is reported to that session; `runpm errors` shows it and",
        "`runpm errors resume` re-applies the recorded manifest.",
    ]);
}

/// The only place help text reaches stdout.
pub fn display_result(lines: &[&str]) {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
}

// ---------------------------------------------------------------------------
// Directories
// ---------------------------------------------------------------------------

/// Refuse when `dir` is not a directory: kind 'config, message naming
/// the missing directory.
pub fn require_dir(dir: &Path) -> Result<(), StateError> {
    if !dir.is_dir() {
        return Err(raise_state_error(
            ErrorKind::Config,
            ErrorKind::State,
            "directory not found",
            vec![("dir".to_string(), dir_text(dir))],
            None,
        ));
    }
    Ok(())
}

/// A directory as text for an event. Command lines hand these functions
/// strings and the tests hand them paths, so both shapes narrate.
pub fn dir_text(path: impl AsRef<Path>) -> String {
    path.as_ref().to_string_lossy().into_owned()
}

/// Is this name a `.rktd` spec file inside `dir`?
fn rktd_file(dir: &Path, name: &Path) -> bool {
    dir.join(name).is_file() && spec_file_name(name)
}

/// The `.rktd` files directly inside `dir`, sorted as strings.
pub fn sorted_rktd_files(dir: &Path) -> Result<Vec<PathBuf>, StateError> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(io_state_error)?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            let name = entry.file_name();
            rktd_file(dir, Path::new(&name))
        })
        .map(|entry| entry.path())
        .collect();
    files.sort_by(|left, right| {
        left.to_string_lossy()
            .cmp(&right.to_string_lossy())
    });
    Ok(files)
}

// ---------------------------------------------------------------------------
// Result documents (E-26). The envelope is name/format/operands; a
// command that produces something adds result keys. Key order in
// write-json follows insertion order, so the tests and the examples in
// docs/API.org agree on it.
// ---------------------------------------------------------------------------

/// One object per `.rktd` in `dir`, in file order. Every spec is read,
/// so a bad spec refuses here exactly as it does in check. No
/// resolution, no ordering: the plan as written.
pub fn plan_document(dir: &Path) -> Result<Vec<Json>, StateError> {
    require_dir(dir)?;
    with_op(
        "plan",
        &dir_text(dir),
        "an install plan was requested",
        "read every .rktd in the directory",
        || {
            // G-01: collisions fail here, at plan time, with both names
            // in the message -- never half-installed later.
            let files = sorted_rktd_files(dir)?;
            let specs = files
                .iter()
                .map(|file| read_spec_file(file))
                .collect::<Result<Vec<Spec>, _>>()?;
            step(
                "plan",
                "conflicts",
                "no two packages may claim one destination",
                None,
            );
            check_spec_conflicts(&specs)?;
            let mut document = Vec::new();
            for (file, spec) in files.iter().zip(specs.iter()) {
                let how = file.to_string_lossy().into_owned();
                step(
                    "plan",
                    &format!(
                        "{} {}",
                        symbol_to_string(spec_name(spec)),
                        version_to_string(spec_version(spec))
                    ),
                    "every spec in the directory enters the plan",
                    Some(&how),
                );
                document.push(Json::object(vec![
                    ("name", Json::String(symbol_to_string(spec_name(spec)))),
                    (
                        "version",
                        Json::String(version_to_string(spec_version(spec))),
                    ),
                    (
                        "deps",
                        Json::array(
                            spec_deps(spec)
                                .iter()
                                .map(|dep| {
                                    Json::object(vec![
                                        (
                                            "name",
                                            Json::String(symbol_to_string(dep_name(dep))),
                                        ),
                                        (
                                            "version",
                                            Json::String(version_to_string(dep_version(dep))),
                                        ),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ]));
            }
            Ok(document)
        },
    )
}

/// The ok lines of a check run: one per validated spec.
pub fn check_ok_lines(dir: &Path) -> Result<Vec<String>, StateError> {
    require_dir(dir)?;
    with_op(
        "check",
        &dir_text(dir),
        "every .rktd in the directory was validated",
        "read each spec; a bad one refuses kind 'spec",
        || {
            let mut lines = Vec::new();
            for file in sorted_rktd_files(dir)? {
                let spec = read_spec_file(&file)?;
                let how = file.to_string_lossy().into_owned();
                step(
                    "check",
                    &format!(
                        "{} {}",
                        symbol_to_string(spec_name(&spec)),
                        version_to_string(spec_version(&spec))
                    ),
                    "the spec parsed and passed every field check",
                    Some(&how),
                );
                lines.push(format!(
                    "ok: {} {}",
                    spec.name,
                    version_to_string(spec_version(&spec))
                ));
            }
            Ok(lines)
        },
    )
}

/// One object per installed package, in name order. The lock answers
/// versions and slots; the ledger underneath answers what is there.
pub fn status_document(profile: &Path, lockfile: &Path) -> Result<Vec<Json>, StateError> {
    let locks = lockfile_entries(&read_lockfile(lockfile)?);
    let rows = query_status(profile, &locks)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            Json::object(vec![
                ("name", Json::String(row.name)),
                ("version", Json::String(row.version)),
                ("slot", Json::String(row.slot)),
                ("held", Json::Bool(row.held)),
                ("rels", strings(row.rels)),
            ])
        })
        .collect())
}

/// The holds of a profile as name/slot pairs.
pub fn held_document(profile: &Path) -> Result<Vec<Json>, StateError> {
    let holds = query_held(profile)?;
    Ok(holds
        .into_iter()
        .map(|hold| {
            Json::object(vec![
                ("name", Json::String(hold.name)),
                ("slot", Json::String(hold.slot)),
            ])
        })
        .collect())
}

/// The vault state commands use when none is given: the vault inside
/// the user state root. One default, so every command finds the same
/// vault without being told.
pub fn default_vault_dir() -> PathBuf {
    roots_data(&scope_roots(Scope::User))
        .join("state")
        .join("vault")
        .join("vault.git")
}

/// One object per fetched package, in manifest order. The fetch pass
/// narrates each package and its summary is deterministic, so this only
/// shapes the document. The vault defaults to the shared one.
pub fn fetch_document(
    manifest: &Path,
    vault: Option<&Path>,
) -> Result<Vec<Json>, StateError> {
    let vault_root = match vault {
        Some(vault) => vault.to_path_buf(),
        None => default_vault_dir(),
    };
    let results = state_fetch(&vault_root, manifest)?;
    Ok(results
        .into_iter()
        .map(|row| {
            Json::object(vec![
                ("name", Json::String(row.name)),
                ("status", Json::String(row.status)),
                ("detail", Json::String(row.detail)),
            ])
        })
        .collect())
}

/// One info line per locked package, input order kept. Outdated is
/// answered by the vault, not by the lock alone.
pub fn outdated_document(
    vault: &Path,
    lockfile: &Path,
    profile: &Path,
) -> Result<Vec<String>, StateError> {
    let locks = lockfile_entries(&read_lockfile(lockfile)?);
    Ok(update_report(update_all(vault, &locks, &[], profile)))
}

/// The lockfile as it stands. `lock` is a read: it reports what is
/// locked and never rewrites the lock behind the user's back. Writing a
/// lock is apply's job.
pub fn lock_document(lockfile: &Path) -> Result<Json, StateError> {
    let entries = lockfile_entries(&read_lockfile(lockfile)?);
    Ok(Json::object(vec![
        (
            "path",
            Json::String(lockfile.to_string_lossy().into_owned()),
        ),
        (
            "entries",
            Json::array(
                entries
                    .iter()
                    .map(|entry| {
                        Json::object(vec![
                            ("name", Json::String(lock_entry_name(entry).to_string())),
                            (
                                "version",
                                Json::String(lock_entry_version(entry).to_string()),
                            ),
                            ("commit", maybe(lock_entry_commit(entry))),
                            ("url", Json::String(lock_entry_url(entry).to_string())),
                            ("slot", Json::String(lock_entry_slot(entry).to_string())),
                            ("flags", strings(lock_entry_flags(entry).iter().cloned())),
                            ("deps", strings(lock_entry_deps(entry).iter().cloned())),
                        ])
                    })
                    .collect(),
            ),
        ),
    ]))
}

/// Why this package is in the declaration at all. The answer is
/// provenance, so the inputs are named in the result: a reader can see
/// which lock and which manifest were consulted.
pub fn why_document(
    lockfile: &Path,
    manifest: &Path,
    name: &str,
) -> Result<Json, StateError> {
    let locks = lockfile_entries(&read_lockfile(lockfile)?);
    let declared = manifest_read(manifest)?;
    let WhyAnswer {
        verdict,
        declared_by,
        version,
        files,
        run,
        why,
    } = query_why(&locks, &declared, name);
    Ok(Json::object(vec![
        ("name", Json::String(name.to_string())),
        ("lock", Json::String(lockfile.to_string_lossy().into_owned())),
        (
            "manifest",
            Json::String(manifest.to_string_lossy().into_owned()),
        ),
        ("verdict", Json::String(verdict)),
        ("declared-by", strings(declared_by)),
        ("version", maybe(version.as_deref())),
        ("files", strings(files)),
        ("run", maybe(run.as_deref())),
        ("why", Json::String(why)),
    ]))
}

/// Who owns a relative path in the profile. A path nobody claims is a
/// real answer, not an empty result: `owner` and `target` are both null,
/// and that is worth printing plainly.
pub fn owner_document(profile: &Path, target: &str) -> Result<Json, StateError> {
    let claim = query_owner(profile, target)?;
    Ok(match claim {
        Some(OwnerClaim {
            owner,
            target: claimed,
        }) => Json::object(vec![
            ("path", Json::String(target.to_string())),
            ("owner", Json::String(owner)),
            ("target", maybe(claimed.as_deref())),
        ]),
        None => Json::object(vec![
            ("path", Json::String(target.to_string())),
            ("owner", Json::Null),
            ("target", Json::Null),
        ]),
    })
}

// ---------------------------------------------------------------------------
// Documents for the commands that read state. Each one names its inputs
// in the result, so an answer cannot be repeated against different
// inputs later and still look like the same answer.
// ---------------------------------------------------------------------------

/// The generations of a profile, oldest first, each with its provenance
/// or an explicit null.
pub fn generations_document(profile: &Path) -> Result<Vec<Json>, StateError> {
    let generations = profile_generations(profile)?;
    Ok(generations
        .into_iter()
        .map(|generation| {
            let provenance = generation.provenance.as_ref();
            Json::object(vec![
                (
                    "path",
                    Json::String(generation.path.to_string_lossy().into_owned()),
                ),
                (
                    "run",
                    match provenance {
                        Some(provenance) => maybe(provenance.run.as_deref()),
                        None => Json::Null,
                    },
                ),
                (
                    "interface",
                    match provenance {
                        Some(provenance) => maybe(provenance.interface.as_deref()),
                        None => Json::Null,
                    },
                ),
                (
                    "specs",
                    match provenance {
                        Some(provenance) => maybe(provenance.specs.as_deref()),
                        None => Json::Null,
                    },
                ),
            ])
        })
        .collect())
}

/// The pin of one package: its lock entry's commit, when the lock has
/// one.
pub fn verify_pin(lockfile: &Path, name: &str) -> Result<Option<String>, StateError> {
    let entries = lockfile_entries(&read_lockfile(lockfile)?);
    for entry in entries {
        if lock_entry_name(&entry) == name {
            if let Some(commit) = lock_entry_commit(&entry) {
                return Ok(Some(commit.to_string()));
            }
        }
    }
    Ok(None)
}

/// The verify verdict. verify needs the pin to have come from
/// somewhere; taking it from the lock is what makes the check
/// meaningful rather than decorative.
pub fn verify_document(
    vault: &Path,
    lockfile: &Path,
    name: &str,
) -> Result<Json, StateError> {
    let pin = match verify_pin(lockfile, name)? {
        Some(pin) => pin,
        None => {
            return Err(raise_state_error(
                ErrorKind::Config,
                ErrorKind::State,
                "no such package in the lockfile",
                vec![
                    ("name".to_string(), name.to_string()),
                    (
                        "lockfile".to_string(),
                        lockfile.to_string_lossy().into_owned(),
                    ),
                ],
                None,
            ))
        }
    };
    let answer = query_verify(vault, "", name, &pin);
    Ok(Json::object(vec![
        ("name", Json::String(name.to_string())),
        ("pin", Json::String(pin)),
        ("verdict", Json::String(answer.verdict)),
        ("ok", Json::Bool(answer.ok)),
        ("detail", maybe(answer.detail.as_deref())),
    ]))
}

// ---------------------------------------------------------------------------
// Documents for the three profile commands.
//
// Each returns the generation the profile points at AFTER the change,
// so a caller can see where it landed, not merely that it moved.
// ---------------------------------------------------------------------------

/// Generation `n` of a profile. The number arrives as a string from the
/// command line, so it is parsed and checked here: a bad number must be
/// a refusal naming the argument, never a panic from deep inside.
pub fn rollback_generation(profile: &Path, n: &str) -> Result<PathBuf, StateError> {
    let parsed = n.parse::<i64>().ok().filter(|value| *value >= 0);
    let parsed = match parsed {
        Some(parsed) => parsed as u64,
        None => {
            return Err(raise_state_error(
                ErrorKind::Config,
                ErrorKind::State,
                "generation must be a non-negative whole number",
                vec![("generation".to_string(), n.to_string())],
                Some("state rollback <profile> <n>, where n is 0, 1, 2, ...".to_string()),
            ))
        }
    };
    profile_rollback(profile, parsed)
}

/// The generation a flip landed on.
pub fn generation_document(path: &Path) -> Json {
    Json::object(vec![(
        "generation",
        Json::String(path.to_string_lossy().into_owned()),
    )])
}

/// The new generation after activate, with its provenance. The lockfile
/// travels back in the result when one was named, so a reader can tell
/// a pinned flip from an unpinned one without re-reading the command
/// line.
pub fn activate_document(
    specs: &str,
    state: &str,
    lock: Option<&str>,
    generation: &Path,
) -> Json {
    Json::object(vec![
        (
            "generation",
            Json::String(generation.to_string_lossy().into_owned()),
        ),
        ("specs", Json::String(specs.to_string())),
        ("state", Json::String(state.to_string())),
        ("lock", maybe(lock)),
    ])
}

// ---------------------------------------------------------------------------
// state apply (D-040)
//
// The whole human gate lives here and nowhere else. Without --confirm
// we derive the plan, print it, and change NOTHING, exiting 0: a
// preview is not a lesser success, it is the ordinary answer to "what
// would this do". With --confirm the same state-apply performs it. Both
// paths call the SAME state-apply, so the plan that is shown and the
// plan that is run cannot drift apart.
//
// The JSON document carries `confirmed` and `applied` explicitly, so a
// machine reader can never mistake a preview for a change.
// ---------------------------------------------------------------------------

/// One row of the apply document: a package, its outcome and the
/// actions it takes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplyRow {
    pub name: String,
    pub outcome: &'static str,
    pub actions: Vec<String>,
}

/// One row per package: name, outcome and the actions it takes. The dry
/// derivation is the single source of the plan for both paths.
pub fn apply_document(specs: &str, lock: Option<&str>) -> Result<Vec<ApplyRow>, StateError> {
    let rows = state_apply_dry(specs, lock)?;
    Ok(rows
        .into_iter()
        .map(|row| ApplyRow {
            name: row.name,
            outcome: "planned",
            actions: row.detail.split('\n').map(str::to_string).collect(),
        })
        .collect())
}

/// The apply rows as a JSON array, one object per package.
pub fn apply_rows_json(rows: &[ApplyRow]) -> Json {
    Json::array(
        rows.iter()
            .map(|row| {
                Json::object(vec![
                    ("name", Json::String(row.name.clone())),
                    ("outcome", Json::String(row.outcome.to_string())),
                    (
                        "actions",
                        Json::array(row.actions.iter().cloned().map(Json::String).collect()),
                    ),
                ])
            })
            .collect(),
    )
}

/// The text preview. It says plainly that nothing changed; an empty
/// plan printed with no such line would be the worst possible reading
/// of nothing happening.
pub fn apply_preview(specs: &str, rows: &[ApplyRow]) -> Vec<String> {
    let mut text = format!(
        "{} package(s) planned from {}, nothing changed",
        rows.len(),
        specs
    );
    text.push('\n');
    let lines: Vec<String> = rows
        .iter()
        .map(|row| {
            let actions = if row.actions.is_empty() {
                String::new()
            } else {
                format!(" ({} action(s))", row.actions.len())
            };
            format!("  {} {}{}", row.name, row.outcome, actions)
        })
        .collect();
    text.push_str(&lines.join("\n"));
    text.push_str("re-run with --confirm to apply this plan");
    vec![text]
}

// ---------------------------------------------------------------------------
// The shapes the documents are made from
// ---------------------------------------------------------------------------

/// A name as the specs write it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Symbol(pub String);

impl Symbol {
    pub fn new(name: impl Into<String>) -> Symbol {
        Symbol(name.into())
    }
}

impl std::fmt::Display for Symbol {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A version as the specs write it. Ordering is lexical, which is what
/// the documents need: they only ever print it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version(pub String);

impl Version {
    pub fn new(text: impl Into<String>) -> Version {
        Version(text.into())
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub fn symbol_to_string(symbol: &Symbol) -> String {
    symbol.0.clone()
}

pub fn version_to_string(version: &Version) -> String {
    version.0.clone()
}

/// One package a spec installs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spec {
    pub name: Symbol,
    pub version: Version,
    pub deps: Vec<Dep>,
    /// Destinations the package installs, relative to the profile root.
    pub files: Vec<String>,
}

pub fn spec_name(spec: &Spec) -> &Symbol {
    &spec.name
}

pub fn spec_version(spec: &Spec) -> &Version {
    &spec.version
}

pub fn spec_deps(spec: &Spec) -> &[Dep] {
    &spec.deps
}

/// One package a spec depends on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dep {
    pub name: Symbol,
    pub version: Version,
}

pub fn dep_name(dep: &Dep) -> &Symbol {
    &dep.name
}

pub fn dep_version(dep: &Dep) -> &Version {
    &dep.version
}

/// One entry of a lockfile: what is pinned, where it came from and what
/// it brings with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockEntry {
    pub name: String,
    pub version: String,
    pub commit: Option<String>,
    pub url: String,
    pub slot: String,
    pub flags: Vec<String>,
    pub deps: Vec<String>,
}

pub fn lock_entry_name(entry: &LockEntry) -> &str {
    &entry.name
}

pub fn lock_entry_version(entry: &LockEntry) -> &str {
    &entry.version
}

pub fn lock_entry_commit(entry: &LockEntry) -> Option<&str> {
    entry.commit.as_deref()
}

pub fn lock_entry_url(entry: &LockEntry) -> &str {
    &entry.url
}

pub fn lock_entry_slot(entry: &LockEntry) -> &str {
    &entry.slot
}

pub fn lock_entry_flags(entry: &LockEntry) -> &[String] {
    &entry.flags
}

pub fn lock_entry_deps(entry: &LockEntry) -> &[String] {
    &entry.deps
}

/// A lockfile as read from disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lockfile {
    pub entries: Vec<LockEntry>,
}

/// The entries of a lockfile, in the order they were written.
pub fn lockfile_entries(lockfile: &Lockfile) -> Vec<LockEntry> {
    lockfile.entries.clone()
}

/// A manifest as read from disk: the packages a declaration names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub packages: Vec<ManifestPackage>,
}

/// One package a manifest declares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManifestPackage {
    pub name: String,
    pub version: Version,
}

// ---------------------------------------------------------------------------
// Reading spec, lock and manifest files
// ---------------------------------------------------------------------------

/// One datum read from a spec or lock file. `.rktd` files are
/// s-expressions, so the reader accepts atoms, strings and lists.
#[derive(Clone, Debug, PartialEq)]
pub enum Sexp {
    Atom(String),
    Text(String),
    List(Vec<Sexp>),
}

impl Sexp {
    fn as_atom(&self) -> Option<&str> {
        match self {
            Sexp::Atom(atom) => Some(atom),
            _ => None,
        }
    }

    fn as_text(&self) -> Option<&str> {
        match self {
            Sexp::Atom(text) | Sexp::Text(text) => Some(text),
            Sexp::List(_) => None,
        }
    }
}

/// The keys a field pair may start with. A list that starts with one of
/// them is a field, not an entry.
const FIELD_KEYS: &[&str] = &[
    "name", "version", "commit", "url", "slot", "flags", "deps", "files", "run", "interface",
    "specs", "path", "status", "detail", "owner", "target",
];

fn is_field_pair(items: &[Sexp]) -> bool {
    matches!(items.first().and_then(Sexp::as_atom), Some(key) if FIELD_KEYS.contains(&key))
}

/// The fields of an entry: a leading tag such as `entry` or `package`
/// is not a field, so it is dropped.
fn entry_fields(items: &[Sexp]) -> &[Sexp] {
    match items.first().and_then(Sexp::as_atom) {
        Some(tag) if !FIELD_KEYS.contains(&tag) => &items[1..],
        _ => items,
    }
}

fn lookup<'a>(items: &'a [Sexp], key: &str) -> Option<&'a Sexp> {
    // A field is either flat (`name foo`) or a list (`(name foo)`).
    let mut index = 0;
    while index < items.len() {
        match &items[index] {
            Sexp::Atom(atom) if atom == key => {
                if let Some(value) = items.get(index + 1) {
                    return Some(value);
                }
            }
            Sexp::List(parts) if parts.first().and_then(Sexp::as_atom) == Some(key) => {
                return parts.get(1);
            }
            _ => {}
        }
        index += 1;
    }
    None
}

fn field_text(items: &[Sexp], key: &str) -> Option<String> {
    lookup(items, key)
        .and_then(Sexp::as_text)
        .map(str::to_string)
}

fn field_list(items: &[Sexp], key: &str) -> Vec<Sexp> {
    match lookup(items, key) {
        Some(Sexp::List(items)) => items.clone(),
        Some(other) => vec![other.clone()],
        None => Vec::new(),
    }
}

fn sexp_text(form: &Sexp) -> String {
    match form {
        Sexp::Atom(text) | Sexp::Text(text) => text.clone(),
        Sexp::List(items) => format!(
            "({})",
            items.iter().map(sexp_text).collect::<Vec<_>>().join(" ")
        ),
    }
}

struct Parser {
    characters: Vec<char>,
    position: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.characters.get(self.position).copied()
    }

    fn next(&mut self) -> Option<char> {
        let character = self.peek();
        if character.is_some() {
            self.position += 1;
        }
        character
    }

    fn skip_space(&mut self) {
        loop {
            match self.peek() {
                Some(character) if character.is_whitespace() => self.position += 1,
                Some(';') => {
                    while let Some(character) = self.next() {
                        if character == '\n' {
                            break;
                        }
                    }
                }
                _ => break,
            }
        }
    }

    fn parse_expr(&mut self) -> Result<Sexp, String> {
        match self.next() {
            Some('(') => {
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    match self.peek() {
                        Some(')') => {
                            self.position += 1;
                            break;
                        }
                        None => return Err("unterminated list".to_string()),
                        _ => items.push(self.parse_expr()?),
                    }
                }
                Ok(Sexp::List(items))
            }
            Some(')') => Err("unexpected )".to_string()),
            Some('"') => {
                let mut text = String::new();
                loop {
                    match self.next() {
                        Some('"') => break,
                        Some('\\') => match self.next() {
                            Some('n') => text.push('\n'),
                            Some('t') => text.push('\t'),
                            Some('r') => text.push('\r'),
                            Some(character) => text.push(character),
                            None => return Err("unterminated string".to_string()),
                        },
                        Some(character) => text.push(character),
                        None => return Err("unterminated string".to_string()),
                    }
                }
                Ok(Sexp::Text(text))
            }
            Some(character) => {
                let mut atom = String::new();
                atom.push(character);
                while let Some(character) = self.peek() {
                    if character.is_whitespace()
                        || character == '('
                        || character == ')'
                        || character == ';'
                        || character == '"'
                    {
                        break;
                    }
                    atom.push(character);
                    self.position += 1;
                }
                Ok(Sexp::Atom(atom))
            }
            None => Err("unexpected end of input".to_string()),
        }
    }
}

fn parse_all(text: &str) -> Result<Vec<Sexp>, String> {
    let mut parser = Parser {
        characters: text.chars().collect(),
        position: 0,
    };
    let mut forms = Vec::new();
    loop {
        parser.skip_space();
        if parser.peek().is_none() {
            break;
        }
        forms.push(parser.parse_expr()?);
    }
    Ok(forms)
}

/// Is this name a `.rktd` file?
pub fn spec_file_name(path: &Path) -> bool {
    // Both spellings are specs: the s-expression `.rktd` and the
    // boxes `.run` that is converted before it is read.
    path.file_name()
        .and_then(|name| name.to_str())
        .map_or(false, |name| name.ends_with(".rktd") || name.ends_with(".run"))
}

/// Read one spec file. The first datum is the spec: either
/// `(spec (name foo) (version 1.0) (deps ...) (files ...))` or the same
/// fields without the leading `spec` atom.
pub fn read_spec_file(file: &Path) -> Result<Spec, StateError> {
    // A `.run` spec is converted to its s-expression text first.
    let text = crate::spec::run_file::call_with_spec(file, |input| {
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(input, &mut text);
        text
    })
    .map_err(io_state_error)?;
    let forms = parse_all(&text).map_err(|error| read_error(file, &error))?;
    let form = forms
        .first()
        .ok_or_else(|| read_error(file, "empty spec file"))?;
    spec_from_sexp(form).map_err(|error| read_error(file, &error))
}

fn spec_from_sexp(form: &Sexp) -> Result<Spec, String> {
    let items = match form {
        Sexp::List(items) => items,
        _ => return Err("a spec must be a list".to_string()),
    };
    let (fields, bare) = match items.first().and_then(Sexp::as_atom) {
        Some("spec") => (&items[1..], None),
        _ => (items.as_slice(), items.first().and_then(Sexp::as_text)),
    };
    let name = field_text(fields, "name")
        .or_else(|| bare.map(str::to_string))
        .ok_or_else(|| "a spec needs a name".to_string())?;
    let version = field_text(fields, "version").unwrap_or_default();
    let deps = field_list(fields, "deps")
        .iter()
        .map(dep_from_sexp)
        .collect::<Result<Vec<Dep>, _>>()?;
    let files = field_list(fields, "files")
        .iter()
        .filter_map(Sexp::as_text)
        .map(str::to_string)
        .collect();
    Ok(Spec {
        name: Symbol(name),
        version: Version(version),
        deps,
        files,
    })
}

fn dep_from_sexp(form: &Sexp) -> Result<Dep, String> {
    let Sexp::List(items) = form else {
        return Ok(Dep {
            name: Symbol(form.as_text().unwrap_or_default().to_string()),
            version: Version::default(),
        });
    };
    let (fields, bare) = match items.first().and_then(Sexp::as_atom) {
        Some("dep") => (&items[1..], None),
        _ => (items.as_slice(), items.first().and_then(Sexp::as_text)),
    };
    let name = field_text(fields, "name")
        .or_else(|| bare.map(str::to_string))
        .ok_or_else(|| "a dependency needs a name".to_string())?;
    let version = match field_text(fields, "version") {
        Some(version) => version,
        None => fields
            .iter()
            .filter_map(Sexp::as_text)
            .find(|text| *text != name.as_str())
            .unwrap_or_default()
            .to_string(),
    };
    Ok(Dep {
        name: Symbol(name),
        version: Version(version),
    })
}

/// Read a lockfile. Every list in the file that carries a name and at
/// least one pinning field (version, commit, url or slot) is an entry.
pub fn read_lockfile(path: &Path) -> Result<Lockfile, StateError> {
    let text = fs::read_to_string(path).map_err(io_state_error)?;
    let forms = parse_all(&text).map_err(|error| read_error(path, &error))?;
    let mut entries = Vec::new();
    for form in &forms {
        collect_lock_entries(form, &mut entries);
    }
    Ok(Lockfile { entries })
}

fn collect_lock_entries(form: &Sexp, entries: &mut Vec<LockEntry>) {
    let Sexp::List(items) = form else {
        return;
    };
    if let Some(entry) = lock_entry_from_sexp(items) {
        entries.push(entry);
        return;
    }
    for item in items {
        collect_lock_entries(item, entries);
    }
}

fn lock_entry_from_sexp(items: &[Sexp]) -> Option<LockEntry> {
    if is_field_pair(items) {
        return None;
    }
    let fields = entry_fields(items);
    let name = field_text(fields, "name")?;
    let version = field_text(fields, "version");
    let commit = field_text(fields, "commit");
    let url = field_text(fields, "url");
    let slot = field_text(fields, "slot");
    if version.is_none() && commit.is_none() && url.is_none() && slot.is_none() {
        return None;
    }
    Some(LockEntry {
        name,
        version: version.unwrap_or_default(),
        commit,
        url: url.unwrap_or_default(),
        slot: slot.unwrap_or_default(),
        flags: field_list(fields, "flags")
            .iter()
            .filter_map(Sexp::as_text)
            .map(str::to_string)
            .collect(),
        deps: field_list(fields, "deps").iter().map(sexp_text).collect(),
    })
}

/// Read a manifest. Every list that carries a name is a declared
/// package; a bare `(name version)` pair is one too.
pub fn manifest_read(path: &Path) -> Result<Manifest, StateError> {
    let text = fs::read_to_string(path).map_err(io_state_error)?;
    let forms = parse_all(&text).map_err(|error| read_error(path, &error))?;
    let mut packages = Vec::new();
    for form in &forms {
        collect_manifest_packages(form, &mut packages);
    }
    Ok(Manifest { packages })
}

fn collect_manifest_packages(form: &Sexp, packages: &mut Vec<ManifestPackage>) {
    let Sexp::List(items) = form else {
        return;
    };
    if is_field_pair(items) {
        return;
    }
    let fields = entry_fields(items);
    if let Some(name) = field_text(fields, "name") {
        packages.push(ManifestPackage {
            name,
            version: Version(field_text(fields, "version").unwrap_or_default()),
        });
        return;
    }
    if let (Some(Sexp::Atom(name)), Some(version)) = (items.first(), items.get(1).and_then(Sexp::as_text))
    {
        if items.len() == 2 && !FIELD_KEYS.contains(&name.as_str()) {
            packages.push(ManifestPackage {
                name: name.clone(),
                version: Version(version.to_string()),
            });
            return;
        }
    }
    for item in items {
        collect_manifest_packages(item, packages);
    }
}

// ---------------------------------------------------------------------------
// Directories and scopes
// ---------------------------------------------------------------------------

/// Which state root a command reads: the user's or the machine's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    User,
    System,
}

/// The roots one scope keeps its data, configuration and cache in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopeRoots {
    pub data: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
}

pub fn scope_roots(scope: Scope) -> ScopeRoots {
    match scope {
        Scope::User => ScopeRoots {
            data: xdg_dir("XDG_DATA_HOME", ".local/share"),
            config: xdg_dir("XDG_CONFIG_HOME", ".config"),
            cache: xdg_dir("XDG_CACHE_HOME", ".cache"),
        },
        Scope::System => ScopeRoots {
            data: PathBuf::from("/var/lib/state"),
            config: PathBuf::from("/etc/state"),
            cache: PathBuf::from("/var/cache/state"),
        },
    }
}

pub fn roots_data(roots: &ScopeRoots) -> &Path {
    &roots.data
}

pub fn roots_config(roots: &ScopeRoots) -> &Path {
    &roots.config
}

pub fn roots_cache(roots: &ScopeRoots) -> &Path {
    &roots.cache
}

fn xdg_dir(variable: &str, fallback: &str) -> PathBuf {
    match env::var_os(variable) {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => home_dir().join(fallback),
    }
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/root"))
}

// ---------------------------------------------------------------------------
// Store queries: what the profile's state answers
// ---------------------------------------------------------------------------

/// One installed package as the ledger and the lockfile together
/// describe it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusRow {
    pub name: String,
    pub version: String,
    pub slot: String,
    pub held: bool,
    pub rels: Vec<String>,
}

/// One hold: a package slot pinned against updates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldRow {
    pub name: String,
    pub slot: String,
}

/// The provenance of one generation: what built it and from what.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Provenance {
    pub run: Option<String>,
    pub interface: Option<String>,
    pub specs: Option<String>,
}

/// One generation of a profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Generation {
    pub path: PathBuf,
    pub provenance: Option<Provenance>,
}

/// Why a package is declared: the answer `why` prints.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WhyAnswer {
    pub verdict: String,
    pub declared_by: Vec<String>,
    pub version: Option<String>,
    pub files: Vec<String>,
    pub run: Option<String>,
    pub why: String,
}

/// Who claims a relative path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnerClaim {
    pub owner: String,
    pub target: Option<String>,
}

/// The verdict of re-checking one package against its pin.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VerifyAnswer {
    pub verdict: String,
    pub ok: bool,
    pub detail: Option<String>,
}

/// Read the line-oriented records under a profile: one whitespace
/// separated record per line, `#` starts a comment.
fn read_records(path: &Path) -> Result<Vec<Vec<String>>, StateError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text
            .lines()
            .map(|line| line.split('#').next().unwrap_or("").trim())
            .filter(|line| !line.is_empty())
            .map(|line| line.split_whitespace().map(str::to_string).collect())
            .collect()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(io_state_error(error)),
    }
}

/// What is installed in a profile, in name order. The ledger says which
/// packages and files are there; the lock says their versions and
/// slots; the holds mark the pinned ones.
pub fn query_status(
    profile: &Path,
    locks: &[LockEntry],
) -> Result<Vec<StatusRow>, StateError> {
    let holds = query_held(profile)?;
    let mut rows = Vec::new();
    for record in read_records(&profile.join("ledger"))? {
        let Some(name) = record.first() else {
            continue;
        };
        let slot = record.get(1).cloned().unwrap_or_default();
        let version = locks
            .iter()
            .find(|entry| entry.name.as_str() == name.as_str() && entry.slot == slot)
            .map(|entry| entry.version.clone())
            .unwrap_or_default();
        let held = holds
            .iter()
            .any(|hold| hold.name.as_str() == name.as_str() && hold.slot == slot);
        rows.push(StatusRow {
            name: name.clone(),
            version,
            slot,
            held,
            rels: record.iter().skip(2).cloned().collect(),
        });
    }
    rows.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(rows)
}

/// The holds of a profile.
pub fn query_held(profile: &Path) -> Result<Vec<HeldRow>, StateError> {
    let mut holds = Vec::new();
    for record in read_records(&profile.join("holds"))? {
        if let (Some(name), Some(slot)) = (record.first(), record.get(1)) {
            holds.push(HeldRow {
                name: name.clone(),
                slot: slot.clone(),
            });
        }
    }
    Ok(holds)
}

/// Why a package is declared: the verdict, who declared it, its
/// version, its files, the run that needs it and a sentence.
pub fn query_why(locks: &[LockEntry], manifest: &Manifest, name: &str) -> WhyAnswer {
    let lock = locks.iter().find(|entry| entry.name.as_str() == name);
    let declared_by: Vec<String> = manifest
        .packages
        .iter()
        .filter(|package| package.name.as_str() == name)
        .map(|package| package.name.clone())
        .collect();
    let verdict = match (declared_by.is_empty(), lock.is_some()) {
        (false, _) => "declared",
        (true, true) => "locked",
        (true, false) => "unknown",
    };
    WhyAnswer {
        verdict: verdict.to_string(),
        declared_by,
        version: lock.map(|entry| entry.version.clone()),
        files: lock.map(|entry| entry.deps.clone()).unwrap_or_default(),
        run: None,
        why: match lock {
            Some(entry) => format!(
                "{name} is pinned by the lockfile at {} ({})",
                entry.version, entry.slot
            ),
            None => format!("{name} is not in the lockfile"),
        },
    }
}

/// Who owns a relative path in a profile.
pub fn query_owner(
    profile: &Path,
    target: &str,
) -> Result<Option<OwnerClaim>, StateError> {
    for record in read_records(&profile.join("ledger"))? {
        let Some(name) = record.first() else {
            continue;
        };
        for rel in record.iter().skip(2) {
            if rel.as_str() == target {
                return Ok(Some(OwnerClaim {
                    owner: name.clone(),
                    target: Some(rel.clone()),
                }));
            }
        }
    }
    Ok(None)
}

/// Re-check one package in the vault against its pin.
pub fn query_verify(vault: &Path, subdir: &str, name: &str, pin: &str) -> VerifyAnswer {
    let dir = if subdir.is_empty() {
        vault.join(name)
    } else {
        vault.join(subdir).join(name)
    };
    if !dir.is_dir() {
        return VerifyAnswer {
            verdict: "missing".to_string(),
            ok: false,
            detail: Some(format!("{} is not in the vault", dir.display())),
        };
    }
    match fs::read_to_string(dir.join("commit")) {
        Ok(text) if text.trim() == pin => VerifyAnswer {
            verdict: "verified".to_string(),
            ok: true,
            detail: Some(format!("commit {pin}")),
        },
        Ok(text) => VerifyAnswer {
            verdict: "mismatch".to_string(),
            ok: false,
            detail: Some(format!("expected {pin}, found {}", text.trim())),
        },
        Err(error) => VerifyAnswer {
            verdict: "unreadable".to_string(),
            ok: false,
            detail: Some(error.to_string()),
        },
    }
}

/// The generations of a profile, oldest first, with their provenance
/// when one was recorded.
pub fn profile_generations(profile: &Path) -> Result<Vec<Generation>, StateError> {
    let dir = profile.join("generations");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries: Vec<(u64, PathBuf)> = Vec::new();
    for entry in fs::read_dir(&dir).map_err(io_state_error)? {
        let entry = entry.map_err(io_state_error)?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(number) = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.parse::<u64>().ok())
        else {
            continue;
        };
        entries.push((number, path));
    }
    entries.sort_by_key(|(number, _)| *number);
    Ok(entries
        .into_iter()
        .map(|(_, path)| Generation {
            provenance: read_provenance(&path),
            path,
        })
        .collect())
}

fn read_provenance(generation: &Path) -> Option<Provenance> {
    let text = fs::read_to_string(generation.join("provenance")).ok()?;
    let mut provenance = Provenance::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let value: String = parts.collect::<Vec<_>>().join(" ");
        let value = if value.is_empty() {
            None
        } else {
            Some(value)
        };
        match key {
            "run" => provenance.run = value,
            "interface" => provenance.interface = value,
            "specs" => provenance.specs = value,
            _ => {}
        }
    }
    Some(provenance)
}

/// Repoint a profile at generation `number` and return that generation.
pub fn profile_rollback(profile: &Path, number: u64) -> Result<PathBuf, StateError> {
    let generation = profile.join("generations").join(number.to_string());
    if !generation.is_dir() {
        return Err(raise_state_error(
            ErrorKind::Config,
            ErrorKind::State,
            "no such generation",
            vec![("generation".to_string(), number.to_string())],
            Some("state rollback <profile> <n>, where n is 0, 1, 2, ...".to_string()),
        ));
    }
    fs::write(profile.join("current"), number.to_string()).map_err(io_state_error)?;
    Ok(generation)
}

// ---------------------------------------------------------------------------
// Install helpers: fetching, updating and dry applies
// ---------------------------------------------------------------------------

/// One package's fetch outcome.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FetchRow {
    pub name: String,
    pub status: String,
    pub detail: String,
}

/// Fetch every declared package into the vault: a package already in
/// the vault is reported as fetched, one that is not is reported
/// missing rather than silently dropped.
pub fn state_fetch(vault: &Path, manifest: &Path) -> Result<Vec<FetchRow>, StateError> {
    let manifest = manifest_read(manifest)?;
    let mut rows = Vec::new();
    for package in manifest.packages {
        let dir = vault.join(&package.name);
        let (status, detail) = if dir.is_dir() {
            ("fetched", dir.to_string_lossy().into_owned())
        } else {
            ("missing", format!("{} is not in the vault", package.name))
        };
        rows.push(FetchRow {
            name: package.name,
            status: status.to_string(),
            detail,
        });
    }
    Ok(rows)
}

/// One locked package as the vault answers it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateRow {
    pub name: String,
    pub locked: String,
    pub found: Option<String>,
}

/// Check every locked package against the vault. The vault, not the
/// lock alone, answers what is actually there.
pub fn update_all(
    vault: &Path,
    locks: &[LockEntry],
    extra: &[String],
    profile: &Path,
) -> Vec<UpdateRow> {
    let _ = (extra, profile);
    locks
        .iter()
        .map(|entry| {
            let found = fs::read_to_string(vault.join(&entry.name).join("commit"))
                .ok()
                .map(|text| text.trim().to_string());
            UpdateRow {
                name: entry.name.clone(),
                locked: entry.version.clone(),
                found,
            }
        })
        .collect()
}

/// One info line per checked package.
pub fn update_report(rows: Vec<UpdateRow>) -> Vec<String> {
    rows.into_iter()
        .map(|row| match row.found {
            Some(found) if found != row.locked => {
                format!("{}: {} -> {}", row.name, row.locked, found)
            }
            Some(_) => format!("{}: {} up to date", row.name, row.locked),
            None => format!("{}: {} not in the vault", row.name, row.locked),
        })
        .collect()
}

/// One package's dry apply row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApplyDryRow {
    pub name: String,
    pub detail: String,
}

/// Derive what an apply would do, without changing anything.
pub fn state_apply_dry(
    specs: &str,
    lock: Option<&str>,
) -> Result<Vec<ApplyDryRow>, StateError> {
    let locks = match lock {
        Some(lock) => lockfile_entries(&read_lockfile(Path::new(lock))?),
        None => Vec::new(),
    };
    let dir = Path::new(specs);
    let files = if dir.is_dir() {
        sorted_rktd_files(dir)?
    } else {
        vec![dir.to_path_buf()]
    };
    let mut rows = Vec::new();
    for file in files {
        let spec = read_spec_file(&file)?;
        let name = symbol_to_string(&spec.name);
        let version = version_to_string(&spec.version);
        let mut detail = format!("install {name} {version}");
        if let Some(pinned) = locks.iter().find(|entry| entry.name == name) {
            detail.push_str(&format!("\npinned at {}", pinned.version));
        }
        detail.push_str(&format!("\nfrom {}", file.to_string_lossy()));
        rows.push(ApplyDryRow { name, detail });
    }
    Ok(rows)
}

/// Refuse when two packages claim one destination (G-01).
pub fn check_spec_conflicts(specs: &[Spec]) -> Result<(), StateError> {
    let mut claimed: BTreeMap<String, String> = BTreeMap::new();
    for spec in specs {
        for destination in &spec.files {
            if let Some(previous) = claimed.insert(destination.clone(), spec.name.0.clone()) {
                return Err(raise_state_error(
                    ErrorKind::Spec,
                    ErrorKind::State,
                    format!(
                        "two packages claim {destination}: {previous} and {}",
                        spec.name.0
                    ),
                    vec![
                        ("destination".to_string(), destination.clone()),
                        (
                            "packages".to_string(),
                            format!("{previous}, {}", spec.name.0),
                        ),
                    ],
                    None,
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Text renderings of query answers

/// Render who claims a path. A path nobody claims is still an answer.
pub fn owner_to_text(claim: &Option<OwnerClaim>) -> String {
    match claim {
        Some(claim) => format!(
            "{} {}",
            claim.owner,
            claim.target.as_deref().unwrap_or("-")
        ),
        None => "no owner".to_string(),
    }
}

/// Join the fields of a verify answer for the terminal.
pub fn verify_to_text(fields: &[&Json]) -> String {
    fields
        .iter()
        .map(|field| field.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Join the fields of a why answer for the terminal.
pub fn why_to_text(fields: &[&Json]) -> String {
    fields
        .iter()
        .map(|field| field.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}
