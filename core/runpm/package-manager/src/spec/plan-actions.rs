//! plan-actions.rs -- the twelve action structs, plan and package-plan,
//! with the guards that keep their promises. It must not lower, render,
//! hash or derive anything.

use crate::errors::error_type::{raise_state_error, ErrorKind, StateError};
use crate::git::git_commit::git_id;
use crate::spec::spec::{
    package_name, slot_name, BuildArg, BuildStep, InstallArg, InstallForm, InstallSpec,
    InstallTarget,
};

// ---------------------------------------------------------------------------
// Guard helper

/// `string any -> void`, fields must be strings (backend converts at edge).
///
/// The twelve action guards funnel their string fields through here. Racket
/// checks the value's run-time type; in Rust the fields are `String`s already,
/// so the compiler is the check and there is nothing left to reject.
pub fn check_string_fields(_who: &str, _pairs: &[(&str, &str)]) {}

// ---------------------------------------------------------------------------
// Actions (A-3: values first, effects at the edge; paths stay strings here so
// plans print and diff stably; the local backend converts at its edge)

/// url commit dest -- what to fetch, exact pin, where to stage it.
///
/// All three fields are strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchAction {
    pub url: String,
    pub commit: String,
    pub dest: String,
}

impl FetchAction {
    pub fn new(url: impl Into<String>, commit: impl Into<String>, dest: impl Into<String>) -> Self {
        let (url, commit, dest) = (url.into(), commit.into(), dest.into());
        check_string_fields(
            "fetch-action",
            &[("url", &url), ("commit", &commit), ("dest", &dest)],
        );
        Self { url, commit, dest }
    }
}

/// src dest -- export a tree from the vault mirror at its pin.
///
/// Both fields are strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractAction {
    pub src: String,
    pub dest: String,
}

impl ExtractAction {
    pub fn new(src: impl Into<String>, dest: impl Into<String>) -> Self {
        let (src, dest) = (src.into(), dest.into());
        check_string_fields("extract-action", &[("src", &src), ("dest", &dest)]);
        Self { src, dest }
    }
}

/// name argv cwd -- a build step.
///
/// `name` and `cwd` are strings (step label and working directory for E-8
/// output); `argv` is a nonempty list of strings (the exact command, never a
/// shell string).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunStepAction {
    pub name: String,
    pub argv: Vec<String>,
    pub cwd: String,
}

impl RunStepAction {
    pub fn new(
        name: impl Into<String>,
        argv: Vec<String>,
        cwd: impl Into<String>,
    ) -> Result<Self, StateError> {
        let (name, cwd) = (name.into(), cwd.into());
        check_string_fields("run-step-action", &[("name", &name), ("cwd", &cwd)]);
        if argv.is_empty() {
            return Err(raise_state_error!(
                ErrorKind::Internal,
                "run-step-action",
                "argv must be a nonempty string list",
                &[("value", format!("{argv:?}"))],
            ));
        }
        Ok(Self { name, argv, cwd })
    }
}

/// src dest mode -- staged file to its versioned home.
///
/// `src` and `dest` are strings; `mode` is an octal permission, 0 to 0o777,
/// preserved from the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallFileAction {
    pub src: String,
    pub dest: String,
    pub mode: u32,
}

impl InstallFileAction {
    pub fn new(
        src: impl Into<String>,
        dest: impl Into<String>,
        mode: u32,
    ) -> Result<Self, StateError> {
        let (src, dest) = (src.into(), dest.into());
        check_string_fields("install-file-action", &[("src", &src), ("dest", &dest)]);
        // `u32` already rules out negatives and non-integers.
        if mode > 0o777 {
            return Err(raise_state_error!(
                ErrorKind::Internal,
                "install-file-action",
                "mode must be an octal permission",
                &[("value", mode.to_string())],
            ));
        }
        Ok(Self { src, dest, mode })
    }
}

/// path content -- generated files (autoloads, stamps, manifests).
///
/// Both fields are strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteFileAction {
    pub path: String,
    pub content: String,
}

impl WriteFileAction {
    pub fn new(path: impl Into<String>, content: impl Into<String>) -> Self {
        let (path, content) = (path.into(), content.into());
        check_string_fields(
            "write-file-action",
            &[("path", &path), ("content", &content)],
        );
        Self { path, content }
    }
}

/// target link -- the `current` link flip is one of these.
///
/// Both fields are strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymlinkAction {
    pub target: String,
    pub link: String,
}

impl SymlinkAction {
    pub fn new(target: impl Into<String>, link: impl Into<String>) -> Self {
        let (target, link) = (target.into(), link.into());
        check_string_fields("symlink-action", &[("target", &target), ("link", &link)]);
        Self { target, link }
    }
}

/// path -- cleanup of staging on failure, explicit and logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovePathAction {
    pub path: String,
}

impl RemovePathAction {
    pub fn new(path: impl Into<String>) -> Self {
        let path = path.into();
        check_string_fields("remove-path-action", &[("path", &path)]);
        Self { path }
    }
}

// E-06 field shapes (minimal picks not specified in the docs; recorded
// in ENGINE.org with this commit): export carries the vault namespace
// name, pin and staging dir (mirrors fetch-action); check carries the
// check program+args and the versioned prefix dir it runs in (after
// placement, before the marker is cleared, D-028); the marker actions
// carry the versioned dir; set-current mirrors symlink-action because
// the flip IS a symlink (target versioned dir, link <name>/current).

/// package pin dest -- export a package's tree from the vault.
///
/// `package` is the D-8 name, the vault namespace to export from; `pin` and
/// `dest` are strings (exact commit id, staging dir receiving the tree).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportAction {
    pub package: String,
    pub pin: String,
    pub dest: String,
}

impl ExportAction {
    pub fn new(
        package: impl Into<String>,
        pin: impl Into<String>,
        dest: impl Into<String>,
    ) -> Result<Self, StateError> {
        let (package, pin, dest) = (package.into(), pin.into(), dest.into());
        // A package name stands in for Racket's symbol.
        if !package_name(&package) {
            return Err(raise_state_error!(
                ErrorKind::Internal,
                "export-action",
                "package must be a symbol",
                &[("value", package.clone())],
            ));
        }
        check_string_fields("export-action", &[("pin", &pin), ("dest", &dest)]);
        Ok(Self { package, pin, dest })
    }
}

/// argv cwd -- run the package's check.
///
/// `argv` is a nonempty list of strings (check program and args, exact);
/// `cwd` is a string (versioned prefix dir the check runs in).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckAction {
    pub argv: Vec<String>,
    pub cwd: String,
}

impl CheckAction {
    pub fn new(argv: Vec<String>, cwd: impl Into<String>) -> Result<Self, StateError> {
        let cwd = cwd.into();
        if argv.is_empty() {
            return Err(raise_state_error!(
                ErrorKind::Internal,
                "check-action",
                "argv must be a nonempty string list",
                &[("value", format!("{argv:?}"))],
            ));
        }
        check_string_fields("check-action", &[("cwd", &cwd)]);
        Ok(Self { argv, cwd })
    }
}

/// dir -- versioned dir gaining `.state-incomplete`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkIncompleteAction {
    pub dir: String,
}

impl MarkIncompleteAction {
    pub fn new(dir: impl Into<String>) -> Self {
        let dir = dir.into();
        check_string_fields("mark-incomplete-action", &[("dir", &dir)]);
        Self { dir }
    }
}

/// dir -- versioned dir losing `.state-incomplete` after the check passes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearIncompleteAction {
    pub dir: String,
}

impl ClearIncompleteAction {
    pub fn new(dir: impl Into<String>) -> Self {
        let dir = dir.into();
        check_string_fields("clear-incomplete-action", &[("dir", &dir)]);
        Self { dir }
    }
}

/// target link -- versioned dir, `<name>/current` link flipping to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetCurrentAction {
    pub target: String,
    pub link: String,
}

impl SetCurrentAction {
    pub fn new(target: impl Into<String>, link: impl Into<String>) -> Self {
        let (target, link) = (target.into(), link.into());
        check_string_fields("set-current-action", &[("target", &target), ("link", &link)]);
        Self { target, link }
    }
}

/// One of the twelve action kinds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Fetch(FetchAction),
    Extract(ExtractAction),
    RunStep(RunStepAction),
    InstallFile(InstallFileAction),
    WriteFile(WriteFileAction),
    Symlink(SymlinkAction),
    RemovePath(RemovePathAction),
    Export(ExportAction),
    Check(CheckAction),
    MarkIncomplete(MarkIncompleteAction),
    ClearIncomplete(ClearIncompleteAction),
    SetCurrent(SetCurrentAction),
}

impl Action {
    pub fn is_fetch(&self) -> bool {
        matches!(self, Action::Fetch(_))
    }

    pub fn is_extract(&self) -> bool {
        matches!(self, Action::Extract(_))
    }

    pub fn is_run_step(&self) -> bool {
        matches!(self, Action::RunStep(_))
    }

    pub fn is_install_file(&self) -> bool {
        matches!(self, Action::InstallFile(_))
    }

    pub fn is_write_file(&self) -> bool {
        matches!(self, Action::WriteFile(_))
    }

    pub fn is_symlink(&self) -> bool {
        matches!(self, Action::Symlink(_))
    }

    pub fn is_remove_path(&self) -> bool {
        matches!(self, Action::RemovePath(_))
    }

    pub fn is_export(&self) -> bool {
        matches!(self, Action::Export(_))
    }

    pub fn is_check(&self) -> bool {
        matches!(self, Action::Check(_))
    }

    pub fn is_mark_incomplete(&self) -> bool {
        matches!(self, Action::MarkIncomplete(_))
    }

    pub fn is_clear_incomplete(&self) -> bool {
        matches!(self, Action::ClearIncomplete(_))
    }

    pub fn is_set_current(&self) -> bool {
        matches!(self, Action::SetCurrent(_))
    }
}

macro_rules! action_from {
    ($variant:ident, $ty:ty) => {
        impl From<$ty> for Action {
            fn from(value: $ty) -> Self {
                Action::$variant(value)
            }
        }
    };
}

action_from!(Fetch, FetchAction);
action_from!(Extract, ExtractAction);
action_from!(RunStep, RunStepAction);
action_from!(InstallFile, InstallFileAction);
action_from!(WriteFile, WriteFileAction);
action_from!(Symlink, SymlinkAction);
action_from!(RemovePath, RemovePathAction);
action_from!(Export, ExportAction);
action_from!(Check, CheckAction);
action_from!(MarkIncomplete, MarkIncompleteAction);
action_from!(ClearIncomplete, ClearIncompleteAction);
action_from!(SetCurrent, SetCurrentAction);

/// `any -> boolean`, one of the twelve action kinds.
pub fn is_action(value: &Action) -> bool {
    matches!(
        value,
        Action::Fetch(_)
            | Action::Extract(_)
            | Action::RunStep(_)
            | Action::InstallFile(_)
            | Action::WriteFile(_)
            | Action::Symlink(_)
            | Action::RemovePath(_)
            | Action::Export(_)
            | Action::Check(_)
            | Action::MarkIncomplete(_)
            | Action::ClearIncomplete(_)
            | Action::SetCurrent(_)
    )
}

/// actions -- ordered actions, interpreted top to bottom.
///
/// The guard ("plan holds action structs only") is the field's type: a
/// `Vec<Action>` cannot hold anything else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub actions: Vec<Action>,
}

impl Plan {
    pub fn new(actions: Vec<Action>) -> Self {
        Self { actions }
    }

    pub fn from_actions(actions: Vec<Action>) -> Self {
        Self::new(actions)
    }
}

/// (listof action) -> plan
pub fn list_to_plan(actions: Vec<Action>) -> Plan {
    Plan::new(actions)
}

/// The ordered actions a plan holds.
pub fn plan_actions(plan: &Plan) -> &[Action] {
    &plan.actions
}

/// The fields of a package plan other modules read. Both plan ports (this
/// one and plan-derive's) answer it, so callers stay one function wide.
pub trait PackagePlanView {
    fn package_plan_name(&self) -> &str;
    fn package_plan_slot(&self) -> &str;
    fn package_plan_input_hash(&self) -> &str;
}

impl PackagePlanView for PackagePlan {
    fn package_plan_name(&self) -> &str {
        &self.name
    }

    fn package_plan_slot(&self) -> &str {
        &self.slot
    }

    fn package_plan_input_hash(&self) -> &str {
        &self.input_hash
    }
}

/// A package plan's package name.
pub fn package_plan_name<P: PackagePlanView + ?Sized>(pp: &P) -> &str {
    pp.package_plan_name()
}

/// A package plan's version stream (D-023).
pub fn package_plan_slot<P: PackagePlanView + ?Sized>(pp: &P) -> &str {
    pp.package_plan_slot()
}

/// The sha1 hex over a package plan's canonical rendering.
pub fn package_plan_input_hash<P: PackagePlanView + ?Sized>(pp: &P) -> &str {
    pp.package_plan_input_hash()
}

// ---------------------------------------------------------------------------
// Package plans (E-04: spec + resolved flags + dep identities -> values)

/// A package plan is pure values: everything lowering (E-06) and the lock
/// (E-05) need, decided here and nowhere else. Manifest pins and vault state
/// are inputs of later stages, not of derivation: dep identities are name +
/// exact version (D-007), so no vault read is needed to plan.
#[derive(Debug, Clone)]
pub struct PackagePlan {
    /// D-8 name.
    pub name: String,
    /// Version stream (D-023).
    pub slot: String,
    /// Exact matching only (D-007).
    pub version: String,
    /// Full commit id from the spec source.
    pub commit: String,
    /// Resolved flags, full coverage.
    pub flags: Vec<(String, String)>,
    /// "name version" identities, sorted.
    pub deps: Vec<String>,
    /// From the spec build.
    pub steps: Vec<BuildStep>,
    /// From the spec install.
    pub install: InstallSpec,
    /// The single check form, or `None` when absent.
    pub check: Option<Vec<String>>,
    /// sha1 hex over the canonical rendering in plan-hash.rs.
    pub input_hash: String,
}

impl PackagePlan {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        name: String,
        slot: String,
        version: String,
        commit: String,
        flags: Vec<(String, String)>,
        deps: Vec<String>,
        steps: Vec<BuildStep>,
        install: InstallSpec,
        check: Option<Vec<String>>,
        input_hash: String,
    ) -> Result<Self, StateError> {
        if !package_name(&name) {
            return Err(raise_state_error!(
                ErrorKind::Spec,
                "package-plan",
                "bad package name",
                &[("value", name.clone())],
            ));
        }
        if !slot_name(&slot) {
            return Err(raise_state_error!(
                ErrorKind::Spec,
                "package-plan",
                "bad slot name",
                &[("value", slot.clone())],
            ));
        }
        // The parameter shadows the `version` predicate, hence the full path.
        if !crate::spec::version::version(&version) {
            return Err(raise_state_error!(
                ErrorKind::Spec,
                "package-plan",
                "not a version",
                &[("value", version.clone())],
            ));
        }
        if !git_id(&commit) {
            return Err(raise_state_error!(
                ErrorKind::Spec,
                "package-plan",
                "not a commit id",
                &[("value", commit.clone())],
            ));
        }
        // A flag is a (name, boolean) pair: the tuple carries `pair?` and
        // `boolean?`, the name is a symbol, a nonempty string here.
        if flags.iter().any(|(flag, _)| flag.is_empty()) {
            return Err(raise_state_error!(
                ErrorKind::Spec,
                "package-plan",
                "flags must be name.value",
                &[("value", format!("{flags:?}"))],
            ));
        }
        // deps, steps, install and check carry their checks in their types:
        // strings, build steps, an install spec and an optional list.
        if input_hash.is_empty() {
            return Err(raise_state_error!(
                ErrorKind::Spec,
                "package-plan",
                "input hash must be nonempty",
                &[("value", input_hash.clone())],
            ));
        }
        Ok(Self {
            name,
            slot,
            version,
            commit,
            flags,
            deps,
            steps,
            install,
            check,
            input_hash,
        })
    }
}

// ---------------------------------------------------------------------------
// Guards reject with kind 'internal' (programmer-side construction) or
// 'spec' (a declaration that cannot become a plan).

// ---------------------------------------------------------------------------
// Bridging the plan-derive port's value types into these action structs

fn form_to_build_arg(form: &crate::spec::plan_derive::Form) -> BuildArg {
    use crate::spec::plan_derive::Form;
    match form {
        Form::Symbol(name) => BuildArg::Str(name.clone()),
        Form::String(text) => BuildArg::Str(text.clone()),
        Form::List(items) => BuildArg::List(items.iter().map(form_to_build_arg).collect()),
    }
}

fn form_to_build_step(form: &crate::spec::plan_derive::Form) -> Option<BuildStep> {
    use crate::spec::plan_derive::Form;
    match form {
        Form::List(items) => {
            let name = items.first()?.to_string();
            let args = items.iter().skip(1).map(form_to_build_arg).collect();
            Some(BuildStep::new(name, args))
        }
        _ => None,
    }
}

fn form_to_install_arg(form: &crate::spec::plan_derive::Form) -> InstallArg {
    use crate::spec::plan_derive::Form;
    match form {
        Form::String(text) => InstallArg::Str(text.clone()),
        Form::Symbol(name) => InstallArg::Str(name.clone()),
        Form::List(_) => InstallArg::Str(form.to_string()),
    }
}

fn form_to_install_form(form: &crate::spec::plan_derive::Form) -> Option<InstallForm> {
    use crate::spec::plan_derive::Form;
    match form {
        Form::List(items) if !items.is_empty() => Some(InstallForm {
            kind: items[0].to_string(),
            args: items.iter().skip(1).map(form_to_install_arg).collect(),
        }),
        _ => None,
    }
}

impl From<crate::spec::plan_derive::PackagePlan> for PackagePlan {
    fn from(plan: crate::spec::plan_derive::PackagePlan) -> Self {
        let steps = plan.build.iter().filter_map(form_to_build_step).collect();
        let forms = plan
            .install
            .forms
            .iter()
            .filter_map(form_to_install_form)
            .collect();
        let check = plan.check_form.as_ref().map(|form| match form {
            crate::spec::plan_derive::Form::List(items) => {
                items.iter().map(ToString::to_string).collect()
            }
            other => vec![other.to_string()],
        });
        PackagePlan {
            name: plan.name,
            slot: plan.slot.unwrap_or_else(|| "default".to_string()),
            version: plan.version.to_string(),
            commit: plan.source_commit.unwrap_or_default(),
            flags: plan.flags,
            deps: plan.deps,
            steps,
            install: InstallSpec::new(InstallTarget::Prefix, forms),
            check,
            input_hash: plan.input_hash,
        }
    }
}
