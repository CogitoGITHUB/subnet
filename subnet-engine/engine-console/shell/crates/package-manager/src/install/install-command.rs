//! install-command.rs -- the install phase: place a built tree into PREFIX
//! (ENGINE.org backends/install.rs, E-09).
//!
//! No fork of the placement logic: `install_actions` refuses anything that is
//! not a placement action, then runs the list through `local_perform` from
//! backends/local.rs (D-025 keeps it the single placement implementation).
//! Fetch, run steps and the E-11 actions therefore fail with kind `Config`
//! before anything runs: the install phase can never fetch or build. PREFIX is
//! explicit; no HOME, no XDG, no environment reads anywhere in this module.

use std::path::Path;

use crate::errors::error_type::{raise_state_error, ErrorKind, StateError};
use crate::install::local_perform::local_perform;
use crate::spec::plan::{list_to_plan, Action};

/// Any action -> bool, the four placement actions `local_perform` owns.
pub fn is_install_action(action: &Action) -> bool {
    action.is_install_file()
        || action.is_write_file()
        || action.is_symlink()
        || action.is_remove_path()
}

/// (list of action) + prefix -> (), non-install refuses first.
///
/// `prefix` is the explicit installation root; `commit` is passed as `false`
/// to `local_perform`, so placement happens without committing a transaction.
pub fn install_actions(actions: Vec<Action>, prefix: &Path) -> Result<(), StateError> {
    for action in &actions {
        if !is_install_action(action) {
            return Err(raise_state_error!(
                ErrorKind::Config,
                "install_actions",
                "not an install action",
                vec![("value".to_string(), format!("{action:?}"))],
            ));
        }
    }

    let plan = crate::install::local_perform::Plan {
        actions: actions.iter().map(Into::into).collect(),
    };
    local_perform(&plan, Some(prefix), None, None).map_err(Into::into)
}
