//! plan-derive -- turns one spec plus its resolved flags into a
//! package-plan, and a whole spec set into plans in deps-first order. It
//! must not lower, render or check spec conflicts.

#![allow(dead_code)]

use std::collections::HashMap;
use std::error::Error;
use std::fmt;

// ---------------------------------------------------------------------------
// Errors (the shape of ../errors/error-type)

/// What a state error is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A spec or its configuration is malformed.
    Config,
    /// A spec set cannot be ordered.
    Resolve,
    /// A plan field is malformed.
    Plan,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ErrorKind::Config => "config",
            ErrorKind::Resolve => "resolve",
            ErrorKind::Plan => "plan",
        })
    }
}

/// An error raised while reading or deriving a package state: its kind,
/// where it happened, what went wrong, and the fields that make it
/// diagnosable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateError {
    pub kind: ErrorKind,
    pub context: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

/// The error the spec code raises (raise-state-error).
pub fn raise_state_error(kind: ErrorKind, context: &str, message: &str) -> StateError {
    StateError::new(kind, context, message)
}

impl StateError {
    pub fn new(kind: ErrorKind, context: impl Into<String>, message: impl Into<String>) -> Self {
        StateError {
            kind,
            context: context.into(),
            message: message.into(),
            fields: Vec::new(),
        }
    }

    pub fn with_field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((name.into(), value.into()));
        self
    }

    pub fn with_fields(mut self, fields: Vec<(String, String)>) -> Self {
        self.fields.extend(fields);
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error in {}: {}", self.kind, self.context, self.message)?;
        for (name, value) in &self.fields {
            write!(f, " [{}: {}]", name, value)?;
        }
        Ok(())
    }
}

impl Error for StateError {}

// ---------------------------------------------------------------------------
// Forms (the datum language specs are written in)

/// One form: a symbol, a string, or a list of forms.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    Symbol(String),
    String(String),
    List(Vec<Form>),
}

impl Form {
    pub fn symbol(name: impl Into<String>) -> Self {
        Form::Symbol(name.into())
    }

    pub fn string(text: impl Into<String>) -> Self {
        Form::String(text.into())
    }

    /// pair? -- a list with at least one element.
    pub fn is_pair(&self) -> bool {
        matches!(self, Form::List(items) if !items.is_empty())
    }

    /// car -- the first element of a pair.
    pub fn car(&self) -> Option<&Form> {
        match self {
            Form::List(items) => items.first(),
            _ => None,
        }
    }

    /// eq? against a symbol name.
    pub fn is_symbol(&self, name: &str) -> bool {
        matches!(self, Form::Symbol(symbol) if symbol == name)
    }
}

impl fmt::Display for Form {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Form::Symbol(name) => f.write_str(name),
            Form::String(text) => write!(f, "{:?}", text),
            Form::List(items) => {
                f.write_str("(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{}", item)?;
                }
                f.write_str(")")
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Versions (the shape of ./version)

/// One package version: dotted numbers and an optional suffix.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Version {
    pub numbers: Vec<u64>,
    pub suffix: Option<String>,
}

impl Version {
    pub fn new(numbers: Vec<u64>, suffix: Option<String>) -> Self {
        Version { numbers, suffix }
    }

    /// Parse "1.2.3-r1" into numbers [1, 2, 3] and suffix "r1".
    pub fn parse(text: &str) -> Self {
        let (numbers_part, suffix) = match text.split_once('-') {
            Some((numbers, suffix)) => (numbers, Some(suffix.to_string())),
            None => (text, None),
        };
        let numbers = numbers_part
            .split('.')
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect();
        Version { numbers, suffix }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let numbers = self
            .numbers
            .iter()
            .map(|number| number.to_string())
            .collect::<Vec<_>>()
            .join(".");
        match &self.suffix {
            Some(suffix) if !suffix.is_empty() => write!(f, "{}-{}", numbers, suffix),
            _ => f.write_str(&numbers),
        }
    }
}

/// ~a of a version.
pub fn version_to_string(version: &Version) -> String {
    version.to_string()
}

// ---------------------------------------------------------------------------
// Specs (the shape of spec.rkt)

/// Where a package's source comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub url: String,
    pub commit: Option<String>,
}

/// The commit a source pins, if any.
pub fn source_commit(source: &Source) -> Option<String> {
    source.commit.clone()
}

/// One declared flag and the value used when nothing overrides it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlagSpec {
    pub name: String,
    pub default: Option<String>,
}

/// One dependency: a package name and the version it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dep {
    pub name: String,
    pub version: Version,
}

/// A package's install spec: the forms that install it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallSpec {
    pub forms: Vec<Form>,
}

/// The forms inside an install spec.
pub fn install_spec_forms(specification: &InstallSpec) -> &[Form] {
    &specification.forms
}

/// One package spec.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spec {
    pub name: String,
    pub slot: Option<String>,
    pub version: Version,
    pub source: Source,
    pub flags: Vec<FlagSpec>,
    pub build: Vec<Form>,
    pub install: InstallSpec,
    pub deps: Vec<Dep>,
}

// ---------------------------------------------------------------------------
// Flag resolution (the shape of flags.rkt)

/// A set of flag values, as name/value pairs.
pub type Config = Vec<(String, String)>;

/// The first value given for a flag, if any.
fn config_get<'a>(config: &'a [(String, String)], name: &str) -> Option<&'a str> {
    config
        .iter()
        .find(|(key, _)| key.as_str() == name)
        .map(|(_, value)| value.as_str())
}

/// Resolve one spec's flags: per-package values win over global ones, which
/// win over the declared defaults.
pub fn resolve_flags(
    specification: &Spec,
    global_config: &Config,
    per_package_config: &Config,
) -> Result<Vec<(String, String)>, StateError> {
    let mut resolved = Vec::with_capacity(specification.flags.len());
    for flag in &specification.flags {
        let value = config_get(per_package_config, &flag.name)
            .or_else(|| config_get(global_config, &flag.name))
            .or(flag.default.as_deref());
        match value {
            Some(value) => resolved.push((flag.name.clone(), value.to_string())),
            None => {
                return Err(raise_state_error(
                    ErrorKind::Config,
                    "resolve-flags",
                    "no value for flag",
                )
                .with_field("spec", specification.name.as_str())
                .with_field("flag", flag.name.as_str()))
            }
        }
    }
    Ok(resolved)
}

// ---------------------------------------------------------------------------
// Ordering (the shape of resolve.rkt)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    New,
    Active,
    Done,
}

struct ResolveState<'a> {
    by_name: HashMap<&'a str, &'a Spec>,
    marks: HashMap<&'a str, Mark>,
    ordered: Vec<Spec>,
    path: Vec<&'a str>,
}

impl<'a> ResolveState<'a> {
    fn visit(&mut self, name: &'a str) -> Result<(), StateError> {
        match self.marks.get(name).copied().unwrap_or(Mark::New) {
            Mark::Done => return Ok(()),
            Mark::Active => {
                let start = self.path.iter().position(|&entry| entry == name).unwrap_or(0);
                let mut cycle: Vec<String> = self.path[start..]
                    .iter()
                    .map(|entry| (*entry).to_string())
                    .collect();
                cycle.push(name.to_string());
                return Err(raise_state_error(
                    ErrorKind::Resolve,
                    "resolve",
                    "dependency cycle",
                )
                .with_field("cycle", cycle.join(" -> ")));
            }
            Mark::New => {}
        }

        let specification: &'a Spec = match self.by_name.get(name) {
            Some(specification) => *specification,
            None => {
                return Err(
                    raise_state_error(ErrorKind::Resolve, "resolve", "missing provider")
                        .with_field("spec", name),
                )
            }
        };

        self.marks.insert(name, Mark::Active);
        self.path.push(name);
        for dep in &specification.deps {
            let dep_spec: &'a Spec = match self.by_name.get(dep.name.as_str()) {
                Some(dep_spec) => *dep_spec,
                None => {
                    return Err(raise_state_error(
                        ErrorKind::Resolve,
                        "resolve",
                        "missing provider",
                    )
                    .with_field(
                        "dependency",
                        format!("{} {}", dep.name, version_to_string(&dep.version)),
                    )
                    .with_field("spec", specification.name.as_str()))
                }
            };
            self.visit(dep_spec.name.as_str())?;
        }
        self.path.pop();
        self.marks.insert(name, Mark::Done);
        self.ordered.push(specification.clone());
        Ok(())
    }
}

/// Specs in deps-first order: every dependency comes before the spec that
/// needs it. A dependency with no provider and a dependency cycle are both
/// errors.
pub fn resolve<'a>(specifications: &'a [Spec], roots: &'a [Spec]) -> Result<Vec<Spec>, StateError> {
    let mut by_name: HashMap<&'a str, &'a Spec> = HashMap::new();
    for specification in specifications {
        by_name
            .entry(specification.name.as_str())
            .or_insert(specification);
    }
    let mut state = ResolveState {
        by_name,
        marks: HashMap::new(),
        ordered: Vec::new(),
        path: Vec::new(),
    };
    for root in roots {
        state.visit(root.name.as_str())?;
    }
    Ok(state.ordered)
}

// ---------------------------------------------------------------------------
// Plans (the shape of plan-actions.rkt)

/// One package's plan: everything needed to build, install and check it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackagePlan {
    pub name: String,
    pub slot: Option<String>,
    pub version: Version,
    pub source_commit: Option<String>,
    pub flags: Vec<(String, String)>,
    pub deps: Vec<String>,
    pub build: Vec<Form>,
    pub install: InstallSpec,
    pub check_form: Option<Form>,
    pub state: String,
    pub input_hash: String,
}

impl PackagePlan {
    /// Build a plan whose input hash is still the "pending" placeholder.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        name: String,
        slot: Option<String>,
        version: Version,
        source_commit: Option<String>,
        flags: Vec<(String, String)>,
        deps: Vec<String>,
        build: Vec<Form>,
        install: InstallSpec,
        check_form: Option<Form>,
        state: String,
    ) -> Self {
        PackagePlan {
            name,
            slot,
            version,
            source_commit,
            flags,
            deps,
            build,
            install,
            check_form,
            state,
            input_hash: String::from("pending"),
        }
    }
}

/// The field guard the action structs use, named here too so a reader
/// looking for plan-field checks finds it in the file that reasons about
/// plan fields.
pub fn check_string_fields(
    who: &str,
    fields: &[(String, Form)],
) -> Result<Vec<(String, String)>, StateError> {
    let mut checked = Vec::with_capacity(fields.len());
    for (name, value) in fields {
        match value {
            Form::String(text) => checked.push((name.clone(), text.clone())),
            other => {
                return Err(
                    raise_state_error(ErrorKind::Plan, who, "field must be a string")
                        .with_field(name.as_str(), other.to_string()),
                )
            }
        }
    }
    Ok(checked)
}

// ---------------------------------------------------------------------------
// Hashing helpers
//
// One spec becomes one plan, and the hash says whether two derivations
// of the same spec agree.

/// A canonical rendering of a plan: two derivations of the same spec render
/// the same string. The input hash itself is left out, since it is what this
/// rendering feeds.
pub fn package_plan_canonical(plan: &PackagePlan) -> String {
    fn field(out: &mut String, label: &str, value: &str) {
        out.push_str(label);
        out.push(':');
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push('\n');
    }

    let mut out = String::new();
    field(&mut out, "name", &plan.name);
    field(&mut out, "slot", plan.slot.as_deref().unwrap_or(""));
    field(&mut out, "version", &version_to_string(&plan.version));
    field(
        &mut out,
        "source-commit",
        plan.source_commit.as_deref().unwrap_or(""),
    );
    for (name, value) in &plan.flags {
        field(&mut out, "flag", &format!("{}={}", name, value));
    }
    for dep in &plan.deps {
        field(&mut out, "dep", dep);
    }
    for form in &plan.build {
        field(&mut out, "build", &form.to_string());
    }
    for form in install_spec_forms(&plan.install) {
        field(&mut out, "install", &form.to_string());
    }
    match &plan.check_form {
        Some(form) => field(&mut out, "check", &form.to_string()),
        None => field(&mut out, "check", ""),
    }
    field(&mut out, "state", &plan.state);
    out
}

/// The lowercase hex SHA-1 of a string.
pub fn string_sha1hex(text: &str) -> String {
    sha1_hex(text.as_bytes())
}

fn sha1_hex(data: &[u8]) -> String {
    let mut state: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    let mut message = data.to_vec();
    let bit_length = (data.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_length.to_be_bytes());

    for chunk in message.chunks_exact(64) {
        let mut words = [0u32; 80];
        for (index, word) in words.iter_mut().take(16).enumerate() {
            let offset = index * 4;
            *word = u32::from_be_bytes([
                chunk[offset],
                chunk[offset + 1],
                chunk[offset + 2],
                chunk[offset + 3],
            ]);
        }
        for index in 16..80 {
            words[index] = (words[index - 3]
                ^ words[index - 8]
                ^ words[index - 14]
                ^ words[index - 16])
                .rotate_left(1);
        }

        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        for (index, word) in words.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }

    state
        .iter()
        .map(|word| format!("{:08x}", *word))
        .collect::<Vec<_>>()
        .join("")
}

// ---------------------------------------------------------------------------
// Derivation (spec + resolved flags + dep identities -> package-plan)

/// spec, resolved flags, dep identities -> package-plan, one package.
///
/// The flags must cover exactly the declared names (a resolution from
/// another spec is caller error, kind `config`); dep identities arrive as
/// "name version" strings from the caller and are sorted here.
pub fn derive_package_plan(
    specification: &Spec,
    resolved: &[(String, String)],
    dep_identities: &[String],
) -> Result<PackagePlan, StateError> {
    let declared_names: Vec<&str> = specification
        .flags
        .iter()
        .map(|flag| flag.name.as_str())
        .collect();
    let given_names: Vec<&str> = resolved.iter().map(|(name, _)| name.as_str()).collect();
    let same_names =
        declared_names.len() == given_names.len() && given_names.iter().all(|name| declared_names.contains(name));
    if !same_names {
        return Err(raise_state_error(
            ErrorKind::Config,
            "derive-package-plan",
            "flags do not match declared",
        )
        .with_field("spec", specification.name.as_str()));
    }

    let forms = install_spec_forms(&specification.install);
    let check_form = forms
        .iter()
        .find(|form| form.is_pair() && form.car().map_or(false, |head| head.is_symbol("check")))
        .cloned();
    let mut deps = dep_identities.to_vec();
    deps.sort();

    let mut proto = PackagePlan::new(
        specification.name.clone(),
        specification.slot.clone(),
        specification.version.clone(),
        source_commit(&specification.source),
        resolved.to_vec(),
        deps,
        specification.build.clone(),
        specification.install.clone(),
        check_form,
        String::from("pending"),
    );
    proto.input_hash = string_sha1hex(&package_plan_canonical(&proto));
    Ok(proto)
}

/// (listof spec) (listof cons) (listof cons) -> (listof package-plan), in
/// deps-first order via resolve: missing providers and cycles raise kind
/// `resolve` there; flag problems raise kind `config` in resolve_flags.
pub fn derive_plans(
    specifications: &[Spec],
    global_config: &Config,
    per_package_config: &Config,
) -> Result<Vec<PackagePlan>, StateError> {
    let ordered = resolve(specifications, specifications)?;
    let mut plans = Vec::with_capacity(ordered.len());
    for specification in &ordered {
        let resolved = resolve_flags(specification, global_config, per_package_config)?;
        let dep_identities: Vec<String> = specification
            .deps
            .iter()
            .map(|dep| format!("{} {}", dep.name, version_to_string(&dep.version)))
            .collect();
        plans.push(derive_package_plan(
            specification,
            &resolved,
            &dep_identities,
        )?);
    }
    Ok(plans)
}

impl crate::spec::plan_actions::PackagePlanView for PackagePlan {
    fn package_plan_name(&self) -> &str {
        &self.name
    }

    fn package_plan_slot(&self) -> &str {
        self.slot.as_deref().unwrap_or("")
    }

    fn package_plan_input_hash(&self) -> &str {
        &self.input_hash
    }
}

// ---------------------------------------------------------------------------
// The full spec from spec::spec, in this module's value shapes

fn form_from_build_arg(arg: &crate::spec::spec::BuildArg) -> Form {
    use crate::spec::spec::BuildArg;
    match arg {
        BuildArg::Str(text) => Form::String(text.clone()),
        BuildArg::List(items) => Form::List(items.iter().map(form_from_build_arg).collect()),
    }
}

fn form_from_install_form(form: &crate::spec::spec::InstallForm) -> Form {
    use crate::spec::spec::InstallArg;
    let mut items = vec![Form::Symbol(form.kind.clone())];
    for arg in &form.args {
        items.push(match arg {
            InstallArg::Str(text) => Form::String(text.clone()),
            InstallArg::Num(number) => Form::Symbol(number.to_string()),
        });
    }
    Form::List(items)
}

/// Turn the full spec into the shape this module derives from.
pub fn spec_from_full(specification: &crate::spec::spec::Spec) -> Spec {
    let source = plan_source(specification.source());
    let flags = specification
        .flags()
        .iter()
        .map(|flag| FlagSpec {
            name: flag.name().to_string(),
            default: Some(if flag.default() {
                "true".to_string()
            } else {
                "false".to_string()
            }),
        })
        .collect();
    let build = specification
        .build()
        .iter()
        .map(|step| {
            let mut items = vec![Form::Symbol(step.name().to_string())];
            items.extend(step.args().iter().map(form_from_build_arg));
            Form::List(items)
        })
        .collect();
    let install = InstallSpec {
        forms: specification
            .install()
            .forms()
            .iter()
            .map(form_from_install_form)
            .collect(),
    };
    let deps = specification
        .deps()
        .iter()
        .map(|dep| Dep {
            name: dep.name().to_string(),
            version: Version::parse(dep.version().as_str()),
        })
        .collect();
    Spec {
        name: specification.name().to_string(),
        slot: Some(specification.slot().to_string()),
        version: Version::parse(specification.version().as_str()),
        source,
        flags,
        build,
        install,
        deps,
    }
}

fn plan_source(source: &crate::spec::spec::SpecSource) -> Source {
    Source {
        url: crate::spec::spec::source_url(source),
        commit: crate::spec::spec::source_commit(source).map(str::to_string),
    }
}

/// Derive plans for the full spec type, the adapter the rest of the tree
/// calls through `spec::plan`.
pub fn derive_plans_for_specs(
    specifications: &[crate::spec::spec::Spec],
    global_config: &Config,
    per_package_config: &Config,
) -> Result<Vec<PackagePlan>, StateError> {
    let converted: Vec<Spec> = specifications.iter().map(spec_from_full).collect();
    derive_plans(&converted, global_config, per_package_config)
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = match error.kind {
            ErrorKind::Config => StateKind::Config,
            ErrorKind::Resolve => StateKind::Resolve,
            ErrorKind::Plan => StateKind::Spec,
        };
        let message = error.to_string();
        ExnFailState::new(message, kind, error.fields.clone(), None, Some(Box::new(error)))
    }
}
