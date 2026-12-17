//! A folder tree that names its profile.
//!
//! A `.profiles` file holds one profile name. `profiles env --here` finds the nearest one at
//! or above the current directory, and the shell integration runs that on every
//! `cd`, so working under `~/work/acme` puts the acme profile on without anyone
//! remembering to.
//!
//! The file holds a name and nothing else. There is no code in it to trust, so
//! there is no allow step: the worst a `.profiles` in a cloned repository can do is
//! select one of the profiles this machine already has, and the switch is announced.
//!
//! Two variables carry the state between runs. `PROFILES_PROFILE_FILE` is the `.profiles`
//! file in effect, and `PROFILES_PROFILE_PREV` is the profile that was on when a folder
//! first took over. A switch happens only when the file in effect changes,
//! which is what lets a `profile <name>` typed inside a tree stick until the shell
//! leaves it. Neither variable is in the reset set, for the same reason: a
//! manual switch must leave them alone.
//!
//! Everything here runs before the configuration is loaded, because on most
//! `cd`s there is nothing to do and the shell is waiting.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::scaffold::check_name;

/// The file a folder names its profile in.
pub const FILE: &str = ".profiles";
/// The `.profiles` file in effect in this shell.
pub const FILE_VAR: &str = "PROFILES_PROFILE_FILE";
/// The profile that was on when a `.profiles` file first took over.
pub const PREV_VAR: &str = "PROFILES_PROFILE_PREV";

/// What this shell says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shell {
    pub profile: Option<String>,
    pub file: Option<PathBuf>,
    pub prev: Option<String>,
}

impl Shell {
    /// Read the shell's state from the environment. Empty counts as unset.
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|s| !s.is_empty());
        Self {
            profile: var("PROFILES_PROFILE"),
            file: var(FILE_VAR).map(PathBuf::from),
            prev: var(PREV_VAR),
        }
    }
}

/// What a change of directory asks of the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The same file is in effect as before, or none was and none is.
    Nothing,
    /// A `.profiles` file has come into effect.
    Enter {
        file: PathBuf,
        profile: String,
        /// The profile to go back to on leaving, if one was on.
        prev: Option<String>,
    },
    /// The shell has left every tree; go back to `prev`, if it is known.
    Leave { prev: Option<String> },
}

/// The nearest `.profiles` file at or above `start`.
pub fn find(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join(FILE))
        .find(|path| path.is_file())
}

/// The profile a `.profiles` file names: its first line that is not blank or a comment.
pub fn read(path: &Path) -> Result<String> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let Some(name) = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
    else {
        bail!("{} does not name a profile", path.display());
    };
    check_name(name).with_context(|| format!("in {}", path.display()))?;
    Ok(name.to_string())
}

/// Decide what moving to `cwd` means for a shell in state `shell`.
pub fn decide(cwd: &Path, shell: &Shell) -> Result<Step> {
    let found = find(cwd);
    if found == shell.file {
        return Ok(Step::Nothing);
    }
    Ok(match found {
        Some(file) => Step::Enter {
            profile: read(&file)?,
            // Straight from one tree into another, the profile to go back to is
            // still the one from before the first tree.
            prev: if shell.file.is_some() {
                shell.prev.clone()
            } else {
                shell.profile.clone()
            },
            file,
        },
        None => Step::Leave {
            prev: shell.prev.clone(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        // Canonical, as `current_dir` would report it: /tmp is a symlink on macOS.
        let root = dir.path().canonicalize().unwrap();
        (dir, root)
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn the_nearest_file_wins() {
        let (_g, root) = tree();
        write(&root.join(".profiles"), "outer\n");
        write(&root.join("a/.profiles"), "inner\n");
        std::fs::create_dir_all(root.join("a/b/c")).unwrap();
        std::fs::create_dir_all(root.join("z")).unwrap();

        assert_eq!(find(&root.join("a/b/c")), Some(root.join("a/.profiles")));
        assert_eq!(find(&root.join("a")), Some(root.join("a/.profiles")));
        assert_eq!(find(&root.join("z")), Some(root.join(".profiles")));
    }

    #[test]
    fn a_directory_named_dot_profile_is_not_a_profile_file() {
        let (_g, root) = tree();
        write(&root.join(".profiles"), "outer\n");
        std::fs::create_dir_all(root.join("a/.profiles")).unwrap();

        assert_eq!(find(&root.join("a")), Some(root.join(".profiles")));
    }

    #[test]
    fn the_name_is_the_first_line_that_is_not_blank_or_a_comment() {
        let (_g, root) = tree();
        let file = root.join(".profiles");

        write(
            &file,
            "\n# which profile this tree wears\n  acme  \nignored\n",
        );
        assert_eq!(read(&file).unwrap(), "acme");

        write(&file, "acme");
        assert_eq!(read(&file).unwrap(), "acme", "no trailing newline");
    }

    #[test]
    fn a_file_that_names_nothing_usable_is_an_error() {
        let (_g, root) = tree();
        let file = root.join(".profiles");

        write(&file, "# nothing here\n\n");
        assert!(read(&file).is_err());

        write(&file, "../escape\n");
        let err = format!("{:#}", read(&file).unwrap_err());
        assert!(err.contains(".profiles"), "the error names the file: {err}");
    }

    #[test]
    fn outside_every_tree_there_is_nothing_to_do() {
        let (_g, root) = tree();
        let shell = Shell {
            profile: Some("home".into()),
            ..Shell::default()
        };
        // Only meaningful where no `.profiles` sits above the temp directory.
        if find(&root).is_none() {
            assert_eq!(decide(&root, &shell).unwrap(), Step::Nothing);
        }
    }

    #[test]
    fn entering_a_tree_remembers_the_profile_that_was_on() {
        let (_g, root) = tree();
        write(&root.join(".profiles"), "acme\n");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let shell = Shell {
            profile: Some("home".into()),
            ..Shell::default()
        };

        assert_eq!(
            decide(&root.join("sub"), &shell).unwrap(),
            Step::Enter {
                file: root.join(".profiles"),
                profile: "acme".into(),
                prev: Some("home".into()),
            }
        );
    }

    #[test]
    fn moving_within_a_tree_leaves_a_manual_choice_alone() {
        let (_g, root) = tree();
        write(&root.join(".profiles"), "acme\n");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        // `profile other` was typed inside the tree: the file in effect is unchanged.
        let shell = Shell {
            profile: Some("other".into()),
            file: Some(root.join(".profiles")),
            prev: Some("home".into()),
        };

        assert_eq!(decide(&root.join("sub"), &shell).unwrap(), Step::Nothing);
    }

    #[test]
    fn crossing_into_another_tree_keeps_the_original_previous_profile() {
        let (_g, root) = tree();
        write(&root.join("a/.profiles"), "acme\n");
        write(&root.join("b/.profiles"), "globex\n");
        let shell = Shell {
            profile: Some("acme".into()),
            file: Some(root.join("a/.profiles")),
            prev: Some("home".into()),
        };

        assert_eq!(
            decide(&root.join("b"), &shell).unwrap(),
            Step::Enter {
                file: root.join("b/.profiles"),
                profile: "globex".into(),
                prev: Some("home".into()),
            }
        );
    }

    #[test]
    fn leaving_a_tree_goes_back_to_the_previous_profile() {
        let (_g, root) = tree();
        if find(&root).is_some() {
            return;
        }
        let shell = Shell {
            profile: Some("acme".into()),
            file: Some(root.join("gone/.profiles")),
            prev: Some("home".into()),
        };

        assert_eq!(
            decide(&root, &shell).unwrap(),
            Step::Leave {
                prev: Some("home".into())
            }
        );
    }

    #[test]
    fn a_broken_file_is_an_error_not_a_switch() {
        let (_g, root) = tree();
        write(&root.join(".profiles"), "not a name\n");

        assert!(decide(&root, &Shell::default()).is_err());
    }
}
