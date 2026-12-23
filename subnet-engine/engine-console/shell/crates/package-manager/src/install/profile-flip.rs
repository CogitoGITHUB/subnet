//! profile-flip.rs -- the profile actions: activate validates every
//! entry first, builds the next generation, then flips the profile
//! link with store's atomic swap (a conflict fails closed with
//! kind 'activate, exit 9, before anything changes); rollback repoints
//! at a numbered generation; remove builds a generation minus
//! one package and never touches store dirs (D-024). The writer lock
//! is a caller (CLI) concern per E-12c, not this module's.

use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::errors::error_type::raise_state_error;
use crate::install::generation::{
    build_generation, current_generation, gen_dir_name, generation_owner_names, next_gen_number,
};
use crate::narration::narration::{current_run_id, skip, step, with_op};
use crate::store::store::swap_link;

/// Result type used by the profile actions.
pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

/// One package entry: a package name, its store directory and the
/// relative paths it wants in the profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub dir: PathBuf,
    pub rels: Vec<String>,
}

/// A checked entry: package name, activation target and the relative
/// path it occupies in the profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Triple {
    pub name: String,
    pub target: PathBuf,
    pub rel: String,
}

/// Optional metadata for [`profile_activate`].
#[derive(Debug, Clone)]
pub struct ActivateOptions {
    pub interface: String,
    pub specs: Vec<String>,
    pub lock: Option<String>,
}

impl Default for ActivateOptions {
    fn default() -> Self {
        Self {
            interface: "unknown".to_string(),
            specs: Vec::new(),
            lock: None,
        }
    }
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn state_error(
    kind: &str,
    context: &str,
    message: &str,
    fields: &[(&str, String)],
    hint: Option<&str>,
) -> Box<dyn Error + Send + Sync> {
    let mut error = raise_state_error!(kind, context, message);
    for (key, value) in fields {
        error = error.with_field(*key, value.clone());
    }
    if let Some(hint) = hint {
        error = error.with_hint(hint);
    }
    Box::new(error)
}

/// A package name must be a single, non-empty path segment.
fn check_entry_name(name: &str) -> Result<()> {
    if name.is_empty() || name.contains('/') {
        return Err(state_error(
            "config",
            "profile-activate",
            "bad package name",
            &[("name", name.to_string())],
            None,
        ));
    }
    Ok(())
}

/// A relative activation path must stay inside its package directory.
fn check_entry_rel(name: &str, rel: &str) -> Result<()> {
    let path = Path::new(rel);
    if path.is_absolute()
        || path
            .components()
            .any(|component| component == Component::ParentDir)
    {
        return Err(state_error(
            "config",
            "profile-activate",
            "rel escapes the package",
            &[("package", name.to_string()), ("rel", rel.to_string())],
            None,
        ));
    }
    Ok(())
}

/// Validate one entry and turn it into `(name, target, rel)` triples.
fn entry_triples(name: &str, dir: &Path, rels: &[String]) -> Result<Vec<Triple>> {
    check_entry_name(name)?;

    if !dir.is_dir() {
        return Err(state_error(
            "activate",
            "profile-activate",
            "package dir missing",
            &[("package", name.to_string()), ("dir", path_string(dir))],
            None,
        ));
    }

    let mut triples = Vec::with_capacity(rels.len());
    for rel in rels {
        check_entry_rel(name, rel)?;

        let target = dir.join(rel);
        if !target.exists() {
            return Err(state_error(
                "activate",
                "profile-activate",
                "activation target missing",
                &[("package", name.to_string()), ("rel", rel.clone())],
                None,
            ));
        }

        triples.push(Triple {
            name: name.to_string(),
            target,
            rel: rel.clone(),
        });
    }

    Ok(triples)
}

/// Every conflict is detected before anything on disk changes.
fn check_conflicts(triples: &[Triple]) -> Result<()> {
    let mut seen: HashMap<String, Triple> = HashMap::new();

    for triple in triples {
        match seen.get(&triple.rel).cloned() {
            None => {
                seen.insert(triple.rel.clone(), triple.clone());
            }
            Some(previous) if previous.name == triple.name => {}
            Some(previous) => {
                return Err(state_error(
                    "activate",
                    "profile-activate",
                    "file conflict, nothing changed",
                    &[
                        ("file", triple.rel.clone()),
                        ("owned-by", previous.name),
                        ("claimed-by", triple.name.clone()),
                    ],
                    Some("deactivate one package"),
                ));
            }
        }
    }

    Ok(())
}

fn sexp_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn sexp_option(value: Option<&str>) -> String {
    value
        .map(sexp_string)
        .unwrap_or_else(|| "#f".to_string())
}

fn sexp_list(values: &[String]) -> String {
    let items: Vec<String> = values.iter().map(|value| sexp_string(value)).collect();
    format!("({})", items.join(" "))
}

fn write_provenance(
    path: &Path,
    interface: &str,
    specs: &[String],
    lock: Option<&str>,
) -> std::io::Result<()> {
    let run_id = current_run_id();
    let content = format!(
        "(provenance ({} {} {} {}))",
        sexp_option(run_id.as_deref()),
        sexp_string(interface),
        sexp_list(specs),
        sexp_option(lock),
    );
    fs::write(path, content)
}

/// Validate all entries, build the next generation and flip the
/// profile link to it.
pub fn profile_activate(
    entries: &[Entry],
    profile_root: &Path,
    options: ActivateOptions,
) -> Result<PathBuf> {
    if entries.is_empty() {
        return Err(state_error(
            "config",
            "profile-activate",
            "nothing to activate",
            &[],
            None,
        ));
    }

    let mut triples = Vec::new();
    for entry in entries {
        triples.extend(entry_triples(&entry.name, &entry.dir, &entry.rels)?);
    }
    check_conflicts(&triples)?;

    fs::create_dir_all(profile_root)?;

    let generation_dir = profile_root.join(gen_dir_name(next_gen_number(profile_root)?));
    let generation_entries: Vec<crate::install::generation::Entry> = triples
        .iter()
        .map(|triple| crate::install::generation::Entry {
            owner: triple.name.clone(),
            target: triple.target.clone(),
            rel: PathBuf::from(&triple.rel),
        })
        .collect();
    build_generation(&generation_entries, &generation_dir)?;

    // G-10: who and why. The run id is read off the active narration
    // run, so the event feed of that id reconstructs this decision; the
    // interface names who triggered it. Outside any run both are absent
    // rather than invented.
    write_provenance(
        &generation_dir.join("provenance.rktd"),
        &options.interface,
        &options.specs,
        options.lock.as_deref(),
    )?;

    swap_link(&generation_dir, &profile_root.join("profile"))?;

    Ok(generation_dir)
}

/// [`profile_activate`] with the default interface, specs and lock.
pub fn profile_activate_default(entries: &[Entry], profile_root: &Path) -> Result<PathBuf> {
    profile_activate(entries, profile_root, ActivateOptions::default())
}

/// Repoint the profile link at generation `n`.
pub fn profile_rollback(profile_root: &Path, n: u64) -> Result<PathBuf> {
    let generation_name = gen_dir_name(n as i64);
    let generation_dir = profile_root.join(&generation_name);
    let profile_link = profile_root.join("profile");

    // D-036: a rollback is the same consequential move as an activate,
    // so it is narrated the same way, and the generation it repoints at
    // is named in the event rather than only in the message.
    let profile_link_text = path_string(&profile_link);
    with_op(
        "rollback",
        &generation_name,
        "the profile is repointed at an earlier generation",
        Some(profile_link_text.as_str()),
        &[],
        || {
            if !generation_dir.is_dir() {
                skip(
                    "rollback",
                    &path_string(&generation_dir),
                    "the named generation is not on disk",
                );
                return Err(state_error(
                    "config",
                    "profile-rollback",
                    "unknown generation",
                    &[("generation", generation_name.clone())],
                    None,
                ));
            }

            step(
                "rollback",
                "swap",
                "the profile link flips back to the earlier generation",
             None, &[]);
            swap_link(&generation_dir, &profile_link)?;
            Ok(generation_dir.clone())
        },
    )
}

/// Build a new generation without one package. The package must be
/// active now and absent from `entries`; store dirs are never touched
/// (D-024). Emptying the profile deletes the link and returns the
/// profile root.
pub fn profile_remove(profile_root: &Path, name: &str, entries: &[Entry]) -> Result<PathBuf> {
    if entries.iter().any(|entry| entry.name == name) {
        return Err(state_error(
            "config",
            "profile-remove",
            "package still present",
            &[("package", name.to_string())],
            None,
        ));
    }

    let generation = current_generation(profile_root)?;
    if !generation_owner_names(&generation)?
        .iter()
        .any(|owner| owner.as_str() == name)
    {
        return Err(state_error(
            "config",
            "profile-remove",
            "package not active",
            &[("package", name.to_string())],
            None,
        ));
    }

    // D-036: removing the last package deletes the profile link rather
    // than swapping it, which is a different enough outcome to narrate.
    if entries.is_empty() {
        with_op(
            "remove",
            &path_string(profile_root),
            "the last package is gone, so the profile link is deleted",
            None,
            &[],
            || -> Result<PathBuf> {
                step(
                    "remove",
                    "unlink",
                    "no generation remains, so there is nothing to point at",
                    None,
                    &[]);
                fs::remove_file(profile_root.join("profile"))?;
                Ok(profile_root.to_path_buf())
            },
        )
    } else {
        let subject = format!("{} removed from {}", name, path_string(profile_root));
        with_op(
            "remove",
            &subject,
            "the profile is rebuilt without this package",
            None,
            &[name.to_string()],
            || -> Result<PathBuf> {
                step(
                    "remove",
                    "rebuild",
                    "a new generation is built beside the old one; store dirs are untouched",
                 None, &[]);
                profile_activate_default(entries, profile_root)
            },
        )
    }
}
