//! The entry point and the public promise for planning: the action
//! structs, [`Plan`] and [`PackagePlan`], plus the plain functions the
//! rest of the repository calls.
//!
//! This module only re-exports. It must not add logic of its own.
//!
//! Planning used to do four jobs at once: the action structs, the
//! hashing, the derivation and the lowering, all under one promise. Each
//! job now lives in a sibling module of its own and the split runs
//! strictly downward, so nothing can cycle:
//!
//! - `plan_actions`: the structs, [`Plan`], [`PackagePlan`], [`is_action`]
//! - `plan_hash`: the sha1 hex, the canonical text, the two paths
//! - `plan_derive`: a spec plus resolved flags -> [`PackagePlan`]
//! - `plan_lower`: [`PackagePlan`] -> actions, and the stable text
//! - `plan_conflicts`: which destinations two specs both claim
//!
//! The public promise below is stable and has not changed: a dozen
//! modules use this module and nothing else. The promise stays HERE, on
//! the entry point, so blame lands on the caller of [`plan_to_text`] and
//! not on the module that happens to hold the definition.

pub use super::plan_actions::{
    is_action, list_to_plan, package_plan_input_hash, package_plan_name, package_plan_slot,
    plan_actions, Action, CheckAction, ClearIncompleteAction, ExportAction, ExtractAction,
    FetchAction, InstallFileAction, MarkIncompleteAction, PackagePlan, Plan, RemovePathAction,
    RunStepAction, SetCurrentAction, SymlinkAction, WriteFileAction,
};
pub use super::plan_conflicts::{check_spec_conflicts, spec_install_dests};
pub use super::plan_derive::{derive_package_plan, derive_plans_for_specs as derive_plans};
pub use super::plan_hash::package_plan_store_dir;
pub use super::plan_lower::{lower_package_plan, lower_plans, package_plan_to_text, plan_to_text};
