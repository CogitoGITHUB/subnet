//! One job: what the undo view asks of git and of text -- run a git command,
//! read its output, and cut, count or find in text.
//!
//! The meaning side keeps the two answers that cannot cross the wire: a port
//! to read (undo-slurp) and the git program found when the module loads
//! (undo-git-exe). Everything else is answered here.
#![allow(dead_code)]

use std::io::Read;
use std::process::{Command, Stdio};

use serde_json::Value;

/// The git program on PATH, if there is one.
pub fn git_exe() -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join("git");
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

/// Everything a reader has left, as text. Git output is text; bytes that are
/// not UTF-8 become the replacement character, as the wire carries text.
pub fn slurp(mut reader: impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = reader.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// What `git -C dir -c core.quotepath=off args...` wrote on its output, when
/// it exits zero; None when git is missing, cannot start, or fails.
pub fn git(dir: &str, args: &[String]) -> Option<String> {
    let exe = git_exe()?;
    let output = Command::new(exe)
        .arg("-C")
        .arg(dir)
        .arg("-c")
        .arg("core.quotepath=off")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let out = slurp(output.stdout.as_slice());
    let _voice = slurp(output.stderr.as_slice());
    if output.status.success() {
        Some(out)
    } else {
        None
    }
}

/// A number as two digits at least: 5 is "05", 10 stays "10".
pub fn two(n: i64) -> String {
    if n < 10 {
        format!("0{}", n)
    } else {
        n.to_string()
    }
}

/// Seconds since the epoch as MM-DD HH:MM. The caller adds the zone offset,
/// because only the meaning side knows the local zone.
pub fn when_text(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    let (_, month, day) = civil_from_days(days);
    format!(
        "{}-{} {}:{}",
        two(month),
        two(day),
        two(rest / 3600),
        two((rest % 3600) / 60)
    )
}

/// The year, month and day of a day count since 1970-01-01, by Howard
/// Hinnant's civil calendar arithmetic.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// The first n characters of a text, or the whole text when it is shorter.
pub fn cut(text: &str, n: i64) -> String {
    if n <= 0 {
        return String::new();
    }
    match text.char_indices().nth(n as usize) {
        Some((at, _)) => text[..at].to_string(),
        None => text.to_string(),
    }
}

/// The first n items of a list, or fewer when it is shorter.
pub fn first<T: Clone>(n: i64, list: &[T]) -> Vec<T> {
    if n <= 0 {
        return Vec::new();
    }
    list.iter().take(n as usize).cloned().collect()
}

/// Where an item first appears in a list.
pub fn index<T: PartialEq>(id: &T, list: &[T]) -> Option<usize> {
    list.iter().position(|item| item == id)
}

/// How many bytes a text takes when written as UTF-8.
pub fn blen(text: &str) -> usize {
    text.len()
}

/// A JSON value from the text the wire carries; null when it is not JSON.
pub fn value_from_json(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

/// A list of JSON values from the text the wire carries.
pub fn values_from_json(text: &str) -> Vec<Value> {
    serde_json::from_str(text).unwrap_or_default()
}

/// The strings of a JSON list, for a command's arguments.
pub fn texts_from_json(text: &str) -> Vec<String> {
    values_from_json(text)
        .into_iter()
        .map(|value| match value {
            Value::String(text) => text,
            other => other.to_string(),
        })
        .collect()
}

/// A JSON value as the text the wire carries.
pub fn value_to_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| String::from("null"))
}

/// A list of JSON values as the text the wire carries.
pub fn values_to_json(values: &[Value]) -> String {
    serde_json::to_string(values).unwrap_or_else(|_| String::from("[]"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_reader_is_slurped_whole() {
        assert_eq!(slurp(Cursor::new(b"hello".to_vec())), "hello");
        assert_eq!(slurp(Cursor::new(Vec::new())), "");
        assert_eq!(slurp(Cursor::new(vec![0x68, 0x69])), "hi");
    }

    #[test]
    fn a_small_number_gets_a_leading_zero() {
        assert_eq!(two(0), "00");
        assert_eq!(two(5), "05");
        assert_eq!(two(9), "09");
        assert_eq!(two(10), "10");
        assert_eq!(two(31), "31");
    }

    #[test]
    fn seconds_become_a_month_day_and_time() {
        assert_eq!(when_text(0), "01-01 00:00");
        assert_eq!(when_text(59), "01-01 00:00");
        assert_eq!(when_text(60), "01-01 00:01");
        assert_eq!(when_text(3_600), "01-01 01:00");
        assert_eq!(when_text(1_700_000_000), "11-14 22:13");
        // A leap day, and a moment before the epoch.
        assert_eq!(when_text(1_709_164_800), "02-29 00:00");
        assert_eq!(when_text(-1), "12-31 23:59");
    }

    #[test]
    fn a_long_text_is_cut_by_characters() {
        assert_eq!(cut("hello", 3), "hel");
        assert_eq!(cut("hello", 5), "hello");
        assert_eq!(cut("hello", 9), "hello");
        assert_eq!(cut("héllo", 2), "hé");
        assert_eq!(cut("hello", 0), "");
        assert_eq!(cut("", 3), "");
    }

    #[test]
    fn the_first_items_of_a_list() {
        let list = vec!["a", "b", "c"];
        assert_eq!(first(2, &list), vec!["a", "b"]);
        assert_eq!(first(0, &list), Vec::<&str>::new());
        assert_eq!(first(-1, &list), Vec::<&str>::new());
        assert_eq!(first(9, &list), list);
    }

    #[test]
    fn an_item_is_found_at_its_index() {
        let list = vec!["one", "two"];
        assert_eq!(index(&"two", &list), Some(1));
        assert_eq!(index(&"none", &list), None);
        assert_eq!(index(&"one", &[] as &[&str]), None);
    }

    #[test]
    fn the_byte_length_is_the_utf8_length() {
        assert_eq!(blen(""), 0);
        assert_eq!(blen("abc"), 3);
        assert_eq!(blen("é"), 2);
    }

    #[test]
    fn a_list_crosses_the_wire_as_json() {
        let list = values_from_json("[\"a\",\"b\"]");
        assert_eq!(list.len(), 2);
        assert_eq!(value_to_json(&list[0]), "\"a\"");
        assert_eq!(values_to_json(&list), "[\"a\",\"b\"]");
        assert!(values_from_json("not json").is_empty());
        assert_eq!(texts_from_json("[\"x\",2]"), vec!["x", "2"]);
        assert_eq!(value_from_json("true"), Value::Bool(true));
    }

    #[test]
    fn git_answers_only_when_it_succeeds() {
        if git_exe().is_none() {
            return;
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("undo-git-test-{}-{}", std::process::id(), stamp));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.to_string_lossy().into_owned();
        assert!(git(&path, &["init".to_string()]).is_some());
        assert_eq!(
            git(
                &path,
                &["rev-parse".to_string(), "--is-inside-work-tree".to_string()]
            ),
            Some("true\n".to_string())
        );
        assert_eq!(
            git(
                &path,
                &[
                    "rev-parse".to_string(),
                    "--verify".to_string(),
                    "no-such-ref".to_string()
                ]
            ),
            None
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
