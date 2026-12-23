//! One job: the small helpers every module shares, as far as they are pure.
//!
//! A path is split the way `split-path` splits one on Unix: repeated
//! separators fold in the directory it answers, `.` and `..` keep their names
//! (`same` and `up`), a trailing separator makes the last element a
//! directory, and a lone element has the relative directory for a base.
//! `path-parts` completes and simplifies a path first, so a relative one is
//! read against the working directory, and `find-relative-path` walks the
//! common front of two of them.
//!
//! Text that came off a port crosses as bytes: `lines-of` splits them the way
//! `read-line` does in `'any` mode (a line ends at `\n`, `\r` or `\r\n`, and
//! the end of the text ends the last line), and `bytes-to-string` decodes
//! UTF-8 with `?` in place of every byte that is not part of a character.
#![allow(dead_code)]

/// Where a path's last element sits: nowhere (the root), beside the working
/// directory (a lone relative element), or in a directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Base {
    /// The path is the root, so it has no base.
    Root,
    /// The last element is relative, with no directory before it.
    Relative,
    /// The directory the last element is in, ending with a separator.
    Directory(String),
}

/// The last element a path names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Name {
    /// A real element, such as "file.txt".
    Element(String),
    /// `.`
    Same,
    /// `..`
    Up,
}

/// Split a path the way Racket's `split-path` splits one on Unix: the base,
/// the last name, and whether the path names a directory.
pub fn split_path(p: &str) -> (Base, Name, bool) {
    let bytes = p.as_bytes();
    if p.is_empty() {
        return (Base::Relative, Name::Same, true);
    }
    if bytes.iter().all(|b| *b == b'/') {
        return (Base::Root, Name::Element("/".to_string()), true);
    }
    let absolute = p.starts_with('/');
    let ends_with_separator = p.ends_with('/');
    let mut elements: Vec<&str> = p.split('/').filter(|part| !part.is_empty()).collect();
    let last = elements.pop().unwrap_or("");
    let name = match last {
        "." => Name::Same,
        ".." => Name::Up,
        other => Name::Element(other.to_string()),
    };
    let is_directory = ends_with_separator || matches!(name, Name::Same | Name::Up);
    let base = if elements.is_empty() {
        if absolute {
            Base::Directory("/".to_string())
        } else {
            Base::Relative
        }
    } else {
        let mut text = String::new();
        if absolute {
            text.push('/');
        }
        text.push_str(&elements.join("/"));
        text.push('/');
        Base::Directory(text)
    };
    (base, name, is_directory)
}

/// The last element of a path that is not a directory, or None.
pub fn file_name_from_path(p: &str) -> Option<String> {
    let (_, name, is_directory) = split_path(p);
    match name {
        Name::Element(element) if !is_directory => Some(element),
        _ => None,
    }
}

/// The directory of a path: the path itself when it names a directory, else
/// the base split-path found, else None for a lone relative element.
pub fn path_only(p: &str) -> Option<String> {
    let (base, _, is_directory) = split_path(p);
    if is_directory {
        return Some(p.to_string());
    }
    match base {
        Base::Directory(directory) => Some(directory),
        _ => None,
    }
}

/// The elements of a path, completed against the working directory and
/// simplified (`.`, `..` and repeated separators folded away), with the root
/// as the first element.
pub fn path_parts(p: &str) -> Vec<String> {
    let absolute = if p.starts_with('/') {
        p.to_string()
    } else {
        let current = std::env::current_dir()
            .map(|dir| dir.to_string_lossy().to_string())
            .unwrap_or_default();
        format!("{}/{}", current.trim_end_matches('/'), p)
    };
    let mut elements: Vec<String> = Vec::new();
    for part in absolute.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                elements.pop();
            }
            other => elements.push(other.to_string()),
        }
    }
    let mut parts = vec!["/".to_string()];
    parts.extend(elements);
    parts
}

/// The path of `file` seen from `root`: its elements after the common front,
/// with `..` for each element left in `root` and `.` when nothing is left.
/// When the two share no front at all, the file is answered unchanged.
pub fn find_relative_path(root: &str, file: &str) -> String {
    let root_parts = path_parts(root);
    let mut a = root_parts.clone();
    let mut b = path_parts(file);
    while !a.is_empty() && !b.is_empty() && a[0] == b[0] {
        a.remove(0);
        b.remove(0);
    }
    if !a.is_empty() && a.len() == root_parts.len() {
        return file.to_string();
    }
    let mut out: Vec<String> = Vec::new();
    for _ in 0..a.len() {
        out.push("..".to_string());
    }
    if b.is_empty() {
        out.push(".".to_string());
    } else {
        out.extend(b);
    }
    out.join("/")
}

/// Bytes as their lines, read the way `read-line` reads in `'any` mode: a
/// line ends at `\n`, `\r` or `\r\n`, the separators are not kept, and the
/// end of the bytes ends the last line. A byte that is not UTF-8 reads as the
/// replacement character, as Racket's reader makes it.
pub fn lines_of(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => lines.push(std::mem::take(&mut current)),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                lines.push(std::mem::take(&mut current));
            }
            other => current.push(other),
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Bytes as UTF-8 text with `?` for every byte that is not part of a
/// character, the way `bytes->string/utf-8` does with an error character: a
/// valid character keeps its bytes, and each byte of a broken sequence is one
/// `?`.
pub fn bytes_to_string(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut at = 0;
    while at < bytes.len() {
        let mut decoded = None;
        for length in 1..=4 {
            let end = (at + length).min(bytes.len());
            if end <= at {
                break;
            }
            if let Ok(text) = std::str::from_utf8(&bytes[at..end]) {
                if let Some(c) = text.chars().next() {
                    decoded = Some(c);
                    break;
                }
            }
        }
        match decoded {
            Some(c) => {
                out.push(c);
                at += c.len_utf8();
            }
            None => {
                out.push('?');
                at += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(p: &str) -> (Base, Name, bool) {
        split_path(p)
    }

    fn directory(text: &str) -> Base {
        Base::Directory(text.to_string())
    }

    fn element(text: &str) -> Name {
        Name::Element(text.to_string())
    }

    #[test]
    fn a_path_splits_into_a_base_a_name_and_a_kind() {
        assert_eq!(split("/a/b"), (directory("/a/"), element("b"), false));
        assert_eq!(split("/a/b/"), (directory("/a/"), element("b"), true));
        assert_eq!(split("/"), (Base::Root, element("/"), true));
        assert_eq!(split("//"), (Base::Root, element("/"), true));
        assert_eq!(split("a"), (Base::Relative, element("a"), false));
        assert_eq!(split("a/b"), (directory("a/"), element("b"), false));
        assert_eq!(split("."), (Base::Relative, Name::Same, true));
        assert_eq!(split(".."), (Base::Relative, Name::Up, true));
        assert_eq!(split("//a//b"), (directory("/a/"), element("b"), false));
        assert_eq!(split("/a/../b"), (directory("/a/../"), element("b"), false));
        assert_eq!(split("a/"), (Base::Relative, element("a"), true));
        assert_eq!(split("./a"), (directory("./"), element("a"), false));
        assert_eq!(split("../a"), (directory("../"), element("a"), false));
        assert_eq!(split("a/."), (directory("a/"), Name::Same, true));
        assert_eq!(split("///a"), (directory("/"), element("a"), false));
        assert_eq!(split("a/b/../c"), (directory("a/b/../"), element("c"), false));
        assert_eq!(split("/."), (directory("/"), Name::Same, true));
        assert_eq!(split("/.."), (directory("/"), Name::Up, true));
        assert_eq!(split("a/./b"), (directory("a/./"), element("b"), false));
    }

    #[test]
    fn only_a_file_element_has_a_file_name() {
        assert_eq!(file_name_from_path("/a/b"), Some("b".to_string()));
        assert_eq!(file_name_from_path("a"), Some("a".to_string()));
        assert_eq!(file_name_from_path("//a//b"), Some("b".to_string()));
        assert_eq!(file_name_from_path("/a/b/"), None);
        assert_eq!(file_name_from_path("/"), None);
        assert_eq!(file_name_from_path("."), None);
        assert_eq!(file_name_from_path("a/.."), None);
    }

    #[test]
    fn a_directory_keeps_its_own_path_and_a_file_its_base() {
        assert_eq!(path_only("/a/b"), Some("/a/".to_string()));
        assert_eq!(path_only("/a/b/"), Some("/a/b/".to_string()));
        assert_eq!(path_only("/"), Some("/".to_string()));
        assert_eq!(path_only("."), Some(".".to_string()));
        assert_eq!(path_only("a/b"), Some("a/".to_string()));
        assert_eq!(path_only("./a"), Some("./".to_string()));
        assert_eq!(path_only("//a//b"), Some("/a/".to_string()));
        assert_eq!(path_only("a"), None);
    }

    #[test]
    fn parts_complete_simplify_and_keep_the_root() {
        assert_eq!(path_parts("/"), vec!["/".to_string()]);
        assert_eq!(
            path_parts("/a//b/./c/.."),
            vec!["/".to_string(), "a".to_string(), "b".to_string()]
        );
        assert_eq!(
            path_parts("/../x"),
            vec!["/".to_string(), "x".to_string()]
        );
    }

    #[test]
    fn a_relative_path_walks_the_common_front() {
        assert_eq!(find_relative_path("/a/b", "/a/c"), "../c");
        assert_eq!(find_relative_path("/a/b", "/a/b"), ".");
        assert_eq!(find_relative_path("/a/b", "/a"), "../.");
        assert_eq!(find_relative_path("/", "/a/b"), "a/b");
        assert_eq!(find_relative_path("/a", "/a/../x"), "../x");
        assert_eq!(find_relative_path("/a/b", "/a/b/../c"), "../c");
        assert_eq!(find_relative_path("/a/b/", "/a/b/c/"), "c");
        assert_eq!(find_relative_path("/a/b", "/x/y"), "../../x/y");
    }

    #[test]
    fn lines_end_at_any_separator() {
        assert_eq!(lines_of(b""), Vec::<String>::new());
        assert_eq!(lines_of(b"a\nb\n"), vec!["a", "b"]);
        assert_eq!(lines_of(b"a\nb"), vec!["a", "b"]);
        assert_eq!(lines_of(b"a\r\nb"), vec!["a", "b"]);
        assert_eq!(lines_of(b"a\rb"), vec!["a", "b"]);
        assert_eq!(lines_of(b"\n"), vec![""]);
        assert_eq!(lines_of(b"a\n\n"), vec!["a", ""]);
        assert_eq!(lines_of(b"\r\n"), vec![""]);
    }

    #[test]
    fn an_invalid_byte_is_a_question_mark() {
        assert_eq!(bytes_to_string(b""), "");
        assert_eq!(bytes_to_string("ok".as_bytes()), "ok");
        assert_eq!(bytes_to_string("é".as_bytes()), "é");
        assert_eq!(bytes_to_string(&[0xff]), "?");
        assert_eq!(bytes_to_string(&[0xff, 0xfe]), "??");
        assert_eq!(bytes_to_string(&[0xc3]), "?");
        assert_eq!(bytes_to_string(&[0xc3, 0x28]), "?(");
        assert_eq!(bytes_to_string(&[0xe2, 0x28, 0xa1]), "?(?");
        assert_eq!(bytes_to_string(&[0xf0, 0x9f, 0x92]), "???");
        assert_eq!(bytes_to_string(&[0xc0, 0xaf]), "??");
    }
}
