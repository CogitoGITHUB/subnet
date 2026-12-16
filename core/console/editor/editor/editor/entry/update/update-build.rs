//! Update build: compile the editor, run the tests, then emit the update
//! report.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Instant, SystemTime};

/// One row of the update report: name, seconds, ok.
#[derive(Clone, Debug)]
pub struct Step {
    pub name: String,
    pub seconds: f64,
    pub ok: bool,
}

/// One test result: name, seconds, ok, extra lines.
#[derive(Clone, Debug)]
pub struct TestResult {
    pub name: String,
    pub seconds: f64,
    pub ok: bool,
    pub lines: Vec<String>,
}

/// The result of a subprocess: its exit code and its combined output.
#[derive(Clone, Debug)]
pub struct CommandResult {
    pub code: i32,
    pub text: String,
}

/// The running test thread and the shared slot it writes its results into.
pub struct TestRun {
    pub handle: JoinHandle<()>,
    pub results: Arc<Mutex<Vec<TestResult>>>,
}

/// The rest of the update system, as the update build uses it.
pub trait UpdateHost {
    fn editor_root(&self) -> Option<&Path>;

    fn emit(&mut self, header: &[String], lines: &[String]);

    fn live(&mut self, message: &str);

    fn capture(&mut self, dir: &Path, program: &Path, args: &[String]) -> CommandResult;

    fn log_step(&mut self, level: u32, name: &str, seconds: f64);

    fn step_line(&self, name: &str, seconds: f64, ok: bool) -> Vec<String>;

    fn start_tests(&mut self, level: u32) -> TestRun;
}

/// The standard host: roots in fields, output on stdout, the log on stderr,
/// subprocesses through `std::process`, and tests on a `std::thread` writing
/// into an `Arc<Mutex<_>>`.
pub struct StdUpdateHost {
    editor_root: Option<PathBuf>,
    out: Box<dyn Write + Send>,
    log: Box<dyn Write + Send>,
    test_runner: fn(u32) -> Vec<TestResult>,
}

fn no_tests(_level: u32) -> Vec<TestResult> {
    Vec::new()
}

impl StdUpdateHost {
    pub fn new() -> Self {
        Self {
            editor_root: None,
            out: Box::new(io::stdout()),
            log: Box::new(io::stderr()),
            test_runner: no_tests,
        }
    }

    pub fn with_editor_root(mut self, editor_root: impl Into<PathBuf>) -> Self {
        self.editor_root = Some(editor_root.into());
        self
    }

    pub fn with_output(mut self, out: Box<dyn Write + Send>) -> Self {
        self.out = out;
        self
    }

    pub fn with_log(mut self, log: Box<dyn Write + Send>) -> Self {
        self.log = log;
        self
    }

    pub fn with_test_runner(mut self, test_runner: fn(u32) -> Vec<TestResult>) -> Self {
        self.test_runner = test_runner;
        self
    }
}

impl UpdateHost for StdUpdateHost {
    fn editor_root(&self) -> Option<&Path> {
        self.editor_root.as_deref()
    }

    fn emit(&mut self, header: &[String], lines: &[String]) {
        let _ = writeln!(self.out, "{}", header.join("  "));
        for line in lines {
            let _ = writeln!(self.out, "{line}");
        }
        let _ = self.out.flush();
    }

    fn live(&mut self, message: &str) {
        let _ = writeln!(self.out, "{message}");
        let _ = self.out.flush();
    }

    fn capture(&mut self, dir: &Path, program: &Path, args: &[String]) -> CommandResult {
        match Command::new(program)
            .args(args.iter().map(String::as_str))
            .current_dir(dir)
            .output()
        {
            Ok(output) => CommandResult {
                code: output.status.code().unwrap_or(1),
                text: output_text(&output),
            },
            Err(error) => CommandResult {
                code: 1,
                text: error.to_string(),
            },
        }
    }

    fn log_step(&mut self, level: u32, name: &str, seconds: f64) {
        let _ = writeln!(self.log, "{level}\t{name}\t{seconds:.3}");
        let _ = self.log.flush();
    }

    fn step_line(&self, name: &str, seconds: f64, ok: bool) -> Vec<String> {
        vec![format!(
            "{name:<24}{seconds:>7.2} s  {}",
            if ok { "ok" } else { "FAIL" }
        )]
    }

    fn start_tests(&mut self, level: u32) -> TestRun {
        let results = Arc::new(Mutex::new(Vec::new()));
        let slot = Arc::clone(&results);
        let runner = self.test_runner;
        let handle = thread::spawn(move || {
            let finished = runner(level);
            if let Ok(mut slot) = slot.lock() {
                *slot = finished;
            }
        });
        TestRun { handle, results }
    }
}

/// The `-j` value for the compile: the environment override, or memory/cores.
pub fn compile_jobs() -> String {
    if let Ok(jobs) = env::var("CONSOLE_COMPILE_JOBS") {
        return jobs;
    }
    let mb = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| mem_available_mb(&text))
        .unwrap_or(3000);
    let cores = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    std::cmp::max(1, std::cmp::min(cores, mb / 3000)).to_string()
}

fn mem_available_mb(text: &str) -> Option<usize> {
    text.lines().find_map(|line| {
        let rest = line.strip_prefix("MemAvailable:")?;
        let kb: usize = rest.trim().split_whitespace().next()?.parse().ok()?;
        Some(kb / 1024)
    })
}

/// The `raco` next to the running executable, or the one on `PATH`.
pub fn raco_path() -> Option<PathBuf> {
    let exe = env::current_exe().ok();
    let exe = exe.and_then(|path| {
        if path.is_absolute() {
            Some(path)
        } else {
            find_executable_path(&path.to_string_lossy())
        }
    });
    if let Some(exe) = &exe {
        if let Some(dir) = exe.parent() {
            let near = dir.join("raco");
            if near.is_file() {
                return Some(near);
            }
        }
    }
    find_executable_path("raco")
}

fn find_executable_path(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

pub fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The build stamp path under the home directory.
pub fn stamp_path() -> PathBuf {
    home_dir().join(".run-build-stamp")
}

/// Whether any `.rkt` source under `editor-root/editor` is newer than the stamp.
pub fn sources_newer(editor_root: &Path) -> bool {
    let stamp = fs::metadata(stamp_path())
        .and_then(|meta| meta.modified())
        .ok();
    let Some(stamp) = stamp else {
        return true;
    };
    any_source_newer(&editor_root.join("editor"), stamp)
}

fn any_source_newer(dir: &Path, stamp: SystemTime) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if path.extension().is_some_and(|ext| ext == OsStr::new("rkt"))
            && meta.modified().is_ok_and(|modified| modified > stamp)
        {
            return true;
        }
        if meta.is_dir() && any_source_newer(&path, stamp) {
            return true;
        }
    }
    false
}

pub fn touch_stamp(path: &Path) -> io::Result<()> {
    fs::write(path, "ok")
}

/// Lines of output that are not blank and not duplicate-registration noise.
pub fn real_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .filter(|line| !line.trim().is_empty() && !line.contains("registered twice"))
        .map(str::to_string)
        .collect()
}

fn secs(start: Instant) -> f64 {
    start.elapsed().as_secs_f64()
}

fn first_n<T: Clone>(items: &[T], n: usize) -> Vec<T> {
    items.iter().take(n).cloned().collect()
}

fn output_text(output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    text
}

/// Compile the editor, run the tests, then emit the update report.
pub fn do_update(level: u32, host: &mut dyn UpdateHost) -> i32 {
    let Some(editor_root) = host.editor_root().map(Path::to_path_buf) else {
        host.emit(
            &["RUNTD UPDATE".to_string(), "RED".to_string()],
            &["the editor folder was not found".to_string()],
        );
        return 1;
    };

    let t_all = Instant::now();
    let raco = raco_path();
    let mut records: Vec<Step> = Vec::new();
    let mut fail_lines: Vec<String> = Vec::new();
    let mut ok = true;

    {
        let t = Instant::now();
        let stale = sources_newer(&editor_root);
        let (code, text) = if !stale {
            (0, String::new())
        } else if let Some(raco) = &raco {
            host.live("compile start");
            let args = vec!["make".to_string(), "-j".to_string(), compile_jobs()];
            let result = host.capture(&editor_root, raco, &args);
            let code = result.code;
            host.live(&format!("compile done code {code}"));
            (code, result.text)
        } else {
            (1, "raco was not found".to_string())
        };

        if stale && code == 0 {
            let _ = touch_stamp(&stamp_path());
        }
        records.push(Step {
            name: "compile".to_string(),
            seconds: secs(t),
            ok: code == 0,
        });
        if code != 0 {
            ok = false;
            fail_lines = first_n(&real_lines(&text), 12);
        }
    }

    let test_run = if ok && level >= 1 {
        Some(host.start_tests(level))
    } else {
        None
    };

    let test_results = match test_run {
        Some(run) => {
            let _ = run.handle.join();
            run.results
                .lock()
                .map(|results| results.clone())
                .unwrap_or_default()
        }
        None => Vec::new(),
    };
    if !test_results.iter().all(|result| result.ok) {
        ok = false;
    }
    for result in &test_results {
        host.log_step(level, &format!("test:{}", result.name), result.seconds);
    }
    let mut test_block = Vec::new();
    for result in &test_results {
        test_block.extend(host.step_line(
            &format!("test:{}", result.name),
            result.seconds,
            result.ok,
        ));
        test_block.extend(result.lines.iter().cloned());
    }

    let total2 = secs(t_all);
    let mut all = records;
    all.push(Step {
        name: "total".to_string(),
        seconds: total2,
        ok,
    });
    let mut lines = Vec::new();
    for row in &all {
        lines.extend(host.step_line(&row.name, row.seconds, row.ok));
    }
    for row in &all {
        if !(row.name == "compile" && row.seconds < 1.0) {
            host.log_step(level, &row.name, row.seconds);
        }
    }

    let mut notes = Vec::new();
    if level == 3 {
        notes.push("timing                  not built yet".to_string());
    }

    let header = vec![
        "RUNTD UPDATE".to_string(),
        format!(
            "LEVEL {level}  {}  {total2} s",
            if ok { "GREEN" } else { "RED" }
        ),
    ];
    let mut body = Vec::new();
    match lines.split_last() {
        Some((last, rest)) => {
            body.extend(rest.iter().cloned());
            body.extend(test_block);
            body.push(last.clone());
        }
        None => {
            body.extend(test_block);
        }
    }
    body.extend(notes);
    body.extend(fail_lines);
    host.emit(&header, &body);

    if ok { 0 } else { 1 }
}
