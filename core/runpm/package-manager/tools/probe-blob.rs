//! probe-blob -- print exactly what `vault_large_blobs` reads.
//!
//! `vault_backup_push` must refuse a namespace holding a blob over
//! 100000000 bytes, and that check reads two things: the
//! `cat-file --batch-check --batch-all-objects` line for the blob, and
//! whether the blob's sha is in the `reachable` set built from
//! `rev-list --objects`. This probe builds a SMALL repo, adds it to a vault
//! through `vault_add`, and prints both strings verbatim, so the regexes can
//! be compared against real output instead of assumed.
//!
//! It takes an optional byte count, so the same probe can be run small
//! (fast) and large (the real threshold). Synthetic data only (T-10).

use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const GIT: &str = "/usr/bin/git";
const HEAD: &str = "/usr/bin/head";
const DEFAULT_BYTES: u64 = 4096;
const THRESHOLD: u64 = 100_000_000;

/// Which set of roots to read: the user's own directories.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
enum Scope {
    User,
}

/// The directory roots for one scope.
#[derive(Debug, Clone)]
struct Roots {
    cache: PathBuf,
}

/// Runtime parameters, mirroring `current-allow-file-urls`.
#[derive(Debug, Clone, Copy, Default)]
struct Parameters {
    allow_file_urls: bool,
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn scope_roots(scope: Scope) -> Roots {
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"));
    match scope {
        Scope::User => Roots {
            cache: env_path("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")),
        },
    }
}

fn roots_cache(roots: Roots) -> PathBuf {
    roots.cache
}

fn check_status(status: std::process::ExitStatus, what: &str) -> io::Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::Other,
            format!("{what} exited with status {status}"),
        ))
    }
}

/// Initialize an empty vault repository.
fn vault_init(vault: &Path) -> io::Result<()> {
    let status = Command::new(GIT)
        .args(["init", "--bare", "--quiet"])
        .arg(vault)
        .status()?;
    check_status(status, "git init")
}

/// Add the repository at `url` under the vault namespace `name`.
fn vault_add(
    vault: &Path,
    name: &str,
    url: &str,
    parameters: &Parameters,
) -> io::Result<()> {
    let refspec = format!("+refs/heads/*:refs/vault/{name}/heads/*");
    let mut command = Command::new(GIT);
    command.arg("--git-dir").arg(vault);
    if parameters.allow_file_urls {
        command.args(["-c", "protocol.file.allow=always"]);
    }
    let status = command
        .args(["fetch", "--quiet", url, &refspec])
        .status()?;
    check_status(status, "git fetch")
}

/// Run git in the fixture repository.
///
/// `Command::status` WAITS and returns the exit code. A spawned child that is
/// never waited races the fetch that follows it (measured: "empty remote or
/// unresolvable HEAD"). `git -C` is used instead of the process working
/// directory so the directory is explicit rather than inherited.
fn git_bang(big_dir: &Path, args: &[&str]) -> io::Result<()> {
    // Nothing is asserted about the exit code: what this probe prints IS the
    // evidence, and an empty section is itself the finding.
    Command::new(GIT)
        .arg("-C")
        .arg(big_dir)
        .args(args)
        .status()?;
    Ok(())
}

/// Print a section header and then git's exact output for the vault.
fn show(vault: &Path, label: &str, git_args: &[&str]) -> io::Result<()> {
    println!("\n=== {label}\n=== git {}", git_args.join(" "));
    io::stdout().flush()?;
    Command::new(GIT)
        .arg("--git-dir")
        .arg(vault)
        .args(git_args)
        .status()?;
    Ok(())
}

fn main() -> io::Result<()> {
    let bytes = env::args()
        .nth(1)
        .and_then(|argument| argument.parse::<u64>().ok())
        .unwrap_or(DEFAULT_BYTES);

    // Cache dir comes from the scope seam (E-00), never from direct env reads.
    let root = roots_cache(scope_roots(Scope::User))
        .join("state")
        .join("probe-blob");
    if root.is_dir() {
        fs::remove_dir_all(&root)?;
    }
    fs::create_dir_all(root.join("up"))?;

    // The fixture, exactly as the vault's own tests build it.
    let big_dir = root.join("up");
    let big = big_dir.join("big");
    let mut out = File::create(&big)?;
    let mut filler = Command::new(HEAD)
        .arg("-c")
        .arg(bytes.to_string())
        .arg("/dev/urandom")
        .current_dir(&big_dir)
        .stdout(Stdio::piped())
        .spawn()?;
    let mut filler_stdout = filler
        .stdout
        .take()
        .expect("head's stdout is piped");
    io::copy(&mut filler_stdout, &mut out)?;
    drop(out);
    filler.wait()?;

    git_bang(&big_dir, &["init", "-q", "-b", "main", "."])?;
    git_bang(&big_dir, &["add", "--", "big"])?;
    git_bang(
        &big_dir,
        &[
            "-c",
            "user.email=p@example.org",
            "-c",
            "user.name=probe",
            "commit",
            "-qm",
            "big",
        ],
    )?;

    let on_disk = fs::metadata(&big)?.len();
    println!("fixture bytes on disk: {on_disk}");

    let vault = root.join("vault.git");
    fs::create_dir_all(&vault)?;
    vault_init(&vault)?;
    // file:// is test-only in production, which is the same allowance the
    // vault's own fixtures use. Synthetic local data, no network.
    let parameters = Parameters {
        allow_file_urls: true,
    };
    vault_add(
        &vault,
        "demo",
        &format!("file://{}", big_dir.to_string_lossy()),
        &parameters,
    )?;

    // The three reads `vault_large_blobs` makes, printed verbatim.
    show(
        &vault,
        "tips (for-each-ref under the namespace)",
        &[
            "for-each-ref",
            "--format=%(objectname)",
            "--",
            "refs/vault/demo",
        ],
    )?;
    show(
        &vault,
        "reachable (rev-list --objects)",
        &["rev-list", "--objects", "refs/vault/demo/heads/main"],
    )?;
    show(
        &vault,
        "batch (cat-file --batch-check --batch-all-objects)",
        &["cat-file", "--batch-check", "--batch-all-objects"],
    )?;

    println!(
        "\nthreshold in vault_big_line is >{THRESHOLD}; this fixture is {on_disk} bytes"
    );
    println!("PASSES-ONLY-IF-ABOVE-THRESHOLD: {}", on_disk > THRESHOLD);

    Ok(())
}
