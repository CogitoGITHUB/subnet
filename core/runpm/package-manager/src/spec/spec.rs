//! spec.rs -- package spec structs and data predicates. Pure, no I/O.
//! Deep shape checks live in spec_read; guards here keep type-level
//! promises so an invalid value cannot exist (M-10).

use std::fmt;
use std::str::FromStr;

// ---------------------------------------------------------------------------
// Shared value types
//
// The pieces this module uses for errors, versions and git ids. They stay
// here so the module stands on its own, with the same names.

/// A failed guard: the module that rejected the value, the kind of value,
/// what was wrong and the offending fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateError {
    pub context: String,
    pub kind: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

impl StateError {
    pub fn new(context: &str, kind: &str, message: &str, fields: Vec<(String, String)>) -> Self {
        Self {
            context: context.to_owned(),
            kind: kind.to_owned(),
            message: message.to_owned(),
            fields,
        }
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.context, self.kind, self.message)?;
        let mut fields = self.fields.iter();
        if let Some((key, value)) = fields.next() {
            write!(f, " ({key} {value}")?;
            for (key, value) in fields {
                write!(f, ", {key} {value}")?;
            }
            write!(f, ")")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Fail a guard: it never returns `Ok`, so a check can `return` it from any
/// function returning `Result<T, StateError>`.
pub fn raise_state_error<T>(
    context: &str,
    kind: &str,
    message: &str,
    fields: Vec<(String, String)>,
) -> Result<T, StateError> {
    Err(StateError::new(context, kind, message, fields))
}

/// The `#:fields` entry naming the offending value.
fn value_field(value: impl fmt::Display) -> (String, String) {
    ("value".to_owned(), value.to_string())
}

/// A package version (D-007). Versions match exactly, so the type only keeps
/// the token; the deep shape is checked where versions are read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version(String);

impl Version {
    pub fn new(value: impl Into<String>) -> Result<Self, StateError> {
        let value = value.into();
        if is_version(&value) {
            Ok(Self(value))
        } else {
            raise_state_error("version", "version", "not a version", vec![value_field(&value)])
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for Version {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl FromStr for Version {
    type Err = StateError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new(s)
    }
}

/// any -> boolean: a version is a nonempty token.
pub fn is_version(value: &str) -> bool {
    !value.is_empty()
}

/// any -> boolean: a full commit id, 40 or 64 lowercase hex digits.
pub fn is_git_id(value: &str) -> bool {
    (value.len() == 40 || value.len() == 64)
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

// ---------------------------------------------------------------------------
// Names (D-8)

/// any -> boolean: `[a-z0-9][a-z0-9-]*`, the shape of a package name.
pub fn package_name(value: &str) -> bool {
    is_package_name(value)
}

/// any -> boolean: a slot stream name (D-023).
pub fn slot_name(value: &str) -> bool {
    is_slot_name(value)
}

/// any -> boolean: `[a-z0-9][a-z0-9-]*`, the shape of a package name.
pub fn is_package_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// any -> boolean: a slot stream name (D-023), letters, digits, dot,
/// underscore and dash, never empty. Dots let a slot track a version stream
/// like "5.5", which D-8 names forbid.
pub fn is_slot_name(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

// ---------------------------------------------------------------------------
// Data

/// Plain data in a form list: the subset of Racket values spec_read gives a
/// deep shape to, symbols, strings, booleans, integers and nested lists.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Datum {
    Symbol(String),
    String(String),
    Bool(bool),
    Integer(i64),
    List(Vec<Datum>),
}

impl fmt::Display for Datum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Symbol(symbol) => f.write_str(symbol),
            Self::String(string) => write!(f, "{string:?}"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Integer(value) => write!(f, "{value}"),
            Self::List(items) => {
                f.write_str("(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str(")")
            }
        }
    }
}

/// A git source: a git URL plus the full commit it is pinned to (D-006).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Source {
    /// Git URL; the scheme is checked in spec_read.
    url: String,
    /// Full commit id, 40 or 64 lowercase hex.
    commit: String,
}

impl Source {
    pub fn new(url: impl Into<String>, commit: impl Into<String>) -> Result<Self, StateError> {
        let url = url.into();
        if url.is_empty() {
            return raise_state_error(
                "spec",
                "source",
                "url must be a nonempty string",
                vec![value_field(&url)],
            );
        }
        let commit = commit.into();
        if !is_git_id(&commit) {
            return raise_state_error(
                "spec",
                "source",
                "not a commit id",
                vec![value_field(&commit)],
            );
        }
        Ok(Self { url, commit })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }
}

/// A source that is a folder on this machine, with no upstream.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalSource {
    /// A folder on this machine that is the source.
    path: String,
}

impl LocalSource {
    pub fn new(path: impl Into<String>) -> Result<Self, StateError> {
        let path = path.into();
        if path.is_empty() {
            return raise_state_error(
                "spec",
                "local-source",
                "path must be a nonempty string",
                vec![value_field(format!("{path:?}"))],
            );
        }
        Ok(Self { path })
    }

    pub fn path(&self) -> &str {
        &self.path
    }
}

/// Either kind of source a spec accepts: a git source or a local folder.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SpecSource {
    Git(Source),
    Url(String),
    Local(LocalSource),
}

impl SpecSource {
    pub fn is_git(&self) -> bool {
        matches!(self, Self::Git(_))
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Self::Local(_))
    }
}

impl From<Source> for SpecSource {
    fn from(source: Source) -> Self {
        Self::Git(source)
    }
}

impl From<LocalSource> for SpecSource {
    fn from(source: LocalSource) -> Self {
        Self::Local(source)
    }
}

/// The package name of a spec.
pub fn spec_name(spec: &Spec) -> &str {
    spec.spec_name()
}

/// The exact version of a spec.
pub fn spec_version(spec: &Spec) -> &Version {
    spec.spec_version()
}

/// The source of a spec.
pub fn spec_source(spec: &Spec) -> &SpecSource {
    spec.spec_source()
}

/// Where a source is fetched from. A local folder is named `local:` so
/// callers can tell it from a git URL without another argument.
pub fn source_url(source: &SpecSource) -> String {
    match source {
        SpecSource::Git(source) => source.url().to_string(),
        SpecSource::Url(url) => url.clone(),
        SpecSource::Local(source) => format!("local:{}", source.path()),
    }
}

/// The exact commit a git source is pinned to; a local folder has none.
pub fn source_commit(source: &SpecSource) -> Option<&str> {
    match source {
        SpecSource::Git(source) => Some(source.commit()),
        SpecSource::Url(_) | SpecSource::Local(_) => None,
    }
}

/// One dependency edge: a package name plus the exact version to match
/// (D-007).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Dep {
    /// The depended-on package.
    name: String,
    /// Exact match only (D-007); the version type guarantees a version.
    version: Version,
}

impl Dep {
    pub fn new(name: impl Into<String>, version: Version) -> Result<Self, StateError> {
        let name = name.into();
        if !is_package_name(&name) {
            return raise_state_error(
                "spec",
                "dep",
                "bad dependency name",
                vec![value_field(&name)],
            );
        }
        Ok(Self { name, version })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> &Version {
        &self.version
    }
}

/// One build-step argument: a string, or a nested list of them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BuildArg {
    Str(String),
    List(Vec<BuildArg>),
}

/// One install-form argument: a string, or an exact integer such as a mode.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum InstallArg {
    Str(String),
    Num(u32),
}

/// One install form: its kind and its arguments.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InstallForm {
    pub kind: String,
    pub args: Vec<InstallArg>,
}

/// One data build step; the step vocabulary is closed and checked in
/// spec_read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BuildStep {
    /// Step name, a symbol from the closed vocabulary.
    name: String,
    /// Plain data only.
    args: Vec<BuildArg>,
}

impl BuildStep {
    pub fn new(name: impl Into<String>, args: Vec<BuildArg>) -> Self {
        Self {
            name: name.into(),
            args,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn args(&self) -> &[BuildArg] {
        &self.args
    }
}

/// Where an install form puts files. v1 has one target, the versioned
/// prefix directory; a new target is a new variant plus a form validator
/// and backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InstallTarget {
    Prefix,
}

impl InstallTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prefix => "prefix",
        }
    }
}

/// A target plus the install forms for it, kind-checked in spec_read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InstallSpec {
    target: InstallTarget,
    /// Install forms, validated in spec_read.
    forms: Vec<InstallForm>,
}

impl InstallSpec {
    pub fn new(target: InstallTarget, forms: Vec<InstallForm>) -> Self {
        Self { target, forms }
    }

    pub fn target(&self) -> InstallTarget {
        self.target
    }

    pub fn forms(&self) -> &[InstallForm] {
        &self.forms
    }
}

/// A named variant with the field forms it overrides.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VariantSpec {
    /// The variant, picked by name at plan time.
    name: String,
    /// Field forms, validated in spec_read.
    overrides: Vec<Datum>,
}

impl VariantSpec {
    pub fn new(name: impl Into<String>, overrides: Vec<Datum>) -> Self {
        Self {
            name: name.into(),
            overrides,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn overrides(&self) -> &[Datum] {
        &self.overrides
    }
}

/// Field forms applied only when a condition holds.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WhenSpec {
    /// `(platform OS)` or `(feature NAME)`.
    cond: Vec<Datum>,
    /// Field forms applied when the condition holds.
    fields: Vec<Datum>,
}

impl WhenSpec {
    pub fn new(cond: Vec<Datum>, fields: Vec<Datum>) -> Self {
        Self { cond, fields }
    }

    pub fn cond(&self) -> &[Datum] {
        &self.cond
    }

    pub fn fields(&self) -> &[Datum] {
        &self.fields
    }
}

/// A USE-style flag declaration (D-022). Resolving it against the config
/// lives in flags (E-03); this only says the declaration itself is sound.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FlagSpec {
    /// Flag vocabulary of this package (D-8).
    name: String,
    /// Spec default; the config may override it (D-022).
    default: bool,
    /// One-line description.
    doc: String,
    /// Never enabled together (checked in E-03).
    conflicts: Vec<String>,
    /// Must be enabled too (checked in E-03).
    requires: Vec<String>,
}

impl FlagSpec {
    pub fn new(
        name: impl Into<String>,
        default: bool,
        doc: impl Into<String>,
        conflicts: Vec<String>,
        requires: Vec<String>,
    ) -> Result<Self, StateError> {
        let name = name.into();
        if !is_package_name(&name) {
            return raise_state_error(
                "spec",
                "flag-spec",
                "bad flag name",
                vec![value_field(&name)],
            );
        }
        let doc = doc.into();
        if doc.is_empty() {
            return raise_state_error(
                "spec",
                "flag-spec",
                "doc must be a nonempty string",
                vec![value_field(&doc)],
            );
        }
        if conflicts.iter().any(|name| !is_package_name(name)) {
            return raise_state_error(
                "spec",
                "flag-spec",
                "conflicts must be flag names",
                vec![value_field(format!("{conflicts:?}"))],
            );
        }
        if requires.iter().any(|name| !is_package_name(name)) {
            return raise_state_error(
                "spec",
                "flag-spec",
                "requires must be flag names",
                vec![value_field(format!("{requires:?}"))],
            );
        }
        Ok(Self {
            name,
            default,
            doc,
            conflicts,
            requires,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn default(&self) -> bool {
        self.default
    }

    pub fn doc(&self) -> &str {
        &self.doc
    }

    pub fn conflicts(&self) -> &[String] {
        &self.conflicts
    }

    pub fn requires(&self) -> &[String] {
        &self.requires
    }
}

/// A package spec: the metadata, source, dependency edges, build steps and
/// install forms of one package.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Spec {
    /// D-8 package name.
    name: String,
    /// Exact matching only (D-007).
    version: Version,
    summary: String,
    /// Git URL plus full commit (D-006), or a local folder.
    source: SpecSource,
    /// Run-time edges, names plus exact versions.
    deps: Vec<Dep>,
    /// Build-time only, absent from activation.
    build_deps: Vec<Dep>,
    /// Data steps, with hooks added later.
    build: Vec<BuildStep>,
    /// Opaque per target.
    install: InstallSpec,
    license: String,
    homepage: String,
    /// A package name or nothing.
    extends: Option<String>,
    variants: Vec<VariantSpec>,
    whens: Vec<WhenSpec>,
    /// Version stream, `default` when undeclared (D-023).
    slot: String,
    /// Declared USE-style flags (D-022).
    flags: Vec<FlagSpec>,
}

impl Spec {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        name: impl Into<String>,
        version: Version,
        summary: impl Into<String>,
        source: SpecSource,
        deps: Vec<Dep>,
        build_deps: Vec<Dep>,
        build: Vec<BuildStep>,
        install: InstallSpec,
        license: impl Into<String>,
        homepage: impl Into<String>,
        extends: Option<String>,
        variants: Vec<VariantSpec>,
        whens: Vec<WhenSpec>,
        slot: impl Into<String>,
        flags: Vec<FlagSpec>,
    ) -> Result<Self, StateError> {
        let name = name.into();
        if !is_package_name(&name) {
            return raise_state_error("spec", "spec", "bad package name", vec![value_field(&name)]);
        }
        if let Some(extends) = &extends {
            if !is_package_name(extends) {
                return raise_state_error(
                    "spec",
                    "spec",
                    "extends must be a name or #f",
                    vec![value_field(extends)],
                );
            }
        }
        let slot = slot.into();
        if !is_slot_name(&slot) {
            return raise_state_error("spec", "spec", "bad slot name", vec![value_field(&slot)]);
        }
        // The other guards are type-level: Version, String, SpecSource,
        // Vec<Dep>, Vec<BuildStep>, InstallSpec, Vec<VariantSpec>,
        // Vec<WhenSpec> and Vec<FlagSpec> cannot hold anything else.
        Ok(Self {
            name,
            version,
            summary: summary.into(),
            source,
            deps,
            build_deps,
            build,
            install,
            license: license.into(),
            homepage: homepage.into(),
            extends,
            variants,
            whens,
            slot,
            flags,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn version(&self) -> &Version {
        &self.version
    }

    pub fn summary(&self) -> &str {
        &self.summary
    }

    pub fn source(&self) -> &SpecSource {
        &self.source
    }

    /// Replace the source, keeping every other field.
    pub fn with_source(mut self, source: SpecSource) -> Self {
        self.source = source;
        self
    }

    /// The package name, as the rest of the tree names it.
    pub fn spec_name(&self) -> &str {
        self.name()
    }

    /// The exact version (D-007).
    pub fn spec_version(&self) -> &Version {
        self.version()
    }

    /// The git source or local folder this spec reads from.
    pub fn spec_source(&self) -> &SpecSource {
        self.source()
    }

    pub fn deps(&self) -> &[Dep] {
        &self.deps
    }

    pub fn build_deps(&self) -> &[Dep] {
        &self.build_deps
    }

    pub fn build(&self) -> &[BuildStep] {
        &self.build
    }

    pub fn install(&self) -> &InstallSpec {
        &self.install
    }

    pub fn license(&self) -> &str {
        &self.license
    }

    pub fn homepage(&self) -> &str {
        &self.homepage
    }

    pub fn extends(&self) -> Option<&str> {
        self.extends.as_deref()
    }

    pub fn variants(&self) -> &[VariantSpec] {
        &self.variants
    }

    pub fn whens(&self) -> &[WhenSpec] {
        &self.whens
    }

    pub fn slot(&self) -> &str {
        &self.slot
    }

    pub fn flags(&self) -> &[FlagSpec] {
        &self.flags
    }
}

/// The destination rels a spec's install forms claim. Mirrors the
/// lowering: path forms take their second string when two are given,
/// `copy-tree` its destination and `symlink` its link.
pub fn spec_install_dests(spec: &Spec) -> Vec<String> {
    let mut dests = Vec::new();
    for form in spec.install().forms() {
        let strings: Vec<&String> = form
            .args
            .iter()
            .filter_map(|arg| match arg {
                InstallArg::Str(value) => Some(value),
                InstallArg::Num(_) => None,
            })
            .collect();
        match form.kind.as_str() {
            "bin" | "lib" | "include" | "share" | "man" | "libexec" => {
                if let Some(first) = strings.first() {
                    let dest = if strings.len() >= 2 { strings[1] } else { first };
                    dests.push(dest.clone());
                }
            }
            "copy-tree" => {
                if let Some(dest) = strings.get(1) {
                    dests.push(dest.to_string());
                }
            }
            "symlink" => {
                if let Some(link) = strings.get(1) {
                    dests.push(link.to_string());
                }
            }
            _ => {}
        }
    }
    dests
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = StateKind::from(error.kind.as_str());
        let fields = error.fields.clone();
        let message = error.to_string();
        ExnFailState::new(message, kind, fields, None, Some(Box::new(error)))
    }
}

fn datum_from_read(datum: &crate::spec::spec_read::Datum) -> Datum {
    use crate::spec::spec_read::Datum as Read;
    match datum {
        Read::Symbol(name) | Read::Keyword(name) => Datum::Symbol(name.clone()),
        Read::Str(text) => Datum::String(text.clone()),
        Read::Integer(number) => Datum::Integer(*number),
        Read::Boolean(value) => Datum::Bool(*value),
        Read::List(items) => Datum::List(items.iter().map(datum_from_read).collect()),
    }
}

fn build_arg_from_read(datum: &crate::spec::spec_read::Datum) -> BuildArg {
    use crate::spec::spec_read::Datum as Read;
    match datum {
        Read::Str(text) => BuildArg::Str(text.clone()),
        Read::List(items) => BuildArg::List(items.iter().map(build_arg_from_read).collect()),
        other => BuildArg::Str(other.to_string()),
    }
}

impl TryFrom<crate::spec::spec_read::Spec> for Spec {
    type Error = StateError;

    fn try_from(read: crate::spec::spec_read::Spec) -> Result<Self, Self::Error> {
        use crate::spec::spec_read::SourceSpec;
        let version = Version::new(read.version.raw)?;
        let source = match read.source {
            SourceSpec::Git(git) => SpecSource::Git(Source::new(git.url, git.commit)?),
            SourceSpec::Url(url) => SpecSource::Url(url),
            SourceSpec::Local(path) => SpecSource::Local(LocalSource::new(path)?),
        };
        let dep = |dependency: crate::spec::spec_read::Dependency| {
            let constraint = dependency.constraint.unwrap_or_else(|| "default".to_string());
            Dep::new(dependency.name, Version::new(constraint)?)
        };
        let deps = read.deps.into_iter().map(dep).collect::<Result<Vec<_>, _>>()?;
        let build_deps = read
            .build_deps
            .into_iter()
            .map(dep)
            .collect::<Result<Vec<_>, _>>()?;
        let build = read
            .build
            .into_iter()
            .map(|step| BuildStep::new(step.name, step.args.iter().map(build_arg_from_read).collect()))
            .collect();
        let forms = read
            .install
            .items
            .into_iter()
            .map(|item| InstallForm {
                kind: item.kind,
                args: match item.to {
                    Some(to) => vec![InstallArg::Str(item.from), InstallArg::Str(to)],
                    None => vec![InstallArg::Str(item.from)],
                },
            })
            .collect();
        let variants = read
            .variants
            .into_iter()
            .map(|variant| {
                VariantSpec::new(
                    variant.name,
                    variant.overrides.iter().map(datum_from_read).collect(),
                )
            })
            .collect();
        let whens = read
            .whens
            .into_iter()
            .map(|when| {
                let cond = match datum_from_read(&when.condition) {
                    Datum::List(items) => items,
                    other => vec![other],
                };
                WhenSpec::new(cond, when.fields.iter().map(datum_from_read).collect())
            })
            .collect();
        let flags = read
            .flags
            .into_iter()
            .map(|flag| {
                FlagSpec::new(
                    flag.name,
                    flag.default,
                    flag.doc,
                    flag.conflicts,
                    flag.requires,
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        Spec::new(
            read.name,
            version,
            read.summary,
            source,
            deps,
            build_deps,
            build,
            InstallSpec::new(InstallTarget::Prefix, forms),
            read.license.to_string(),
            read.homepage,
            read.extends,
            variants,
            whens,
            read.slot,
            flags,
        )
    }
}
