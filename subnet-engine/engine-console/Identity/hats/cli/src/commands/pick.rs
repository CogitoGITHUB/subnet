//! `profiles pick` - choose a profile with fzf-tui.
//!
//! The picker opens in a floating zellij pane when inside zellij and as an
//! overlay otherwise; the chosen name is the only thing printed, so a shell
//! can read it back and switch to it.

use anyhow::{Result, bail};

use crate::app::App;
use crate::cli::PickArgs;
use crate::picker::{self, Pick};

/// Run the subcommand. Returns the process exit code.
pub fn run(app: &mut App, args: &PickArgs) -> Result<()> {
    let cfg = app.config()?;
    match picker::choose(&cfg.profile_names(), &args.prompt) {
        Pick::Chosen(name) => {
            app.ui.say(name);
            Ok(())
        }
        Pick::Cancelled => bail!("no profile chosen"),
        Pick::Unavailable(why) => bail!("{why}"),
    }
}
