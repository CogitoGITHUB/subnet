//! Plan-time destination conflicts.
//!
//! Each spec claims destination paths at plan time; two specs claiming the
//! same path is refused before anything is installed. Nothing here lowers,
//! derives or renders a package.
//!
//! The destination walker mirrors the install lowering: `bin`, `lib`,
//! `include`, `share`, `man` and `libexec` take their second relative path
//! when two strings are given, `copy-tree` takes its destination and
//! `symlink` takes its link. A form's mode and check arguments own nothing.

use std::collections::HashMap;
use std::fmt;

/// A value appearing in an install form.
///
/// Only strings and symbols matter here: a form is headed by a symbol and its
/// string arguments are the paths it names. Every other value is kept as
/// [`Value::Other`], which never claims a destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Str(String),
    Sym(String),
    Other,
}

/// The install section of a spec, as a sequence of forms.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallSpec {
    pub forms: Vec<Vec<Value>>,
}

/// A package spec: a name and the forms of its install section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spec {
    pub name: String,
    pub install: InstallSpec,
}

/// The kind of a state error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A package would activate over another one.
    Activate,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Activate => "activate",
        }
    }
}

/// An error raised by a state check, carrying the fields a caller needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateError {
    pub kind: ErrorKind,
    pub function: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.as_str(), self.message)
    }
}

impl std::error::Error for StateError {}

/// Build the error a state check raises.
pub fn raise_state_error(
    kind: ErrorKind,
    function: &'static str,
    message: String,
    fields: Vec<(String, String)>,
) -> StateError {
    StateError {
        kind,
        function,
        message,
        fields,
    }
}

/// Take the string argument at `index`, refusing a form that lacks it.
fn string_arg(args: &[String], index: usize, kind: &str) -> String {
    match args.get(index) {
        Some(arg) => arg.clone(),
        None => panic!("install form `{kind}` has no string argument at position {index}"),
    }
}

/// The destination rels this spec claims.
pub fn spec_install_dests(spec: &Spec) -> Vec<String> {
    let mut dests = Vec::new();

    for form in &spec.install.forms {
        let Some(Value::Sym(kind)) = form.first() else {
            continue;
        };
        let kind = kind.as_str();
        if !matches!(
            kind,
            "bin" | "lib" | "include" | "share" | "man" | "libexec" | "copy-tree" | "symlink"
        ) {
            continue;
        }

        let args: Vec<String> = form[1..]
            .iter()
            .filter_map(|value| match value {
                Value::Str(arg) => Some(arg.clone()),
                _ => None,
            })
            .collect();

        let dest = match kind {
            "bin" | "lib" | "include" | "share" | "man" | "libexec" => {
                if args.len() >= 2 {
                    args[1].clone()
                } else {
                    string_arg(&args, 0, kind)
                }
            }
            "copy-tree" | "symlink" => string_arg(&args, 1, kind),
            _ => string_arg(&args, 0, kind),
        };
        dests.push(dest);
    }

    dests
}

/// Refuse two specs claiming one destination, naming both packages.
///
/// The error kind is [`ErrorKind::Activate`], with `path`, `owned-by` and
/// `claimed-by` fields.
pub fn check_spec_conflicts(specs: &[Spec]) -> Result<(), StateError> {
    let mut seen: HashMap<String, &str> = HashMap::new();

    for spec in specs {
        let name = spec.name.as_str();
        for dest in spec_install_dests(spec) {
            if let Some(&prior) = seen.get(&dest) {
                return Err(raise_state_error(
                    ErrorKind::Activate,
                    "check-spec-conflicts",
                    format!("path conflict: {prior} and {name} both claim {dest}"),
                    vec![
                        ("path".to_owned(), dest.clone()),
                        ("owned-by".to_owned(), prior.to_owned()),
                        ("claimed-by".to_owned(), name.to_owned()),
                    ],
                ));
            }
            seen.insert(dest, name);
        }
    }

    Ok(())
}

impl From<&crate::spec::spec::Spec> for Spec {
    fn from(spec: &crate::spec::spec::Spec) -> Self {
        use crate::spec::spec::InstallArg;
        let forms = spec
            .install()
            .forms()
            .iter()
            .map(|form| {
                let mut values = vec![Value::Sym(form.kind.clone())];
                for arg in &form.args {
                    match arg {
                        InstallArg::Str(text) => values.push(Value::Str(text.clone())),
                        InstallArg::Num(_) => values.push(Value::Other),
                    }
                }
                values
            })
            .collect();
        Spec {
            name: spec.name().to_string(),
            install: InstallSpec { forms },
        }
    }
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let fields = error.fields.clone();
        let message = error.to_string();
        ExnFailState::new(message, StateKind::Activate, fields, None, Some(Box::new(error)))
    }
}
