// source-url-check.rs -- the url check for lockfile and manifest entries:
// a local: url (a folder on this machine, see local-source-pin.rs) passes,
// everything else must be a valid git URL. git/ and the vault keep the
// strict check_git_url, so nothing local ever reaches a git command.

use crate::git::git_env::check_git_url;

/// A `local:` url or a valid git URL; anything else is refused.
pub fn check_source_url(url: &str) {
    if !(url.starts_with("local:") && url.chars().count() > 6) {
        check_git_url(url);
    }
}
