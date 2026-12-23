#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExternalExecutionMode {
    /// executed in the parent shell, on runtree leaving, using the `rt` function
    FromParentShell,

    /// executed on runtree leaving, not necessarily in the parent shell
    LeaveRuntree,

    /// executed in a sub process without quitting runtree
    StayInRuntree,
}

impl ExternalExecutionMode {
    pub fn is_from_shell(self) -> bool {
        matches!(self, Self::FromParentShell)
    }
    pub fn is_leave_runtree(self) -> bool {
        !matches!(self, Self::StayInRuntree)
    }

    pub fn from_conf(
        from_shell: Option<bool>,  // default is false
        leave_runtree: Option<bool>, // default is true
    ) -> Self {
        if from_shell.unwrap_or(false) {
            Self::FromParentShell
        } else if leave_runtree.unwrap_or(true) {
            Self::LeaveRuntree
        } else {
            Self::StayInRuntree
        }
    }
}
