//! One job: a track file on disk, and the tracks it holds.
//!
//! A track includes other tracks (their steps appear in it), and a chain
//! is a track after another. Every read is checked for a loop and a depth
//! limit, and a loop is refused by naming it.

use std::path::{Path, PathBuf};

use crate::model_progress::{read_track, Reference, Track};

/// How deep includes and chains may nest.
pub const DEPTH_LIMIT: usize = 8;

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn loop_error(kind: &str, stack: &[PathBuf], path: &Path) -> String {
    let mut names: Vec<String> = stack.iter().map(|p| name_of(p)).collect();
    names.push(name_of(path));
    format!("{} loop: {}", kind, names.join(" -> "))
}

pub fn load(path: &Path) -> Result<Track, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {}", path.display(), e))?;
    Ok(read_track(&text))
}

/// The references of a track with every include expanded in place.
pub fn expand(path: &Path, stack: &mut Vec<PathBuf>) -> Result<Vec<Reference>, String> {
    let here = canonical(path);
    if stack.contains(&here) {
        return Err(loop_error("include", stack, path));
    }
    if stack.len() >= DEPTH_LIMIT {
        return Err(format!(
            "include depth limit {} reached at {}",
            DEPTH_LIMIT,
            path.display()
        ));
    }
    stack.push(here);
    let track = load(path)?;
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    let mut out: Vec<Reference> = Vec::new();
    for include in &track.include {
        out.extend(expand(&folder.join(include), stack)?);
    }
    out.extend(track.refs.clone());
    stack.pop();
    Ok(out)
}

/// The chain from a start track: it, then its next ones, in order.
pub fn chain(start: &Path) -> Result<Vec<PathBuf>, String> {
    let mut stack: Vec<PathBuf> = Vec::new();
    let mut out: Vec<PathBuf> = Vec::new();
    let mut at = start.to_path_buf();
    loop {
        let here = canonical(&at);
        if stack.contains(&here) {
            return Err(loop_error("chain", &stack, &at));
        }
        if stack.len() >= DEPTH_LIMIT {
            return Err(format!(
                "chain depth limit {} reached at {}",
                DEPTH_LIMIT,
                at.display()
            ));
        }
        stack.push(here);
        let track = load(&at)?;
        let folder = at.parent().unwrap_or_else(|| Path::new("."));
        out.push(at.clone());
        match track.next.first() {
            Some(next) => at = folder.join(next),
            None => break,
        }
    }
    Ok(out)
}

/// The tracks that run beside a track, from its parallel declaration.
pub fn parallel(path: &Path) -> Result<Vec<PathBuf>, String> {
    let track = load(path)?;
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    Ok(track.parallel.iter().map(|p| folder.join(p)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(name: &str, body: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("runfile-tracks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        path
    }

    #[test]
    fn an_include_brings_its_steps() {
        write("inner.run", "title start\nInner\ntitle end\nreference start\ntarget: inner-step\nreference end\n");
        let outer = write("outer.run", "title start\ninclude: inner.run\nOuter\ntitle end\nreference start\ntarget: outer-step\nreference end\n");
        let mut stack: Vec<PathBuf> = Vec::new();
        let refs = expand(&outer, &mut stack).unwrap();
        let targets: Vec<String> = refs.into_iter().map(|r| r.target).collect();
        assert_eq!(targets, vec!["inner-step", "outer-step"]);
    }

    #[test]
    fn an_include_loop_is_named() {
        write("a.run", "title start\ninclude: b.run\nA\ntitle end\n");
        let b = write("b.run", "title start\ninclude: a.run\nB\ntitle end\n");
        let mut stack: Vec<PathBuf> = Vec::new();
        let err = expand(&b, &mut stack).unwrap_err();
        assert!(err.contains("include loop"), "{}", err);
        assert!(err.contains("b.run") && err.contains("a.run"), "{}", err);
    }

    #[test]
    fn a_chain_follows_next() {
        write("two.run", "title start\nTwo\ntitle end\n");
        write("one.run", "title start\nnext: two.run\nOne\ntitle end\n");
        let start = write("zero.run", "title start\nnext: one.run\nZero\ntitle end\n");
        let paths = chain(&start).unwrap();
        assert_eq!(paths.len(), 3);
        assert!(paths[2].ends_with("two.run"));
    }
}
