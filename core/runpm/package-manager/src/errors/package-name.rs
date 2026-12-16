//! package-name.rs -- package name validation (D-8). Pure, no I/O.

/// Returns `true` when `v` is a valid package name (D-8).
///
/// A valid name matches `[a-z0-9][a-z0-9-]*`: it starts with a lowercase
/// ASCII letter or digit and continues with lowercase ASCII letters,
/// digits, or hyphens. Empty strings and strings containing any other
/// character are rejected.
pub fn is_package_name(v: impl AsRef<str>) -> bool {
    let v = v.as_ref();
    let mut bytes = v.bytes();
    match bytes.next() {
        Some(b) if b.is_ascii_lowercase() || b.is_ascii_digit() => {}
        _ => return false,
    }
    bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
