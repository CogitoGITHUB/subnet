//! hello-fetch.rs -- fetch and export a package using state's OWN vault
//! code (P-01). There is no direct git call in this file: vault_init,
//! vault_add and vault_export_commit do every git operation and emit the state
//! IN/OUT records themselves.
//!
//! Two modes:
//!   --discover URL NAME   add+fetch through the vault, print ONLY the pinned
//!                         commit id on stdout (records go to stderr)
//!   SPEC [--vault D] [--out D] [--fresh]
//!                         add+fetch the spec's EXACT commit, export it, and
//!                         verify the pin the vault reports is that commit
//!
//! Flag parsing stops at the first bare word, so NAME and SPEC come LAST on
//! the command line:
//!   hello-fetch --discover URL --fresh hello
//!   hello-fetch --vault D --out D --fresh SPEC
//!
//! Deletes nothing outside the cache, and only with --fresh. No timers, no
//! sleeps, no find (D-015).

use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use crate::errors::error_type::{raise_state_error, state_error_exit_code, ErrorKind, StateError};
use crate::git::vault::{
    vault_add, vault_export_commit, vault_init, FetchProgress, PinSource, RunOptions,
    VaultAddOptions,
};
use crate::machine::directories::{roots_cache, scope_roots, Scope};
use crate::narration::print_console::{display_internal_error, display_state_error};
use crate::spec::spec_read::SourceSpec;
use crate::spec::spec_read::read_spec_file;

const USAGE: &str =
    "Usage: hello-fetch [--vault DIR] [--out DIR] [--fresh] [--discover URL] NAME|SPEC";

/// Everything the tool can fail with: a state error (reported with its fields
/// and exit code) or any other error (reported as an internal error, exit 70).
enum Failure {
    State(StateError),
    Internal(Box<dyn Error>),
}

impl From<StateError> for Failure {
    fn from(error: StateError) -> Self {
        Failure::State(error)
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Failure::Internal(Box::new(error))
    }
}

impl From<crate::git::vault::StateError> for Failure {
    fn from(error: crate::git::vault::StateError) -> Self {
        Failure::State(error.into())
    }
}

impl From<crate::spec::spec_read::StateError> for Failure {
    fn from(error: crate::spec::spec_read::StateError) -> Self {
        Failure::Internal(Box::new(error))
    }
}

/// The vault run options that stream progress to this tool's reporter.
fn run_options() -> RunOptions {
    RunOptions {
        on_progress: Some(Arc::new(report_progress)),
        ..RunOptions::default()
    }
}

// Cache dir comes from the scope seam (E-00), never from direct env reads.
fn cache_dir() -> PathBuf {
    roots_cache(scope_roots(Scope::User))
}

fn default_vault() -> PathBuf {
    cache_dir().join("state").join("hello-vault")
}

fn default_out() -> PathBuf {
    cache_dir().join("state").join("hello-build")
}

// Progress and narration go to stderr so --discover can keep stdout pure.
fn note(message: impl std::fmt::Display) {
    eprintln!("[hello] {message}");
    let _ = io::stderr().flush();
}

fn report_progress(progress: FetchProgress) {
    note(format!(
        "progress {} {}% {} bytes",
        progress.phase,
        progress.percent.unwrap_or(0),
        progress.bytes.unwrap_or(0)
    ));
}

// vault_add fetches as part of adding (vault_fetch_with_retry), so there is
// no second call to make: vault_fetch_namespace is for REFETCHING a
// namespace that is already there.
//
// `fsck_allow` is a list of git fsck message ids to DOWNGRADE to warnings
// for this fetch (it becomes `-c fsck.<id>=ignore`). `&[]` ignores nothing,
// which is the honest default for a first fetch.

// path boolean -> (), fresh vault when asked or when missing
fn prepare_vault(vault: &Path, fresh: bool) -> Result<(), Failure> {
    if fresh && vault.is_dir() {
        note(format!("DELETE {} (--fresh)", vault.display()));
        delete_path(vault)?;
    }
    if fresh || !vault.is_dir() {
        fs::create_dir_all(vault)?;
        note(format!("vault-init {}", vault.display()));
        vault_init(vault, &run_options())?;
        note("vault-init done");
    }
    Ok(())
}

// path boolean -> (), export only ever writes into an EMPTY dir
fn prepare_out(out: &Path, fresh: bool) -> Result<(), Failure> {
    if out.is_dir() && fs::read_dir(out)?.next().is_some() {
        if !fresh {
            return Err(raise_state_error!(
                ErrorKind::Config,
                "hello-fetch",
                "export dir not empty",
                &[("dir", out.display().to_string())],
                Some("pass --fresh to delete it first"),
            )
            .into());
        }
        note(format!("DELETE {} (--fresh)", out.display()));
        delete_path(out)?;
    }
    fs::create_dir_all(out)?;
    Ok(())
}

// string string path boolean -> (), stdout gets the commit id only
fn discover(url: &str, name: &str, vault: &Path, fresh: bool) -> Result<(), Failure> {
    prepare_vault(vault, fresh)?;
    note(format!("vault-add {name} {url}"));
    let result = vault_add(
        vault,
        name,
        url,
        &VaultAddOptions {
            run: run_options(),
            ..VaultAddOptions::default()
        },
    )?;
    println!("{}", result.pin);
    let _ = io::stdout().flush();
    Ok(())
}

// path path path boolean -> ()
fn run_spec(spec_path: &Path, vault: &Path, out: &Path, fresh: bool) -> Result<(), Failure> {
    let spec = read_spec_file(spec_path)?;
    let name = spec.name.as_str();
    let (url, pin): (String, Option<String>) = match &spec.source {
        SourceSpec::Git(git) => (git.url.clone(), Some(git.commit.clone())),
        SourceSpec::Url(url) => (url.clone(), None),
        SourceSpec::Local(path) => (format!("local:{path}"), None),
    };
    note(format!(
        "spec {} name={} pin={}",
        spec_path.display(),
        name,
        pin.as_deref().unwrap_or("")
    ));
    prepare_vault(vault, fresh)?;
    // `pin` makes the vault resolve and assert THIS commit; it raises rather
    // than silently moving on if the commit is unreachable.
    let added = vault_add(
        vault,
        name,
        &url,
        &VaultAddOptions {
            pin: pin.clone(),
            run: run_options(),
            ..VaultAddOptions::default()
        },
    )?;
    // The vault's own verification: it reports the pin it used and where that
    // pin came from. `Given` means the spec's commit, not a remote head.
    // vault_export_commit below re-checks the same commit with `cat-file -e`
    // and raises kind 'verify' "commit missing from vault" if it is absent.
    let got = &added.pin;
    let from = &added.pin_source;
    if !(pin.as_deref() == Some(got.as_str()) && matches!(from, PinSource::Given)) {
        return Err(raise_state_error!(
            ErrorKind::Verify,
            "hello-fetch",
            "vault pin is not the spec commit",
            &[
                ("spec", pin.clone().unwrap_or_default()),
                ("vault", got.to_string()),
                ("pin-source", from.to_string()),
            ],
            None,
        )
        .into());
    }
    note(format!("verified pin {got} pin-source={from}"));
    prepare_out(out, fresh)?;
    note(format!(
        "vault-export-commit {} -> {}",
        pin.as_deref().unwrap_or(""),
        out.display()
    ));
    vault_export_commit(vault, name, pin.as_deref().unwrap_or(""), out, &run_options())?;
    note("export ok");
    Ok(())
}

fn delete_path(path: &Path) -> io::Result<()> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

struct Options {
    vault: Option<PathBuf>,
    out: Option<PathBuf>,
    fresh: bool,
    discover_url: Option<String>,
    given: String,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut vault = None;
    let mut out = None;
    let mut fresh = false;
    let mut discover_url = None;
    let mut positionals = Vec::new();
    let mut parsing_options = true;
    let mut index = 0;

    while index < args.len() {
        let arg = args[index].as_str();
        if parsing_options {
            match arg {
                "--" => {
                    parsing_options = false;
                    index += 1;
                    continue;
                }
                "--fresh" => {
                    fresh = true;
                    index += 1;
                    continue;
                }
                "--vault" | "--out" | "--discover" => {
                    let value = args
                        .get(index + 1)
                        .cloned()
                        .ok_or_else(|| format!("missing argument for {arg}"))?;
                    match arg {
                        "--vault" => vault = Some(PathBuf::from(value)),
                        "--out" => out = Some(PathBuf::from(value)),
                        _ => discover_url = Some(value),
                    }
                    index += 2;
                    continue;
                }
                _ if arg.len() > 1 && arg.starts_with('-') => {
                    return Err(format!("unknown flag: {arg}"));
                }
                _ => parsing_options = false,
            }
        }
        positionals.push(args[index].clone());
        index += 1;
    }

    // Exactly ONE positional: NAME in --discover mode, the SPEC path otherwise.
    let given = match positionals.as_slice() {
        [given] => given.clone(),
        _ => return Err("expected exactly one NAME or SPEC argument".to_string()),
    };

    Ok(Options {
        vault,
        out,
        fresh,
        discover_url,
        given,
    })
}

fn run(options: Options) -> Result<(), Failure> {
    let vault = options.vault.unwrap_or_else(default_vault);
    match options.discover_url {
        Some(url) => discover(&url, &options.given, &vault, options.fresh),
        None => {
            let out = options.out.unwrap_or_else(default_out);
            run_spec(Path::new(&options.given), &vault, &out, options.fresh)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse_args(&args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("hello-fetch: {message}");
            eprintln!("{USAGE}");
            return ExitCode::from(1);
        }
    };

    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::State(error)) => {
            display_state_error(&error);
            ExitCode::from(state_error_exit_code(&error) as u8)
        }
        Err(Failure::Internal(error)) => {
            display_internal_error(error.as_ref());
            ExitCode::from(70)
        }
    }
}
