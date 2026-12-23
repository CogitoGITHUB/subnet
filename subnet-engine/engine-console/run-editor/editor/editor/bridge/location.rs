//! One job: find the FILE engine's binary for a directory.
//!
//! The binary sits under a project root as FILE/runfile/target/debug/runfile.
//! A binary named in RUNFILE_BIN wins when it is really there; otherwise the
//! search climbs from the directory, and the prefix installed under
//! XDG_DATA_HOME (or ~/.local/share) is the last place tried.
//!
//! A path counts as a file only when it is not a directory: Racket's
//! file-exists? says #t for a fifo or a symlink and #f for a directory, and
//! this side answers the same.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// The names under a project root where the FILE engine's binary sits.
///
/// Kept in step with runfile-tail in bridge/location.rkt: the shim exports it.
pub const RUNFILE_TAIL: [&str; 5] = ["FILE", "runfile", "target", "debug", "runfile"];

/// The places the search looks: the directory and the nine parents above it.
const SEARCH_DEPTH: usize = 10;

fn is_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => !meta.is_dir(),
        Err(_) => false,
    }
}

/// path->complete-path: a relative directory is read from the current one.
fn complete(dir: &str) -> PathBuf {
    let path = Path::new(dir);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        match env::current_dir() {
            Ok(cwd) => cwd.join(path),
            Err(_) => path.to_path_buf(),
        }
    }
}

fn tail_path(root: &Path) -> PathBuf {
    let mut path = root.to_path_buf();
    for name in RUNFILE_TAIL {
        path.push(name);
    }
    path
}

/// runfile-bin-search: the named binary, else the one under DIR or a parent.
pub fn search(dir: &str, named: Option<&str>) -> Option<String> {
    if let Some(named) = named {
        if !named.is_empty() && is_file(Path::new(named)) {
            return Some(named.to_string());
        }
    }
    let mut here = complete(dir);
    for _ in 0..SEARCH_DEPTH {
        let candidate = tail_path(&here);
        if is_file(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
        match here.parent() {
            Some(parent) => here = parent.to_path_buf(),
            None => return None,
        }
    }
    None
}

/// The installed prefix: DATA/state/prefix/runfile/current/bin/runfile.
pub fn installed(data: &str) -> Option<String> {
    let state = format!("{}/state/prefix/runfile/current/bin/runfile", data);
    if is_file(Path::new(&state)) {
        Some(state)
    } else {
        None
    }
}

/// The data home: XDG_DATA_HOME when it names one, else HOME/.local/share.
pub fn data_home(xdg: Option<&str>, home: Option<&str>) -> Option<String> {
    match xdg {
        Some(xdg) if !xdg.is_empty() => Some(xdg.to_string()),
        _ => home.map(|home| format!("{}/.local/share", home)),
    }
}

/// runfile-bin-from, from its parts: the search first, the prefix after it.
pub fn from_parts(dir: &str, named: Option<&str>, data: Option<&str>) -> Option<String> {
    search(dir, named).or_else(|| data.and_then(installed))
}

/// runfile-bin-from: RUNFILE_BIN, the search, then the installed prefix.
pub fn runfile_bin_from(dir: &str) -> Option<String> {
    let named = env::var("RUNFILE_BIN").ok();
    let xdg = env::var("XDG_DATA_HOME").ok();
    let home = env::var("HOME").ok();
    let data = data_home(xdg.as_deref(), home.as_deref());
    from_parts(dir, named.as_deref(), data.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNT: AtomicUsize = AtomicUsize::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> TempDir {
            let mut path = std::env::temp_dir();
            path.push(format!(
                "editor-location-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::SeqCst)
            ));
            fs::create_dir_all(&path).unwrap();
            TempDir { path }
        }

        fn at(&self, tail: &[&str]) -> PathBuf {
            let mut path = self.path.clone();
            for name in tail {
                path.push(name);
            }
            path
        }

        fn touch(&self, tail: &[&str]) -> PathBuf {
            let path = self.at(tail);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&path, "").unwrap();
            path
        }

        fn text(&self) -> String {
            self.path.to_string_lossy().into_owned()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn binary(work: &TempDir) -> PathBuf {
        work.touch(&RUNFILE_TAIL)
    }

    fn text(path: &Path) -> String {
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn the_tail_names_the_binary() {
        assert_eq!(RUNFILE_TAIL, ["FILE", "runfile", "target", "debug", "runfile"]);
        assert_eq!(
            tail_path(Path::new("/root")),
            PathBuf::from("/root/FILE/runfile/target/debug/runfile")
        );
    }

    #[test]
    fn the_binary_is_found_in_the_directory() {
        let work = TempDir::new();
        let found = binary(&work);
        assert_eq!(search(&work.text(), None), Some(text(&found)));
    }

    #[test]
    fn the_search_climbs_to_a_parent() {
        let work = TempDir::new();
        let found = binary(&work);
        let deep = work.at(&["a", "b", "c"]);
        fs::create_dir_all(&deep).unwrap();
        assert_eq!(search(&text(&deep), None), Some(text(&found)));
    }

    #[test]
    fn the_search_looks_ten_places_and_no_more() {
        let work = TempDir::new();
        let found = binary(&work);
        let nine = ["a", "b", "c", "d", "e", "f", "g", "h", "i"];
        let ten = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
        let nine_deep = work.at(&nine);
        let ten_deep = work.at(&ten);
        fs::create_dir_all(&ten_deep).unwrap();
        assert_eq!(search(&text(&nine_deep), None), Some(text(&found)));
        assert_eq!(search(&text(&ten_deep), None), None);
    }

    #[test]
    fn a_named_binary_wins_when_it_is_there() {
        let work = TempDir::new();
        let named = work.touch(&["elsewhere", "runfile"]);
        let named_text = text(&named);
        assert_eq!(search(&work.text(), Some(&named_text)), Some(named_text));
    }

    #[test]
    fn a_missing_name_falls_through_to_the_search() {
        let work = TempDir::new();
        let found = binary(&work);
        assert_eq!(
            search(&work.text(), Some("/definitely/not/here")),
            Some(text(&found))
        );
        assert_eq!(search(&work.text(), Some("")), Some(text(&found)));
    }

    #[test]
    fn a_directory_is_not_a_binary() {
        let work = TempDir::new();
        fs::create_dir_all(work.at(&RUNFILE_TAIL)).unwrap();
        assert_eq!(search(&work.text(), None), None);
    }

    #[test]
    fn the_installed_prefix_is_the_data_home_state() {
        let work = TempDir::new();
        let data = work.text();
        assert_eq!(installed(&data), None);
        let state = work.touch(&["state", "prefix", "runfile", "current", "bin", "runfile"]);
        assert_eq!(installed(&data), Some(text(&state)));
    }

    #[test]
    fn a_data_home_is_xdg_when_it_names_one() {
        assert_eq!(data_home(Some("/data"), Some("/home/me")), Some("/data".to_string()));
        assert_eq!(
            data_home(Some(""), Some("/home/me")),
            Some("/home/me/.local/share".to_string())
        );
        assert_eq!(
            data_home(None, Some("/home/me")),
            Some("/home/me/.local/share".to_string())
        );
        assert_eq!(data_home(None, None), None);
        assert_eq!(data_home(Some(""), None), None);
    }

    #[test]
    fn the_search_comes_before_the_installed_prefix() {
        let work = TempDir::new();
        let found = binary(&work);
        let data = work.at(&["data"]);
        let state = data.join("state/prefix/runfile/current/bin/runfile");
        fs::create_dir_all(state.parent().unwrap()).unwrap();
        fs::write(&state, "").unwrap();
        let data_text = text(&data);
        assert_eq!(
            from_parts(&work.text(), None, Some(&data_text)),
            Some(text(&found))
        );

        let bare = TempDir::new();
        assert_eq!(
            from_parts(&bare.text(), None, Some(&data_text)),
            Some(text(&state))
        );
        assert_eq!(from_parts(&bare.text(), None, None), None);
    }
}
