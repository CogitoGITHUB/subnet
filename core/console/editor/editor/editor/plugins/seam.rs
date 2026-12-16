//! One job: the plugin seam's vocabulary and its request and answer files.
//!
//! A plugin call has a name and a meaning ("describe", "read-file", ...).
//! A request is one JSON line, {"call": ..., "args": ...}, written to a path
//! a plugin watches; an answer is the JSON that the plugin wrote back, if it
//! wrote any. Reading a request or an answer never panics: a file that is
//! missing, empty or not JSON is simply no answer.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

/// Every call a plugin may be asked, with what it means.
pub const CALLS: &[(&str, &str)] = &[
    ("describe", "the plugin says what it is and what it provides"),
    ("read-file", "the plugin answers the text of a file"),
    ("insert-text", "the plugin puts text into the buffer"),
    ("save-file", "the plugin writes the buffer to a file"),
];

/// The name of every call, in the order CALLS lists them.
pub fn call_names() -> Vec<&'static str> {
    CALLS.iter().map(|(name, _)| *name).collect()
}

/// The meaning of a call, or None when no call has that name.
pub fn meaning(call: &str) -> Option<&'static str> {
    CALLS
        .iter()
        .find(|(name, _)| *name == call)
        .map(|(_, meaning)| *meaning)
}

/// Whether a call is one a plugin may be asked.
pub fn known(call: &str) -> bool {
    meaning(call).is_some()
}

/// The directory that holds a path, as far as there is one.
fn place_of(path: &Path) -> Option<PathBuf> {
    match path.parent() {
        Some(directory) if !directory.as_os_str().is_empty() => Some(directory.to_path_buf()),
        _ => None,
    }
}

/// Make the directory that holds a path, if it is not there yet; the path
/// itself is left alone and given back.
pub fn ensure_place(path: &str) -> Result<String, String> {
    let path = PathBuf::from(path);
    if let Some(directory) = place_of(&path) {
        if !directory.exists() {
            std::fs::create_dir_all(&directory)
                .map_err(|why| format!("the directory cannot be made: {}: {}", directory.display(), why))?;
        }
    }
    Ok(path.to_string_lossy().to_string())
}

/// Write one request line: the call and its arguments as JSON.
pub fn request(path: &str, call: &str, args: &str) -> Result<String, String> {
    let args: serde_json::Value = serde_json::from_str(args)
        .map_err(|why| format!("the arguments are not JSON: {}", why))?;
    let placed = ensure_place(path)?;
    let line = serde_json::json!({ "call": call, "args": args });
    std::fs::write(&placed, format!("{}\n", line))
        .map_err(|why| format!("the request cannot be written: {}: {}", placed, why))?;
    Ok(placed)
}

/// The JSON a plugin answered, or None when the file is missing, empty or
/// not JSON at all.
pub fn answer(path: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    Some(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("seam-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_calls_have_names_and_meanings() {
        assert_eq!(
            call_names(),
            vec!["describe", "read-file", "insert-text", "save-file"]
        );
        assert!(known("describe"));
        assert!(known("save-file"));
        assert!(!known("fly"));
        assert_eq!(
            meaning("read-file"),
            Some("the plugin answers the text of a file")
        );
        assert_eq!(meaning("fly"), None);
    }

    #[test]
    fn a_place_is_made_for_the_request() {
        let dir = sample_dir("place");
        let path = dir.join("deep").join("more").join("request.json");
        let placed = ensure_place(path.to_str().unwrap()).unwrap();
        assert_eq!(placed, path.to_string_lossy());
        assert!(path.parent().unwrap().is_dir());
        // A path with no directory is already placed.
        assert_eq!(ensure_place("seam.json").unwrap(), "seam.json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_request_is_one_json_line() {
        let dir = sample_dir("request");
        let path = dir.join("wire").join("request.json");
        let saved = request(path.to_str().unwrap(), "read-file", r#"{"path":"a.txt"}"#).unwrap();
        assert_eq!(saved, path.to_string_lossy());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with('\n'));
        let value: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(value["call"], "read-file");
        assert_eq!(value["args"]["path"], "a.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_request_that_is_not_json_writes_nothing() {
        let dir = sample_dir("bad-request");
        let path = dir.join("request.json");
        assert!(request(path.to_str().unwrap(), "describe", "not json").is_err());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_answer_is_the_json_that_is_there() {
        let dir = sample_dir("answer");
        let path = dir.join("answer.json");
        assert_eq!(answer(path.to_str().unwrap()), None);
        std::fs::write(&path, "  \n").unwrap();
        assert_eq!(answer(path.to_str().unwrap()), None);
        std::fs::write(&path, "not json").unwrap();
        assert_eq!(answer(path.to_str().unwrap()), None);
        std::fs::write(&path, " {\"ok\": true, \"data\": {\"text\": \"hi\"}} \n").unwrap();
        let got = answer(path.to_str().unwrap()).unwrap();
        let value: serde_json::Value = serde_json::from_str(&got).unwrap();
        assert_eq!(value["ok"], true);
        assert_eq!(value["data"]["text"], "hi");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
