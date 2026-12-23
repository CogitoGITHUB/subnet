//! flags.rs -- USE-style flag resolution (D-022). Pure, no I/O.
//!
//! A package declares named flags with defaults (spec flags field, E-02);
//! one config file sets them globally and per package. Precedence is fixed:
//! spec default < global < per-package. Anything set but not declared is an
//! error, and so are violated conflicts, unsatisfied requires, and
//! non-boolean values (booleans are the only declared type today; a new
//! type means a new flag-spec shape plus a case here). Malformed
//! declarations never reach this module: the flag-spec guard rejects them
//! with kind `spec` at the boundary (E-02).

use std::error::Error;
use std::fmt;

/// A declared flag: its name, its default, the flags it conflicts with and
/// the flags it requires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlagSpec {
    pub name: String,
    pub default: bool,
    pub conflicts: Vec<String>,
    pub requires: Vec<String>,
}

impl FlagSpec {
    pub fn new(name: impl Into<String>, default: bool, conflicts: &[&str], requires: &[&str]) -> Self {
        Self {
            name: name.into(),
            default,
            conflicts: conflicts.iter().map(|name| (*name).to_string()).collect(),
            requires: requires.iter().map(|name| (*name).to_string()).collect(),
        }
    }
}

/// The part of a package specification this module reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spec {
    pub flags: Vec<FlagSpec>,
}

impl Spec {
    pub fn new(flags: Vec<FlagSpec>) -> Self {
        Self { flags }
    }

    pub fn flags(&self) -> &[FlagSpec] {
        &self.flags
    }
}

/// A value set in a config file. Booleans are the only declared flag type
/// today; anything else is kept as its printed form so the error can name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlagValue {
    Bool(bool),
    Other(String),
}

impl FlagValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            FlagValue::Bool(value) => Some(*value),
            FlagValue::Other(_) => None,
        }
    }
}

impl From<bool> for FlagValue {
    fn from(value: bool) -> Self {
        FlagValue::Bool(value)
    }
}

impl fmt::Display for FlagValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FlagValue::Bool(true) => f.write_str("#t"),
            FlagValue::Bool(false) => f.write_str("#f"),
            FlagValue::Other(text) => f.write_str(text),
        }
    }
}

/// A configuration alist: flag name and the value it was set to.
pub type Config = Vec<(String, FlagValue)>;

/// The resolved value of every declared flag, in declaration order.
pub type Resolved = Vec<(String, bool)>;

/// An error raised while reading state, with the fields the caller reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: &'static str,
    pub who: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

impl StateError {
    pub fn new(
        kind: &'static str,
        who: &'static str,
        message: impl Into<String>,
        fields: Vec<(String, String)>,
    ) -> Self {
        Self {
            kind,
            who,
            message: message.into(),
            fields,
        }
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.who, self.message)?;
        for (key, value) in &self.fields {
            write!(f, " [{key}: {value}]")?;
        }
        Ok(())
    }
}

impl Error for StateError {}

// ---------------------------------------------------------------------------
// Resolution (D-022: spec default < global < per-package)

/// The winning value for `name`: per-package first, then global, then the
/// declared default.
///
/// Presence is tested with the lookup itself, never with the value: a set
/// `false` is a real answer, not a miss (treating `false` as missing silently
/// restored the default and broke both disables and the requires check built
/// on them).
fn winning_value(
    declared: &[FlagSpec],
    name: &str,
    global: &Config,
    per_package: &Config,
) -> bool {
    if let Some(value) = assoc(per_package, name) {
        return bool_value(value);
    }
    if let Some(value) = assoc(global, name) {
        return bool_value(value);
    }
    declared
        .iter()
        .find(|flag| flag.name == name)
        .map_or(false, |flag| flag.default)
}

/// Look up a name in a configuration alist.
fn assoc<'a>(cfg: &'a Config, name: &str) -> Option<&'a FlagValue> {
    cfg.iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value)
}

/// Values have already passed `check_types` when resolution runs.
fn bool_value(value: &FlagValue) -> bool {
    value
        .as_bool()
        .expect("flag values are type-checked before resolution")
}

/// Every set name must be declared.
fn check_known(declared: &[FlagSpec], cfg: &Config, whose: &str) -> Result<(), StateError> {
    for (name, _) in cfg {
        if !declared.iter().any(|flag| &flag.name == name) {
            return Err(StateError::new(
                "config",
                "resolve-flags",
                format!("unknown flag for {whose}"),
                vec![("flag".to_string(), name.clone())],
            ));
        }
    }
    Ok(())
}

/// Booleans only: the sole declared type today.
fn check_types(declared: &[FlagSpec], cfg: &Config, whose: &str) -> Result<(), StateError> {
    for (name, value) in cfg {
        if declared.iter().any(|flag| &flag.name == name)
            && !matches!(value, FlagValue::Bool(_))
        {
            return Err(StateError::new(
                "config",
                "resolve-flags",
                format!("flag value for {whose} must be true or false"),
                vec![
                    ("flag".to_string(), name.clone()),
                    ("value".to_string(), value.to_string()),
                ],
            ));
        }
    }
    Ok(())
}

/// Resolve every declared flag, filling defaults for anything unset.
pub fn resolve_flags(
    specification: &Spec,
    global: &Config,
    per_package: &Config,
) -> Result<Resolved, StateError> {
    let declared = specification.flags();

    check_known(declared, global, "global config")?;
    check_known(declared, per_package, "per-package config")?;
    check_types(declared, global, "global config")?;
    check_types(declared, per_package, "per-package config")?;

    let resolved: Resolved = declared
        .iter()
        .map(|flag| {
            (
                flag.name.clone(),
                winning_value(declared, &flag.name, global, per_package),
            )
        })
        .collect();

    check_conflicts(declared, &resolved)?;
    check_requires(declared, &resolved)?;

    Ok(resolved)
}

/// Whether a resolved flag is on; an undeclared name is off.
fn on(resolved: &Resolved, name: &str) -> bool {
    resolved
        .iter()
        .find(|(key, _)| key == name)
        .map_or(false, |(_, value)| *value)
}

/// No conflicting pair may both be on.
fn check_conflicts(declared: &[FlagSpec], resolved: &Resolved) -> Result<(), StateError> {
    for flag in declared {
        if !on(resolved, &flag.name) {
            continue;
        }
        for other in &flag.conflicts {
            if on(resolved, other) {
                return Err(StateError::new(
                    "config",
                    "resolve-flags",
                    "conflicting flags both set",
                    vec![("flags".to_string(), format!("{} {other}", flag.name))],
                ));
            }
        }
    }
    Ok(())
}

/// Every required flag must be on with the flag that requires it.
fn check_requires(declared: &[FlagSpec], resolved: &Resolved) -> Result<(), StateError> {
    for flag in declared {
        if !on(resolved, &flag.name) {
            continue;
        }
        for needed in &flag.requires {
            if !on(resolved, needed) {
                return Err(StateError::new(
                    "config",
                    "resolve-flags",
                    "flag requires an unset flag",
                    vec![
                        ("flag".to_string(), flag.name.clone()),
                        ("needs".to_string(), needed.clone()),
                    ],
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic package declaring three flags with defaults (T-10).
    fn demo_spec() -> Spec {
        Spec::new(vec![
            FlagSpec::new("gui", true, &["minimal"], &["x11"]),
            FlagSpec::new("minimal", false, &[], &[]),
            FlagSpec::new("x11", true, &[], &[]),
        ])
    }

    fn config(pairs: &[(&str, FlagValue)]) -> Config {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.clone()))
            .collect()
    }

    fn bool_config(pairs: &[(&str, bool)]) -> Config {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), FlagValue::Bool(*value)))
            .collect()
    }

    fn resolved(pairs: &[(&str, bool)]) -> Resolved {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_string(), *value))
            .collect()
    }

    fn config_kind(result: Result<Resolved, StateError>) -> Option<&'static str> {
        result.err().map(|error| error.kind)
    }

    // Precedence, one test per level: default, then global, then per-package.
    #[test]
    fn precedence_default_then_global_then_per_package() {
        let spec = demo_spec();
        assert_eq!(
            resolve_flags(&spec, &config(&[]), &config(&[])).unwrap(),
            resolved(&[("gui", true), ("minimal", false), ("x11", true)])
        );
        assert_eq!(
            resolve_flags(&spec, &bool_config(&[("gui", false)]), &config(&[])).unwrap(),
            resolved(&[("gui", false), ("minimal", false), ("x11", true)])
        );
        assert_eq!(
            resolve_flags(
                &spec,
                &bool_config(&[("gui", false)]),
                &bool_config(&[("gui", true)])
            )
            .unwrap(),
            resolved(&[("gui", true), ("minimal", false), ("x11", true)])
        );
    }

    // Unknown names fail on either side, kind `config`.
    #[test]
    fn unknown_names_fail_on_either_side() {
        let spec = demo_spec();
        assert_eq!(
            config_kind(resolve_flags(
                &spec,
                &bool_config(&[("nope", true)]),
                &config(&[])
            )),
            Some("config")
        );
        assert_eq!(
            config_kind(resolve_flags(
                &spec,
                &config(&[]),
                &bool_config(&[("nope", true)])
            )),
            Some("config")
        );
    }

    // gui conflicts with minimal: both on is an error.
    #[test]
    fn conflicting_flags_both_set_fail() {
        let spec = demo_spec();
        assert_eq!(
            config_kind(resolve_flags(
                &spec,
                &bool_config(&[("minimal", true)]),
                &config(&[])
            )),
            Some("config")
        );
    }

    // gui requires x11: gui on with x11 off is an error.
    #[test]
    fn required_flag_unset_fails() {
        let spec = demo_spec();
        assert_eq!(
            config_kind(resolve_flags(
                &spec,
                &bool_config(&[("x11", false)]),
                &config(&[])
            )),
            Some("config")
        );
    }

    // Only booleans are declared types today.
    #[test]
    fn non_boolean_values_fail() {
        let spec = demo_spec();
        assert_eq!(
            config_kind(resolve_flags(
                &spec,
                &config(&[("gui", FlagValue::Other("\"yes\"".to_string()))]),
                &config(&[])
            )),
            Some("config")
        );
    }
}
