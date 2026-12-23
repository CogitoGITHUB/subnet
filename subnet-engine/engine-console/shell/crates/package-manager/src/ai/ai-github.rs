//! ai-github.rs -- a GitHub link, parsed and cloned.
//!
//! The user gives a repository link; this module turns it into an
//! [`GithubTarget`] (owner, repo, optional ref and subdirectory), then
//! shallow-clones it into the PM's work directory. Nothing here talks to
//! the network except `git clone`, which the PM already requires.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// ---------------------------------------------------------------------------
// The target

/// One GitHub repository link: `owner/repo`, optionally a ref and a
/// subdirectory (`/tree/<ref>/<subdir>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GithubTarget {
    pub owner: String,
    pub repo: String,
    pub reference: Option<String>,
    pub subdir: Option<String>,
}

impl GithubTarget {
    /// Parse `https://github.com/owner/repo[/tree/ref/subdir]` (a missing
    /// scheme, a trailing slash and a `.git` suffix are fine).
    pub fn parse(input: &str) -> Result<Self, String> {
        let text = input.trim().trim_end_matches('/');
        if text.is_empty() {
            return Err("no GitHub link given".to_string());
        }
        // The scp form git@github.com:owner/repo has a colon where the
        // other forms have a slash.
        let text = text.replace(':', "/");
        let text = text.strip_suffix(".git").unwrap_or(&text);
        let parts: Vec<&str> = text.split('/').filter(|part| !part.is_empty()).collect();
        let host = parts
            .iter()
            .position(|part| *part == "github.com" || *part == "git@github.com")
            .ok_or_else(|| format!("not a GitHub link: {input}"))?;
        let owner = parts
            .get(host + 1)
            .ok_or_else(|| format!("the link names no owner: {input}"))?;
        let repo = parts
            .get(host + 2)
            .ok_or_else(|| format!("the link names no repository: {input}"))?;
        if !valid_segment(owner) || !valid_segment(repo) {
            return Err(format!("not a valid owner/repository: {input}"));
        }
        let mut reference = None;
        let mut subdir = None;
        let rest = &parts[(host + 3).min(parts.len())..];
        if rest.first() == Some(&"tree") {
            reference = rest.get(1).map(|part| part.to_string());
            let sub: Vec<&str> = rest.iter().skip(2).cloned().collect();
            if !sub.is_empty() {
                subdir = Some(sub.join("/"));
            }
        }
        Ok(GithubTarget {
            owner: owner.to_string(),
            repo: repo.to_string(),
            reference,
            subdir,
        })
    }

    /// The https clone URL.
    pub fn clone_url(&self) -> String {
        format!("https://github.com/{}/{}.git", self.owner, self.repo)
    }

    /// A filesystem-safe name for the work directory.
    pub fn directory_name(&self) -> String {
        format!("{}-{}", self.owner, self.repo)
    }

    /// The source directory inside a clone: the subdirectory when the
    /// link names one, the clone root otherwise.
    pub fn source_dir(&self, clone: &Path) -> PathBuf {
        match &self.subdir {
            Some(subdir) => clone.join(subdir),
            None => clone.to_path_buf(),
        }
    }

    /// Shallow-clone the repository into `destination`, replacing an older
    /// clone. With a ref, tries `--branch` first (a branch or tag), then
    /// fetches the ref by name (a commit).
    pub fn clone_into(&self, destination: &Path) -> Result<(), String> {
        if destination.exists() {
            fs::remove_dir_all(destination)
                .map_err(|error| format!("cannot clear {}: {error}", destination.display()))?;
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
        }
        if let Some(reference) = &self.reference {
            match clone_once(&self.clone_url(), Some(reference.as_str()), destination) {
                Ok(()) => return Ok(()),
                Err(_) => {
                    // Not a branch or tag: maybe a commit id. Clone the
                    // default branch, then fetch the ref itself.
                    if destination.exists() {
                        let _ = fs::remove_dir_all(destination);
                    }
                }
            }
        }
        clone_once(&self.clone_url(), None, destination)?;
        if let Some(reference) = &self.reference {
            fetch_and_checkout(destination, reference)?;
        }
        Ok(())
    }
}

fn valid_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn clone_once(url: &str, branch: Option<&str>, destination: &Path) -> Result<(), String> {
    let mut command = Command::new("git");
    command.args(["clone", "--depth", "1"]);
    if let Some(branch) = branch {
        command.args(["--branch", branch]);
    }
    command.arg(url).arg(destination);
    let output = command
        .output()
        .map_err(|error| format!("cannot run git clone: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "git clone failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

fn fetch_and_checkout(destination: &Path, reference: &str) -> Result<(), String> {
    for args in [
        vec!["fetch", "--depth", "1", "origin", reference],
        vec!["checkout", "--detach", "FETCH_HEAD"],
    ] {
        let output = Command::new("git")
            .arg("-C")
            .arg(destination)
            .args(args.iter().copied())
            .output()
            .map_err(|error| format!("cannot run git {}: {error}", args[0]))?;
        if !output.status.success() {
            return Err(format!(
                "git {} {} failed: {}",
                args[0],
                reference,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_plain_repository_link() {
        let target = GithubTarget::parse("https://github.com/SimonSchubert/omalauncher").unwrap();
        assert_eq!(target.owner, "SimonSchubert");
        assert_eq!(target.repo, "omalauncher");
        assert_eq!(target.reference, None);
        assert_eq!(target.subdir, None);
    }

    #[test]
    fn parses_a_tree_link_with_a_subdirectory() {
        let target =
            GithubTarget::parse("https://github.com/CogitoGITHUB/subnet/tree/main/subnet-engine/runpm/")
                .unwrap();
        assert_eq!(target.owner, "CogitoGITHUB");
        assert_eq!(target.repo, "subnet");
        assert_eq!(target.reference.as_deref(), Some("main"));
        assert_eq!(target.subdir.as_deref(), Some("subnet-engine/runpm"));
    }

    #[test]
    fn parses_the_scp_form_and_the_git_suffix() {
        let target = GithubTarget::parse("git@github.com:owner/repo.git").unwrap();
        assert_eq!(target.owner, "owner");
        assert_eq!(target.repo, "repo");
    }

    #[test]
    fn refuses_a_link_that_is_not_github() {
        assert!(GithubTarget::parse("https://gitlab.com/owner/repo").is_err());
        assert!(GithubTarget::parse("").is_err());
    }
}
