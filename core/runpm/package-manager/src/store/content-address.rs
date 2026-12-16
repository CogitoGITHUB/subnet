//! A build's address: the content hash of the inputs a build actually
//! takes, so that two builds of the same tree are recognisably the same
//! build and a third can be skipped.
//!
//! Two pure reads, no writing and no cache layout: [`tree_hash`] over a
//! directory tree, and [`build_input_address`] over what the executor is
//! handed. The reuse decision and the on-disk entries belong to the build
//! cache; keeping them apart is why this module is one thing.
//!
//! One hash family: sha1 hex. Text parts hash through the same string
//! digest as the package-plan identity; file bytes hash through the same
//! algorithm over a byte stream, the same lowercase hex. A second digest
//! format in this project would be a defect, not a choice.
//!
//! What the address covers, and what it deliberately does not:
//!
//! - covered: the source tree, by content: every entry's path relative to
//!   the tree root, its mode, and its bytes (or, for a symlink, its
//!   target). A touch moves mtime only and leaves the address alone; a
//!   changed byte does not.
//! - covered: the recipe: the build steps in order, name and args, in the
//!   same canonical encoding the package plan uses, so an address and a
//!   plan agree on how a step is spelled.
//! - covered: the install prefix: it is baked into built artifacts.
//! - covered: the pinned toolchain: the host-tool list, and every
//!   environment pair the build runs with, except the three location
//!   pointers below.
//! - excluded: the work dir, and the three location pointers the build
//!   environment derives from it (`HOME` the staging fake, `SRCDIR`,
//!   `BUILDDIR`): they say where the build ran, not what it produced, and
//!   keying on them would give every run a fresh address, so the cache
//!   could never hit. A build that bakes those paths into its output is
//!   therefore not reusable; that limit is stated here rather than hidden.
//! - excluded: mtimes, owner, group, and the absolute path of the tree.
//!   Nothing is skipped for being a dotfile: an entry left out of the walk
//!   is an input the address pretends to cover.
//!
//! The open question -- one tree hash over path, mode and content, or
//! per-file digests combined -- is answered here: per-file digests,
//! combined, so there is one value to compare and the lines under it still
//! name every path when a digest disagrees.
//!
//! Refusals, both kind `config`, both naming what could not be hashed: a
//! tree that is not there, and an entry that cannot be read. An address is
//! never guessed: a caller that cannot get one must rebuild.
//!
//! Paths: the tree is the one the caller hands over. No `HOME`, no XDG and
//! no process-wide path lookup in this module.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// One digest, two shapes of input: text and bytes.

/// The algorithm name every hash in this project uses.
const DIGEST_NAME: &str = "sha1";

const SHA1_BLOCK: usize = 64;

/// A streaming sha1, std only: file bytes are hashed as they are read,
/// and text goes through the same state machine, so both shapes of input
/// end in one algorithm and one lowercase hex format.
struct Sha1 {
    state: [u32; 5],
    buffer: [u8; SHA1_BLOCK],
    buffered: usize,
    length: u64,
}

impl Sha1 {
    fn new() -> Self {
        Sha1 {
            state: [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0],
            buffer: [0; SHA1_BLOCK],
            buffered: 0,
            length: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        if self.buffered != 0 {
            let start = self.buffered;
            let take = (SHA1_BLOCK - start).min(data.len());
            self.buffer[start..start + take].copy_from_slice(&data[..take]);
            self.buffered = start + take;
            data = &data[take..];
            if self.buffered == SHA1_BLOCK {
                let block = self.buffer;
                self.compress(&block);
                self.buffered = 0;
            }
        }
        while data.len() >= SHA1_BLOCK {
            let mut block = [0u8; SHA1_BLOCK];
            block.copy_from_slice(&data[..SHA1_BLOCK]);
            self.compress(&block);
            data = &data[SHA1_BLOCK..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buffered = data.len();
        }
    }

    fn finish(mut self) -> [u8; 20] {
        let bit_len = self.length.wrapping_mul(8);
        let start = self.buffered;
        self.buffer[start] = 0x80;
        self.buffered = start + 1;
        if self.buffered > 56 {
            let rest = self.buffered;
            for byte in &mut self.buffer[rest..] {
                *byte = 0;
            }
            let block = self.buffer;
            self.compress(&block);
            self.buffered = 0;
        }
        let rest = self.buffered;
        for byte in &mut self.buffer[rest..56] {
            *byte = 0;
        }
        self.buffer[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);
        let mut out = [0u8; 20];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; SHA1_BLOCK]) {
        let mut words = [0u32; 80];
        for i in 0..16 {
            words[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            words[i] =
                (words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = self.state;
        for (i, word) in words.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }
}

/// Bytes -> lowercase hex, the one spelling of a digest in this project.
fn hex_string(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    hex_string(&hasher.finish())
}

/// Text -> sha1 hex, the package-plan identity's string digest.
fn string_sha1hex(text: &str) -> String {
    sha1_hex(text.as_bytes())
}

/// Path -> sha1 hex of the bytes on disk. Read as a byte stream so a byte
/// that is not valid text still hashes as itself.
fn file_sha1hex(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha1::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex_string(&hasher.finish()))
}

/// Path -> the mode bits as text. The bare permissions answer is a list of
/// symbols; the integer bits are what is stable across runs.
fn mode_of(path: &Path) -> io::Result<String> {
    let meta = fs::metadata(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Ok((meta.permissions().mode() & 0o7777).to_string())
    }
    #[cfg(not(unix))]
    {
        let mode: u32 = if meta.permissions().readonly() {
            0o444
        } else {
            0o666
        };
        Ok(mode.to_string())
    }
}

// ---------------------------------------------------------------------------
// The tree hash: per-file digests combined, sorted, one value out.

/// One canonical line: the path relative to the tree root first, then
/// kind, mode, fact. The path is hashed, not merely sorted on: a tree
/// holding the same bytes under a different name is a different tree, and
/// a key that dropped the name would call the two the same build. The path
/// is written quoted so a name holding a newline cannot run past the end
/// of its own line.
fn entry_line(path: &str, kind: &str, mode: &str, fact: &str) -> String {
    format!(
        "{} {} {} {}",
        write_string(path),
        write_string(kind),
        mode,
        fact
    )
}

/// A string in written form: quoted, with backslashes and control
/// characters escaped, so every entry stays on one line.
fn write_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 || (c as u32) == 0x7f => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Path -> the target text of a symlink, read WITHOUT following it.
fn link_target(path: &Path) -> io::Result<String> {
    Ok(fs::read_link(path)?.to_string_lossy().into_owned())
}

fn unreadable(path: &Path, root: &Path) -> StateError {
    StateError::new(ErrorKind::Config, "tree-hash", "tree entry is unreadable")
        .with_field("path", path.to_string_lossy())
        .with_field("tree", root.to_string_lossy())
        .with_hint("the address cannot be computed, so the build must run")
}

/// Path -> relative path and its line, for every entry under a tree.
/// A symlink is hashed AS a link (its target, no mode bits, never
/// followed), so a link pointing back up the tree cannot make the walk
/// loop and a link's own name cannot hide the tree it points into.
fn tree_entries(root: &Path, skipped: &[&str]) -> Result<Vec<(String, String)>, StateError> {
    fn walk(
        dir: &Path,
        rel: &str,
        root: &Path,
        skipped: &[&str],
        out: &mut Vec<(String, String)>,
    ) -> Result<(), StateError> {
        let mut names = Vec::new();
        for entry in fs::read_dir(dir).map_err(|_| unreadable(dir, root))? {
            let entry = entry.map_err(|_| unreadable(dir, root))?;
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        for name in names {
            if name == "." || name == ".." {
                continue;
            }
            let full = dir.join(name.as_str());
            if skipped.contains(&name.as_str()) && full.is_dir() {
                continue;
            }
            let here = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let meta = fs::symlink_metadata(&full).map_err(|_| unreadable(&full, root))?;
            let kind = meta.file_type();
            if kind.is_symlink() {
                let target = link_target(&full).map_err(|_| unreadable(&full, root))?;
                out.push((here.clone(), entry_line(&here, "l", "-", &target)));
            } else if kind.is_dir() {
                let mode = mode_of(&full).map_err(|_| unreadable(&full, root))?;
                out.push((here.clone(), entry_line(&here, "d", &mode, "")));
                walk(&full, &here, root, skipped, out)?;
            } else if kind.is_file() {
                let mode = mode_of(&full).map_err(|_| unreadable(&full, root))?;
                let digest = file_sha1hex(&full).map_err(|_| unreadable(&full, root))?;
                out.push((here.clone(), entry_line(&here, "f", &mode, &digest)));
            } else {
                return Err(unreadable(&full, root));
            }
        }
        Ok(())
    }

    let mut entries = Vec::new();
    walk(root, "", root, skipped, &mut entries)?;
    Ok(entries)
}

/// Path -> sha1 hex over every entry's path, mode and bytes. Sorted by
/// path, so two machines that list one directory in different orders
/// still agree.
pub fn tree_hash(root: &Path, skipped: &[&str]) -> Result<String, StateError> {
    let root = root.to_path_buf();
    if !root.is_dir() {
        return Err(
            StateError::new(ErrorKind::Config, "tree-hash", "no tree to hash")
                .with_field("dir", root.to_string_lossy())
                .with_hint("hash the tree that is about to be built"),
        );
    }
    let mut entries = tree_entries(&root, skipped)?;
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let joined = entries
        .iter()
        .map(|(_, line)| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let digest = string_sha1hex(&joined);
    let root_text = root.to_string_lossy().into_owned();
    step(
        "hash",
        &format!("{DIGEST_NAME} over every entry's path, mode and bytes"),
        &digest,
        &[root_text.as_str()],
    );
    Ok(digest)
}

// ---------------------------------------------------------------------------
// The address: the tree digest, the recipe, the prefix, the toolchain.
// The first line is a format tag, so an entry written under an older
// definition of this function can never be read as a hit under this one.

/// The three names the build environment derives per run (`HOME` the
/// staging fake, `SRCDIR`, `BUILDDIR`): locations, not content.
const LOCATION_POINTERS: &[&str] = &["HOME", "SRCDIR", "BUILDDIR"];

/// A build step as the executor hands it over: a name and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildStep {
    pub name: String,
    pub args: Vec<String>,
}

/// Build step -> its line: name and args, the spelling the package plan
/// uses (the name bare, each argument written).
fn step_line(s: &BuildStep) -> String {
    let args = s
        .args
        .iter()
        .map(|arg| write_string(arg))
        .collect::<Vec<_>>()
        .join(" ");
    format!("step {} {}", s.name, args)
}

/// The inputs the executor actually receives -> sha1 hex.
pub fn build_input_address(
    tree: &str,
    steps: &[BuildStep],
    prefix: &str,
    env: &[(&str, &str)],
    tools: &[&str],
) -> String {
    let mut lines = Vec::with_capacity(4 + steps.len() + env.len() + tools.len());
    lines.push(format!("address-format 1 algorithm {DIGEST_NAME}"));
    lines.push(format!("tree {tree}"));
    lines.extend(steps.iter().map(step_line));
    lines.push(format!("prefix {prefix}"));
    let mut env_sorted = env.to_vec();
    env_sorted.sort_by_key(|pair| pair.0);
    for (name, value) in env_sorted {
        if LOCATION_POINTERS.contains(&name) {
            continue;
        }
        lines.push(format!("env {name}={value}"));
    }
    let mut tools_sorted = tools.to_vec();
    tools_sorted.sort_unstable();
    lines.extend(tools_sorted.into_iter().map(|tool| format!("tool {tool}")));
    let digest = string_sha1hex(&lines.join("\n"));
    step(
        "address",
        "sha1 over the tree, the recipe, the prefix and the toolchain",
        &digest,
        &[tree, prefix],
    );
    digest
}

// ---------------------------------------------------------------------------
// Errors and narration.

/// The kind of a state error. This module refuses with `config` only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
}

impl ErrorKind {
    fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Config => "config",
        }
    }
}

/// A refusal that names its kind, where it came from, what could not be
/// done, the values involved, and what the caller can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    pub kind: ErrorKind,
    pub source: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
}

impl StateError {
    fn new(kind: ErrorKind, source: &'static str, message: impl Into<String>) -> Self {
        StateError {
            kind,
            source,
            message: message.into(),
            fields: Vec::new(),
            hint: None,
        }
    }

    fn with_field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((name.into(), value.into()));
        self
    }

    fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} error from {}: {}",
            self.kind.as_str(),
            self.source,
            self.message
        )?;
        for (name, value) in &self.fields {
            write!(f, "; {name}={value}")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Narrate one step of a store operation. Narration is progress for the
/// user, never data, so it goes to stderr and leaves stdout to the caller.
fn step(name: &str, description: &str, how: &str, inputs: &[&str]) {
    eprintln!(
        "store/{name}: {description} [how: {how}; inputs: {}]",
        inputs.join(", ")
    );
}
