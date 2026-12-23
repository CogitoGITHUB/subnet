// cargo-config.rs -- the phone's cargo speed settings survive a reinstall:
// every runpm run checks that the global cargo config exists and writes
// the defaults when it is gone.
//
// An existing file is never touched. Its owner tunes it (jobs, a target
// dir, a linker), and a package manager that rewrote it would be the
// thing losing the settings it is supposed to protect. Only a missing
// config is restored, which is exactly the case where nothing can be
// lost by writing.

use std::fs;
use std::path::PathBuf;

/// The defaults this machine builds with: release for running (no LTO, no
/// debug info, parallel codegen, incremental on), mold as the linker for
/// the phone's own target, and no sccache (it answers UnhandledCompile to
/// rustc 1.100, so wrapping it only adds a hop).
const FAST_CARGO_CONFIG: &str = r#"# Global build-speed defaults for this phone, restored by runpm.
# Release builds are for running, not for shipping: no LTO, no serial
# codegen, no debug info, incremental on.

[profile.release]
lto = false
codegen-units = 16
debug = 0
incremental = true

[profile.dev]
debug = 0

[build]
jobs = 8

# mold only for the phone's own target: wasm32 has no mold and links with
# rust's own wasm-ld.
[target.aarch64-unknown-linux-gnu]
rustflags = ["-C", "linker=clang", "-C", "link-arg=-fuse-ld=mold"]
"#;

/// Where cargo reads its global config: `$CARGO_HOME/config.toml`, or
/// `$HOME/.cargo/config.toml` when CARGO_HOME is unset.
fn cargo_config_path() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("CARGO_HOME") {
        return Some(PathBuf::from(home).join("config.toml"));
    }
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo").join("config.toml"))
}

/// Write the speed defaults when the machine has no cargo config at all.
/// Quiet on any failure: a missing config only costs build time, and a
/// package manager must not fail a run over a cache file.
pub fn ensure_cargo_config() {
    let Some(path) = cargo_config_path() else {
        return;
    };
    if path.exists() {
        return;
    }
    if let Some(dir) = path.parent() {
        if fs::create_dir_all(dir).is_err() {
            return;
        }
    }
    let _ = fs::write(&path, FAST_CARGO_CONFIG);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_config_is_valid_toml_shape() {
        // Every table the fast build relies on is present exactly once.
        let tables = [
            "[profile.release]",
            "[profile.dev]",
            "[build]",
            "[target.aarch64-unknown-linux-gnu]",
        ];
        for table in tables {
            assert_eq!(FAST_CARGO_CONFIG.matches(table).count(), 1, "{table}");
        }
        assert!(FAST_CARGO_CONFIG.contains("incremental = true"));
    }
}
