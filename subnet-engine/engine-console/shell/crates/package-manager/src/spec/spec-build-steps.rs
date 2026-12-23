// spec-build-steps.rs -- how a package is built and where it lands:
// the closed step vocabulary, each step's required keys, and the
// (prefix ...) install forms. No I/O; syntax arrives already read.

use std::fmt;

// ---------------------------------------------------------------------------
// Syntax and datum values

/// A read syntax object. Datums are represented with the same shape, so
/// `syntax_to_datum` is a clone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Syntax {
    Symbol(String),
    Keyword(String),
    Str(String),
    Integer(i64),
    List(Vec<Syntax>),
}

impl Syntax {
    pub fn as_list(&self) -> Option<&[Syntax]> {
        match self {
            Syntax::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_symbol(&self) -> Option<&str> {
        match self {
            Syntax::Symbol(name) => Some(name),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Syntax::Str(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Syntax::Integer(value) => Some(*value),
            _ => None,
        }
    }
}

fn syntax_to_list(s: &Syntax) -> Option<&[Syntax]> {
    s.as_list()
}

fn syntax_to_datum(s: &Syntax) -> Syntax {
    s.clone()
}

fn symbol_p(s: &Syntax) -> bool {
    matches!(s, Syntax::Symbol(_))
}

fn string_p(s: &Syntax) -> bool {
    matches!(s, Syntax::Str(_))
}

fn exact_integer_p(s: &Syntax) -> bool {
    matches!(s, Syntax::Integer(_))
}

fn symbol_name(s: &Syntax) -> Option<&str> {
    s.as_symbol()
}

fn string_value(s: &Syntax) -> Option<&str> {
    s.as_str()
}

fn is_keyword(s: &Syntax, keyword: &str) -> bool {
    matches!(s, Syntax::Keyword(name) if name == keyword)
}

// ---------------------------------------------------------------------------
// Errors

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityRule {
    PathEscape,
    InstallMode,
}

pub const RULE_PATH_ESCAPE: SecurityRule = SecurityRule::PathEscape;
pub const RULE_INSTALL_MODE: SecurityRule = SecurityRule::InstallMode;

pub fn security_rule_id(rule: SecurityRule) -> &'static str {
    match rule {
        SecurityRule::PathEscape => "path-escape",
        SecurityRule::InstallMode => "install-mode",
    }
}

pub fn install_mode_allowed(mode: i64) -> bool {
    matches!(mode, 0o755 | 0o644)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecError {
    pub message: String,
    pub form: Option<Syntax>,
    pub rule: Option<SecurityRule>,
}

impl SpecError {
    pub fn new(form: &Syntax, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            form: Some(form.clone()),
            rule: None,
        }
    }

    pub fn with_rule(form: &Syntax, message: impl Into<String>, rule: SecurityRule) -> Self {
        Self {
            message: message.into(),
            form: Some(form.clone()),
            rule: Some(rule),
        }
    }
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SpecError {}

pub type SpecResult<T> = Result<T, SpecError>;

fn fail<T>(form: &Syntax, message: impl Into<String>) -> SpecResult<T> {
    Err(SpecError::new(form, message))
}

fn fail_rule<T>(form: &Syntax, message: impl Into<String>, rule: SecurityRule) -> SpecResult<T> {
    Err(SpecError::with_rule(form, message, rule))
}

// ---------------------------------------------------------------------------
// The closed step vocabulary

/// Closed build vocabulary, alphabetical: the unknown-step hint prints this
/// list verbatim.
pub const VALID_STEPS: &[&str] = &[
    "cmake-build",
    "cmake-configure",
    "cmake-install",
    "configure",
    "copy",
    "make",
    "make-info",
    "cargo",
    "run",
];

pub const KEY_TARGETS: &str = "#:targets";
pub const KEY_SRCDIR: &str = "#:srcdir";
pub const KEY_BUILDDIR: &str = "#:builddir";
pub const KEY_ARGV: &str = "#:argv";

const MAKE_KEYS: &[&str] = &[KEY_TARGETS];
const CMAKE_CONFIGURE_KEYS: &[&str] = &[KEY_SRCDIR, KEY_BUILDDIR];
const CMAKE_BUILD_KEYS: &[&str] = &[KEY_BUILDDIR];
const CMAKE_INSTALL_KEYS: &[&str] = &[KEY_BUILDDIR];
const RUN_KEYS: &[&str] = &[KEY_ARGV];
const NO_KEYS: &[&str] = &[];

/// Closed build vocabulary membership.
pub fn valid_build_step(step: &str) -> bool {
    VALID_STEPS.contains(&step)
}

/// Required keys for typed steps. Plain-data steps (`configure`, `cargo`,
/// `make-info`, `copy`) take any data args.
pub fn step_required_keys(step: &str) -> &'static [&'static str] {
    match step {
        "make" => MAKE_KEYS,
        "cmake-configure" => CMAKE_CONFIGURE_KEYS,
        "cmake-build" => CMAKE_BUILD_KEYS,
        "cmake-install" => CMAKE_INSTALL_KEYS,
        "run" => RUN_KEYS,
        _ => NO_KEYS,
    }
}

// ---------------------------------------------------------------------------
// Build steps

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildStep {
    pub name: String,
    pub args: Vec<Syntax>,
}

fn build_step(name: &str, args: Vec<Syntax>) -> BuildStep {
    BuildStep {
        name: name.to_string(),
        args,
    }
}

/// Return the arguments of a `(name ...)` field form.
fn field_args<'a>(form: &'a Syntax, min_args: usize, name: &str) -> SpecResult<&'a [Syntax]> {
    let Some(parts) = syntax_to_list(form) else {
        return fail(form, format!("expected a ({name} ...) form"));
    };
    let Some(head) = parts.first() else {
        return fail(form, format!("expected a ({name} ...) form"));
    };
    if symbol_name(head) != Some(name) {
        return fail(form, format!("expected a ({name} ...) form"));
    }
    let args = &parts[1..];
    if args.len() < min_args {
        return fail(
            form,
            format!("{name} needs at least {min_args} argument(s)"),
        );
    }
    Ok(args)
}

/// `(steps STEP ...)` with any step count.
pub fn read_build(form: &Syntax) -> SpecResult<Vec<BuildStep>> {
    let args = field_args(form, 1, "build")?;
    let Some(steps_form) = args.first() else {
        return fail(form, "build must be (steps STEP ...)");
    };
    let Some(wrap) = syntax_to_list(steps_form) else {
        return fail(steps_form, "build must be (steps STEP ...)");
    };
    if wrap.is_empty() || symbol_name(&wrap[0]) != Some("steps") {
        return fail(steps_form, "build must be (steps STEP ...)");
    }
    wrap[1..].iter().map(read_one_step).collect()
}

/// One `(NAME ARG ...)` datum.
fn read_one_step(s: &Syntax) -> SpecResult<BuildStep> {
    let Some(parts) = syntax_to_list(s) else {
        return fail(s, "step must be (NAME ARG ...)");
    };
    let Some(head) = parts.first() else {
        return fail(s, "step must be (NAME ARG ...)");
    };
    let Some(step_name) = symbol_name(head) else {
        return fail(s, "step must be (NAME ARG ...)");
    };
    read_named_step(s, step_name)
}

/// Vocabulary and required keys.
fn read_named_step(s: &Syntax, step_name: &str) -> SpecResult<BuildStep> {
    if !valid_build_step(step_name) {
        return fail(
            s,
            format!(
                "unknown build step '{step_name} (valid: {})",
                VALID_STEPS.join(" ")
            ),
        );
    }
    read_step_args(s, step_name, step_required_keys(step_name))
}

/// Required keys present.
fn read_step_args(s: &Syntax, step_name: &str, need: &[&str]) -> SpecResult<BuildStep> {
    let Some(parts) = syntax_to_list(s) else {
        return fail(s, "step must be (NAME ARG ...)");
    };
    let data: Vec<Syntax> = parts[1..].iter().map(syntax_to_datum).collect();
    for keyword in need {
        if !data.iter().any(|datum| is_keyword(datum, keyword)) {
            return fail(s, format!("step '{step_name} needs {keyword}"));
        }
    }
    Ok(build_step(step_name, data))
}

// ---------------------------------------------------------------------------
// Install forms

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallKind {
    Prefix,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallSpec {
    pub kind: InstallKind,
    pub forms: Vec<Syntax>,
}

fn install_spec(kind: InstallKind, forms: Vec<Syntax>) -> InstallSpec {
    InstallSpec { kind, forms }
}

/// `(prefix FORM ...)` with kind-checked forms.
pub fn read_install(form: &Syntax) -> SpecResult<InstallSpec> {
    let args = field_args(form, 1, "install")?;
    let Some(install_form) = args.first() else {
        return fail(form, "install must be (prefix ...)");
    };
    let Some(inner) = syntax_to_list(install_form) else {
        return fail(install_form, "install must be (prefix ...)");
    };
    if inner.is_empty() || symbol_name(&inner[0]) != Some("prefix") {
        return fail(install_form, "install must be (prefix ...)");
    }
    read_install_forms(install_form, &inner[1..])
}

/// DST stays inside the prefix (no absolute path, no `..`).
pub fn prefix_confined(p: &str) -> bool {
    !p.is_empty() && !p.starts_with('/') && !p.split('/').any(|part| part == "..")
}

/// Confined DST or a located error.
fn confine_dst(stx: &Syntax, p: &str) -> SpecResult<String> {
    if !prefix_confined(p) {
        return fail_rule(
            stx,
            format!(
                "[{}] install path '{} escapes the prefix",
                security_rule_id(RULE_PATH_ESCAPE),
                p
            ),
            RULE_PATH_ESCAPE,
        );
    }
    Ok(p.to_string())
}

/// One check form at most.
fn read_install_forms(_form: &Syntax, forms: &[Syntax]) -> SpecResult<InstallSpec> {
    let mut seen_check = false;
    let mut datums = Vec::with_capacity(forms.len());

    for f in forms {
        let Some(parts) = syntax_to_list(f) else {
            return fail(f, "install forms must be a list of lists");
        };
        let Some(head_syntax) = parts.first() else {
            return fail(f, "install forms must be a list of lists");
        };
        let Some(head) = symbol_name(head_syntax) else {
            return fail(f, "install forms must be a list of lists");
        };
        let args: Vec<Syntax> = parts[1..].iter().map(syntax_to_datum).collect();

        match head {
            "bin" | "lib" | "include" | "share" | "man" | "libexec" => {
                if !(1..=2).contains(&args.len()) || !args.iter().all(string_p) {
                    return fail(f, "install kind takes one or two paths");
                }
                let Some(last) = args.last() else {
                    return fail(f, "install kind takes one or two paths");
                };
                let Some(path) = string_value(last) else {
                    return fail(f, "install kind takes one or two paths");
                };
                confine_dst(f, path)?;
            }
            "copy-tree" | "symlink" => {
                if args.len() != 2 || !args.iter().all(string_p) {
                    return fail(f, "install kind takes two paths");
                }
                let Some(first) = string_value(&args[0]) else {
                    return fail(f, "install kind takes two paths");
                };
                let Some(second) = string_value(&args[1]) else {
                    return fail(f, "install kind takes two paths");
                };
                confine_dst(f, if head == "copy-tree" { second } else { first })?;
                if head == "symlink" {
                    confine_dst(f, second)?;
                }
            }
            "mode" => {
                if args.len() != 2 || !string_p(&args[0]) || !exact_integer_p(&args[1]) {
                    return fail(f, "mode takes a path and an exact integer");
                }
                let Some(path) = string_value(&args[0]) else {
                    return fail(f, "mode takes a path and an exact integer");
                };
                confine_dst(f, path)?;
                let Some(mode) = args[1].as_integer() else {
                    return fail(f, "mode takes a path and an exact integer");
                };
                if !install_mode_allowed(mode) {
                    return fail_rule(
                        f,
                        format!(
                            "[{}] mode {} refused; state writes only 755 and 644",
                            security_rule_id(RULE_INSTALL_MODE),
                            mode
                        ),
                        RULE_INSTALL_MODE,
                    );
                }
            }
            "check" => {
                if seen_check {
                    return fail(f, "only one check form per install");
                }
                seen_check = true;
                if args.is_empty() || !args.iter().all(string_p) {
                    return fail(f, "check takes a program and args");
                }
            }
            _ => return fail(f, format!("unknown install form '{head}")),
        }

        datums.push(syntax_to_datum(f));
    }

    Ok(install_spec(InstallKind::Prefix, datums))
}
