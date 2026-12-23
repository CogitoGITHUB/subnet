use serde::Deserialize;

/// modes are used when the application is configured to
/// be "modal". If not, the only mode is the `Input` mode.
///
/// `Command` is the shell's *normal* mode (keys are commands) and
/// `Input` its *edit* mode (keys are text). The serde aliases let a
/// configuration spell them the way the console shell does.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[serde(alias = "edit")]
    Input,
    #[serde(alias = "normal")]
    Command,
}

impl Mode {
    /// The long name shown on a box edge.
    pub fn label(self) -> &'static str {
        match self {
            Mode::Input => "EDIT",
            Mode::Command => "NORMAL",
        }
    }

    /// The one-char mark shown before the input.
    pub fn mark(self) -> &'static str {
        match self {
            Mode::Input => "E",
            Mode::Command => "N",
        }
    }

    pub fn is_normal(self) -> bool {
        self == Mode::Command
    }

    pub fn is_edit(self) -> bool {
        self == Mode::Input
    }
}
