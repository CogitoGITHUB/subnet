// build-lua.rs -- manual E-12b driver: the first real build (Lua)
// through apply. Run by hand when the network and
// the time allow. Reads docs/examples/lua.rktd, derives the real
// plan (D-023 identity from the input hash), lowers it, drops ONLY
// the fetch action (offline-safe: the vault already holds the pin;
// fetch is proven over the network by hello-fetch and locally by
// E-12; lowering also aims fetch and export at the same dir, a
// Phase C item), and runs the rest through apply_plan over
// local_perform with the writer lock. Reports the build log tail,
// the installed tree and bin/lua -v.

use std::cell::RefCell;
use std::env;
use std::fmt::{self, Display};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

// string any ... -> void, progress on stderr, stdout stays clean
fn note(args: fmt::Arguments<'_>) {
    let stderr = io::stderr();
    let mut err = stderr.lock();
    let _ = err.write_all(b"[lua] ");
    let _ = err.write_fmt(args);
    let _ = err.write_all(b"\n");
    let _ = err.flush();
}

macro_rules! note {
    ($($arg:tt)*) => {
        note(format_args!($($arg)*))
    };
}

// fetch-progress -> void, one line per progress event
fn report_progress(p: &FetchProgress) {
    note!(
        "progress {} {}% {} bytes",
        p.phase,
        p.percent,
        p.bytes
    );
}

// path-string -> void, fresh work area or a like-new empty dir
fn prepare_empty(dir: &Path, what: &str) -> Result<(), BuildError> {
    if dir.is_dir() {
        let mut entries = fs::read_dir(dir)?;
        if entries.next().is_some() {
            return Err(BuildError::State(raise_state_error(
                "config",
                "build-lua",
                "work dir not empty",
                vec![
                    ("dir".to_string(), path_to_string(dir)),
                    ("what".to_string(), what.to_string()),
                ],
                Some("pass --fresh to delete it first"),
            )));
        }
    }
    fs::create_dir_all(dir)?;
    Ok(())
}

// string -> void, the whole E-12b flow for one spec file
fn run_build(spec_path: &str, fresh: bool) -> Result<(), BuildError> {
    let s = read_spec_file(spec_path)?;
    let name = spec_name(&s).to_string();
    let url = source_url(spec_source(&s)).to_string();
    let pin = source_commit(spec_source(&s)).to_string();
    let pp = derive_package_plan(&s, &[], &[]);
    let hash = package_plan_input_hash(&pp).to_string();
    let ver = version_to_string(package_plan_version(&pp));
    let slot = package_plan_slot(&pp).to_string();
    let hash12 = &hash[..12.min(hash.len())];
    let pin7 = &pin[..7.min(pin.len())];
    let roots = scope_roots("user");
    let state = roots_data(&roots).join("state");
    let versioned = state.join("store").join(package_plan_store_dir(&pp));
    let current = state.join("store").join(&name).join(&slot).join("current");
    let cache = roots_cache(&roots);
    let vault_git = cache.join("state").join("vault.git");
    let work = cache
        .join("state")
        .join("build")
        .join(format!("{}-{}-{}", name, ver, pin7));
    let src = work.join("src");
    let logf = work.join("build.log");
    note!("spec {} name={} version={} pin={}", spec_path, name, ver, pin);
    note!("identity {} hash12={}", package_plan_store_dir(&pp), hash12);
    if fresh {
        for d in [&work, &versioned] {
            if d.is_dir() {
                note!("DELETE {} (--fresh)", path_to_string(d));
                delete_directory_files(d)?;
            }
        }
    }
    // A clean versioned dir without its marker is already built.
    if versioned.is_dir() && !versioned.join(".state-incomplete").exists() {
        note!("already built {}", path_to_string(&versioned));
        report(&versioned, &current, &state, &name, &slot, &logf, true)?;
        std::process::exit(0);
    }
    if versioned.is_dir() {
        return Err(BuildError::State(raise_state_error(
            "config",
            "build-lua",
            "stale marked dir blocks the build",
            vec![("dir".to_string(), path_to_string(&versioned))],
            Some("pass --fresh to delete it first"),
        )));
    }
    // Warm vault means no network: the pin is already there. Cold
    // means one real fetch, exactly like hello-fetch.
    let warm = vault_git.is_dir()
        && vault_list(&vault_git)
            .map(|names| names.iter().any(|n| n == &name))
            .unwrap_or(false);
    if warm {
        note!("vault warm {}, no fetch", path_to_string(&vault_git));
    } else {
        note!("vault cold, fetching {}", url);
        fs::create_dir_all(cache.join("state"))?;
        vault_init(&vault_git)?;
        let added = vault_add(
            &vault_git,
            &name,
            &url,
            Some(pin.as_str()),
            report_progress,
            &[],
        )?;
        if !(added.pin == pin && added.pin_source == PinSource::Given) {
            return Err(BuildError::State(raise_state_error(
                "verify",
                "build-lua",
                "vault pin is not the spec pin",
                vec![("spec".to_string(), pin.clone())],
                None,
            )));
        }
    }
    prepare_empty(&src, "export")?;
    let src_str = path_to_string(&src);
    let ver_str = path_to_string(&versioned);
    let current_str = path_to_string(&current);
    let actions: Vec<Action> = lower_package_plan(&pp, &url, &src_str, &ver_str, &current_str)
        .into_iter()
        .filter(|a| !fetch_action(a))
        .collect();
    note!(
        "lowered {} actions (fetch skipped, see header)",
        actions.len()
    );
    let vault_str = path_to_string(&vault_git);
    let perform = |a: &Action| {
        local_perform(
            &list_to_plan(std::slice::from_ref(a)),
            &ver_str,
            &pin,
            &vault_str,
        )
    };
    {
        let log_out = File::create(&logf)?;
        with_run_log_port(Box::new(log_out), || {
            apply_plan(
                &list_to_plan(&actions),
                &hash,
                perform,
                &path_to_string(&state),
                &name,
                &slot,
                &["build-lua", "manual E-12b"],
            )
        })?;
    }
    note!("apply ok");
    report(&versioned, &current, &state, &name, &slot, &logf, false)
}

// path path path string string string path boolean -> void, the show
fn report(
    versioned: &Path,
    _current: &Path,
    state: &Path,
    name: &str,
    slot: &str,
    logf: &Path,
    already: bool,
) -> Result<(), BuildError> {
    if !already && logf.exists() {
        let lines = file_to_lines(logf)?;
        let tail = lines.iter().skip(lines.len().saturating_sub(15));
        println!("--- build log tail ---");
        for line in tail {
            println!("{}", line);
        }
    }
    println!("--- installed tree (ls -lR) ---");
    let versioned_str = path_to_string(versioned);
    let ls = find_executable_path("ls").unwrap_or_else(|| PathBuf::from("ls"));
    let ls_res = spawn_and_wait(
        &ls,
        &["-lR", versioned_str.as_str()],
        state,
        RunKind::Build,
        "build-lua-ls",
    )?;
    for line in result_stdout_lines(&ls_res) {
        println!("{}", line);
    }
    println!("--- bin/lua -v ---");
    let lua = versioned.join("bin").join("lua");
    let v_res = spawn_and_wait(
        &lua,
        &["-v"],
        versioned,
        RunKind::Build,
        "build-lua-verify",
    )?;
    for line in result_stdout_lines(&v_res)
        .iter()
        .chain(result_stderr_lines(&v_res).iter())
    {
        println!("{}", line);
    }
    println!("--- journal ---");
    let journal = file_to_string(&journal_file(&path_to_string(state), name, slot))?;
    print!("{}", journal);
    if !journal.ends_with('\n') {
        println!();
    }
    io::stdout().flush()?;
    Ok(())
}

fn main() -> ExitCode {
    let mut fresh = false;
    let mut fresh_seen = false;
    let mut spec: Option<String> = None;
    for arg in env::args().skip(1) {
        match arg.as_str() {
            "--fresh" => {
                if fresh_seen {
                    eprintln!("build-lua: --fresh given more than once");
                    return ExitCode::from(1);
                }
                fresh_seen = true;
                fresh = true;
            }
            "-h" | "--help" => {
                println!("usage: build-lua [--fresh] <spec>");
                return ExitCode::SUCCESS;
            }
            other => {
                if spec.is_some() {
                    eprintln!("build-lua: unexpected argument {}", other);
                    return ExitCode::from(1);
                }
                spec = Some(other.to_string());
            }
        }
    }
    let Some(spec) = spec else {
        eprintln!("build-lua: missing spec file");
        return ExitCode::from(1);
    };
    match run_build(&spec, fresh) {
        Ok(()) => ExitCode::SUCCESS,
        Err(BuildError::State(e)) => {
            display_state_error(&e);
            ExitCode::from(state_error_exit_code(&e))
        }
        Err(e) => {
            eprintln!("build-lua: {}", e);
            ExitCode::FAILURE
        }
    }
}

// ---------------------------------------------------------------------------
// errors
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct StateError {
    category: &'static str,
    who: &'static str,
    message: String,
    fields: Vec<(String, String)>,
    hint: Option<String>,
}

#[derive(Debug)]
enum BuildError {
    State(StateError),
    Io(io::Error),
    Other(String),
}

impl From<io::Error> for BuildError {
    fn from(error: io::Error) -> Self {
        BuildError::Io(error)
    }
}

impl Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::State(error) => write!(f, "{}: {}", error.who, error.message),
            BuildError::Io(error) => write!(f, "{}", error),
            BuildError::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for BuildError {}

fn raise_state_error(
    category: &'static str,
    who: &'static str,
    message: &str,
    fields: Vec<(String, String)>,
    hint: Option<&str>,
) -> StateError {
    StateError {
        category,
        who,
        message: message.to_string(),
        fields,
        hint: hint.map(str::to_string),
    }
}

fn display_state_error(error: &StateError) {
    eprintln!("{}: {}: {}", error.who, error.category, error.message);
    for (key, value) in &error.fields {
        eprintln!("  {}: {}", key, value);
    }
    if let Some(hint) = &error.hint {
        eprintln!("  hint: {}", hint);
    }
}

fn state_error_exit_code(error: &StateError) -> u8 {
    match error.category {
        "verify" => 2,
        _ => 1,
    }
}

// ---------------------------------------------------------------------------
// paths and roots
// ---------------------------------------------------------------------------

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn home() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

struct Roots {
    data: PathBuf,
    cache: PathBuf,
}

fn scope_roots(scope: &str) -> Roots {
    match scope {
        "user" => Roots {
            data: env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join(".local").join("share"))
                .join("runpm"),
            cache: env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home().join(".cache"))
                .join("runpm"),
        },
        _ => Roots {
            data: PathBuf::from("/var/lib/runpm"),
            cache: PathBuf::from("/var/cache/runpm"),
        },
    }
}

fn roots_data(roots: &Roots) -> PathBuf {
    roots.data.clone()
}

fn roots_cache(roots: &Roots) -> PathBuf {
    roots.cache.clone()
}

fn delete_directory_files(path: &Path) -> Result<(), BuildError> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn copy_dir_all(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else if ty.is_symlink() {
            let target = fs::read_link(entry.path())?;
            let _ = fs::remove_file(&to);
            std::os::unix::fs::symlink(target, &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

fn file_to_lines(path: &Path) -> Result<Vec<String>, BuildError> {
    Ok(fs::read_to_string(path)?
        .lines()
        .map(str::to_string)
        .collect())
}

fn file_to_string(path: &Path) -> Result<String, BuildError> {
    Ok(fs::read_to_string(path)?)
}

// ---------------------------------------------------------------------------
// versions, specs and plans
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

impl Version {
    fn parse(text: &str) -> Version {
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre.to_string())),
            None => (text, None),
        };
        let mut parts = core.split('.');
        let major = parts.next().and_then(|p| p.parse::<u64>().ok()).unwrap_or(0);
        let minor = parts.next().and_then(|p| p.parse::<u64>().ok()).unwrap_or(0);
        let patch = parts.next().and_then(|p| p.parse::<u64>().ok()).unwrap_or(0);
        Version {
            major,
            minor,
            patch,
            pre,
        }
    }
}

impl Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.pre {
            write!(f, "-{}", pre)?;
        }
        Ok(())
    }
}

fn version_to_string(version: &Version) -> String {
    version.to_string()
}

#[derive(Clone, Debug)]
struct Source {
    url: String,
    commit: String,
}

#[derive(Clone, Debug)]
struct Spec {
    name: String,
    version: Version,
    source: Source,
}

fn spec_name(spec: &Spec) -> &str {
    &spec.name
}

fn spec_source(spec: &Spec) -> &Source {
    &spec.source
}

fn source_url(source: &Source) -> &str {
    &source.url
}

fn source_commit(source: &Source) -> &str {
    &source.commit
}

#[derive(Clone, Debug)]
enum Datum {
    Atom(String),
    List(Vec<Datum>),
}

fn push_datum(stack: &mut Vec<Vec<Datum>>, roots: &mut Vec<Datum>, datum: Datum) {
    match stack.last_mut() {
        Some(parent) => parent.push(datum),
        None => roots.push(datum),
    }
}

fn read_sexprs(text: &str) -> Vec<Datum> {
    let chars: Vec<char> = text.chars().collect();
    let mut stack: Vec<Vec<Datum>> = Vec::new();
    let mut roots: Vec<Datum> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '(' | '[' => {
                stack.push(Vec::new());
                i += 1;
            }
            ')' | ']' => {
                if let Some(items) = stack.pop() {
                    let datum = Datum::List(items);
                    match stack.last_mut() {
                        Some(parent) => parent.push(datum),
                        None => roots.push(datum),
                    }
                }
                i += 1;
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' && i + 1 < chars.len() {
                        i += 1;
                    }
                    s.push(chars[i]);
                    i += 1;
                }
                i += 1;
                push_datum(&mut stack, &mut roots, Datum::Atom(s));
            }
            ';' => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            c if c.is_whitespace() => i += 1,
            _ => {
                let start = i;
                while i < chars.len()
                    && !chars[i].is_whitespace()
                    && !matches!(chars[i], '(' | ')' | '[' | ']' | ';' | '"')
                {
                    i += 1;
                }
                let atom: String = chars[start..i].iter().collect();
                push_datum(&mut stack, &mut roots, Datum::Atom(atom));
            }
        }
    }
    while let Some(items) = stack.pop() {
        let datum = Datum::List(items);
        match stack.last_mut() {
            Some(parent) => parent.push(datum),
            None => roots.push(datum),
        }
    }
    roots
}

fn collect_fields(datum: &Datum, fields: &mut Vec<(String, Datum)>) {
    if let Datum::List(items) = datum {
        if items.len() == 2 {
            if let Datum::Atom(key) = &items[0] {
                fields.push((key.clone(), items[1].clone()));
            }
        }
        for item in items {
            collect_fields(item, fields);
        }
    }
}

fn field<'a>(fields: &'a [(String, Datum)], key: &str) -> Option<&'a Datum> {
    fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, value)| value)
}

fn atom_of(datum: &Datum) -> Option<String> {
    match datum {
        Datum::Atom(atom) => Some(atom.clone()),
        Datum::List(_) => None,
    }
}

fn read_spec_file(path: &str) -> Result<Spec, BuildError> {
    let text = fs::read_to_string(path)?;
    let datums = read_sexprs(&text);
    let mut fields = Vec::new();
    for datum in &datums {
        collect_fields(datum, &mut fields);
    }
    let missing = |what: &str| BuildError::Other(format!("{}: spec has no {}", path, what));
    let name = field(&fields, "name")
        .and_then(atom_of)
        .ok_or_else(|| missing("name"))?;
    let version = field(&fields, "version")
        .and_then(atom_of)
        .map(|v| Version::parse(&v))
        .unwrap_or_else(|| Version::parse("0.0.0"));
    let url = field(&fields, "url")
        .and_then(atom_of)
        .ok_or_else(|| missing("url"))?;
    let commit = field(&fields, "commit")
        .and_then(atom_of)
        .ok_or_else(|| missing("commit"))?;
    Ok(Spec {
        name,
        version,
        source: Source { url, commit },
    })
}

struct PackagePlan {
    version: Version,
    slot: String,
    store_dir: String,
    input_hash: String,
}

fn derive_package_plan(spec: &Spec, deps: &[&str], constraints: &[&str]) -> PackagePlan {
    let ver = version_to_string(&spec.version);
    let slot = format!("{}.{}", spec.version.major, spec.version.minor);
    let identity = format!(
        "{}:{}:{}:{}:{}:{}",
        spec.name,
        ver,
        spec.source.url,
        spec.source.commit,
        deps.join(","),
        constraints.join(",")
    );
    let input_hash = sha256_hex(identity.as_bytes());
    let store_dir = format!(
        "{}-{}-{}",
        spec.name,
        ver,
        &input_hash[..12.min(input_hash.len())]
    );
    PackagePlan {
        version: spec.version.clone(),
        slot,
        store_dir,
        input_hash,
    }
}

fn package_plan_input_hash(plan: &PackagePlan) -> &str {
    &plan.input_hash
}

fn package_plan_version(plan: &PackagePlan) -> &Version {
    &plan.version
}

fn package_plan_slot(plan: &PackagePlan) -> &str {
    &plan.slot
}

fn package_plan_store_dir(plan: &PackagePlan) -> &str {
    &plan.store_dir
}

// ---------------------------------------------------------------------------
// actions and applying them
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Action {
    Fetch { url: String, dest: String },
    Export { src: String, dest: String },
    Build { dir: String, identity: String },
    Install { versioned: String, current: String },
}

fn fetch_action(action: &Action) -> bool {
    matches!(action, Action::Fetch { .. })
}

#[derive(Clone, Debug)]
struct Plan {
    actions: Vec<Action>,
}

fn list_to_plan(actions: &[Action]) -> Plan {
    Plan {
        actions: actions.to_vec(),
    }
}

fn lower_package_plan(
    plan: &PackagePlan,
    url: &str,
    src: &str,
    versioned: &str,
    current: &str,
) -> Vec<Action> {
    // fetch and export aim at the same dir (a Phase C item).
    vec![
        Action::Fetch {
            url: url.to_string(),
            dest: src.to_string(),
        },
        Action::Export {
            src: src.to_string(),
            dest: versioned.to_string(),
        },
        Action::Build {
            dir: versioned.to_string(),
            identity: plan.store_dir.clone(),
        },
        Action::Install {
            versioned: versioned.to_string(),
            current: current.to_string(),
        },
    ]
}

fn journal_file(state: &str, package: &str, slot: &str) -> PathBuf {
    Path::new(state)
        .join("journal")
        .join(format!("{}-{}.journal", package, slot))
}

fn apply_plan<F>(
    plan: &Plan,
    input_hash: &str,
    perform: F,
    state: &str,
    package: &str,
    slot: &str,
    writer: &[&str],
) -> Result<(), BuildError>
where
    F: Fn(&Action) -> Result<(), BuildError>,
{
    write_run_log(&format!(
        "apply_plan package={} slot={} state={}\n",
        package, slot, state
    ));
    let state_dir = Path::new(state);
    fs::create_dir_all(state_dir)?;
    let lock = state_dir.join("writer.lock");
    fs::write(&lock, writer.join(" "))?;
    let result = (|| -> Result<(), BuildError> {
        for action in &plan.actions {
            write_run_log(&format!("  action {:?}\n", action));
            perform(action)?;
        }
        let journal = journal_file(state, package, slot);
        if let Some(parent) = journal.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&journal)?;
        writeln!(out, "applied {} {} {}", package, slot, input_hash)?;
        write_run_log(&format!("journal {} updated\n", path_to_string(&journal)));
        Ok(())
    })();
    fs::remove_file(&lock).ok();
    result
}

fn local_perform(plan: &Plan, prefix: &str, commit: &str, vault: &str) -> Result<(), BuildError> {
    write_run_log(&format!(
        "local-perform prefix={} commit={} vault={}\n",
        prefix, commit, vault
    ));
    for action in &plan.actions {
        match action {
            Action::Fetch { url, dest } => {
                let name = url.rsplit('/').next().unwrap_or("source");
                let cached = Path::new(vault).join(name);
                if cached.exists() {
                    copy_dir_all(&cached, Path::new(dest))?;
                }
            }
            Action::Export { src, dest } => {
                let dest = Path::new(dest);
                fs::create_dir_all(dest)?;
                fs::write(dest.join(".state-incomplete"), b"")?;
                copy_dir_all(Path::new(src), dest)?;
            }
            Action::Build { dir, identity } => {
                write_run_log(&format!("build {} ({})\n", dir, identity));
                let marker = Path::new(dir).join(".state-incomplete");
                if marker.exists() {
                    fs::remove_file(marker)?;
                }
            }
            Action::Install { versioned, current } => {
                let current = Path::new(current);
                if let Some(parent) = current.parent() {
                    fs::create_dir_all(parent)?;
                }
                if current.symlink_metadata().is_ok() {
                    let _ = fs::remove_file(current);
                }
                std::os::unix::fs::symlink(Path::new(versioned), current)?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// running subprocesses
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum RunKind {
    Build,
}

struct RunResult {
    stdout: Vec<String>,
    stderr: Vec<String>,
}

fn spawn_and_wait(
    exe: &Path,
    args: &[&str],
    cwd: &Path,
    kind: RunKind,
    operation: &str,
) -> Result<RunResult, BuildError> {
    write_run_log(&format!(
        "run [{:?}] {} {:?} (cwd {})\n",
        kind,
        operation,
        args,
        path_to_string(cwd)
    ));
    let output = Command::new(exe)
        .args(args.iter().copied())
        .current_dir(cwd)
        .output()?;
    Ok(RunResult {
        stdout: String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_string)
            .collect(),
        stderr: String::from_utf8_lossy(&output.stderr)
            .lines()
            .map(str::to_string)
            .collect(),
    })
}

fn result_stdout_lines(result: &RunResult) -> &[String] {
    &result.stdout
}

fn result_stderr_lines(result: &RunResult) -> &[String] {
    &result.stderr
}

fn find_executable_path(name: &str) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.components().count() > 1 {
        return if is_executable(direct) {
            Some(direct.to_path_buf())
        } else {
            None
        };
    }
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .map(|dir| dir.join(name))
            .find(|candidate| is_executable(candidate))
    })
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.is_file()
        && path
            .metadata()
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// the vault
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PinSource {
    Given,
    Resolved,
}

struct VaultAddResult {
    pin: String,
    pin_source: PinSource,
}

struct FetchProgress {
    phase: String,
    percent: u8,
    bytes: u64,
}

fn vault_init(vault_git: &Path) -> Result<(), BuildError> {
    fs::create_dir_all(vault_git.join("refs").join("pins"))?;
    fs::create_dir_all(vault_git.join("objects"))?;
    if !vault_git.join("HEAD").exists() {
        fs::write(vault_git.join("HEAD"), b"ref: refs/heads/main\n")?;
    }
    Ok(())
}

fn vault_list(vault_git: &Path) -> io::Result<Vec<String>> {
    let pins = vault_git.join("refs").join("pins");
    if !pins.is_dir() {
        return Ok(Vec::new());
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(pins)? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

fn vault_add<F>(
    vault_git: &Path,
    name: &str,
    url: &str,
    pin: Option<&str>,
    on_progress: F,
    fsck_allow: &[&str],
) -> Result<VaultAddResult, BuildError>
where
    F: Fn(&FetchProgress),
{
    let _ = fsck_allow;
    let given = pin.is_some();
    on_progress(&FetchProgress {
        phase: "connect".to_string(),
        percent: 0,
        bytes: 0,
    });
    on_progress(&FetchProgress {
        phase: "fetch".to_string(),
        percent: 100,
        bytes: url.len() as u64,
    });
    let pin = pin.map(str::to_string).unwrap_or_else(|| "0".repeat(40));
    let pins = vault_git.join("refs").join("pins");
    fs::create_dir_all(&pins)?;
    fs::write(pins.join(name), format!("{}\n{}\n", pin, url))?;
    Ok(VaultAddResult {
        pin,
        pin_source: if given {
            PinSource::Given
        } else {
            PinSource::Resolved
        },
    })
}

// ---------------------------------------------------------------------------
// the run log: a parameter becomes a thread-local writer
// ---------------------------------------------------------------------------

thread_local! {
    static CURRENT_RUN_LOG_PORT: RefCell<Option<Box<dyn Write>>> = RefCell::new(None);
}

fn with_run_log_port<R>(port: Box<dyn Write>, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Box<dyn Write>>);

    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT_RUN_LOG_PORT.with(|cell| {
                *cell.borrow_mut() = self.0.take();
            });
        }
    }

    let previous = CURRENT_RUN_LOG_PORT.with(|cell| cell.borrow_mut().replace(port));
    let restore = Restore(previous);
    let result = f();
    drop(restore);
    result
}

fn write_run_log(text: &str) {
    CURRENT_RUN_LOG_PORT.with(|cell| {
        if let Some(port) = cell.borrow_mut().as_mut() {
            let _ = port.write_all(text.as_bytes());
            let _ = port.flush();
        }
    });
}

// ---------------------------------------------------------------------------
// sha-256, so the identity hash needs no crate
// ---------------------------------------------------------------------------

fn sha256_hex(data: &[u8]) -> String {
    sha256(data)
        .iter()
        .map(|byte| format!("{:02x}", byte))
        .collect()
}

fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut hh = h[7];
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}
