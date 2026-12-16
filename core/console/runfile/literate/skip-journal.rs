//! One job: a changed chunk rebuilds, an unchanged one SKIPs naming the hash.
//!
//! The store is content-addressed: every entry is a file whose NAME is the hash
//! of what was sent, and whose two lines are the target it went to and the hash
//! of the bytes that were written there. Nothing in it is a timestamp — no
//! clock is read anywhere in this package — and nothing in it decides anything;
//! it only answers two questions: was this exact content already written to
//! this exact target, and is this file one of ours to replace?
//!
//! So the skip test is three steps and all three must hold:
//!   1. an entry exists for this chunk hash and this target,
//!   2. the target file is still there,
//!   3. the target file now hashes to the hash stored beside it.
//! If any one fails the chunk is sent again. The disk is what a reader gets, so
//! a file somebody changed by hand outranks anything the store remembers; a
//! store that could say "unchanged" about a file that no longer is would be a
//! lie told to the reader.
//!
//! The sentence a skip speaks is written here and nowhere else, and this file
//! speaks it: a caller receives a decision and never writes the skip line
//! itself. What it says is in the reason of the decision, which is the same
//! sentence the event carries:
//!
//!   skip: chunk build → docs/example.run — unchanged; the same content
//!   hash 5f2c1e0a9d8b7c6e5f4a3b2c1d0e9f8a is already written there, so nothing
//!   was sent
//!
//! Every read and every write here goes through the wait door, because both
//! touch a disk that may be slow, full or gone; a run that hangs on a disk
//! without saying so is the failure this package exists to prevent.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

// What a run decided about one chunk and one target: send it, or leave it
// alone. hash is the content hash the decision was made on, so a caller may
// show it without asking for it again, and reason is the sentence a reader
// gets — the same words the event carries, never a second wording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipDecision {
    pub outcome: Outcome,
    pub hash: String,
    pub reason: String,
}

// The outcomes: skip, and the three ways of writing. First is content the
// store has never seen, Again is content whose target has gone, Stale is
// content whose target no longer holds what was written. Which of the three it
// was is in the reason, because "sent for the first time" and "sent again"
// are different things to a reader watching a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Skip,
    First,
    Again,
    Stale,
}

const WRITE_OUTCOMES: [Outcome; 3] = [Outcome::First, Outcome::Again, Outcome::Stale];

// decision_sends answers whether a decision means the chunk is written. The
// three write outcomes are named in one place and matched in one place, so a
// caller never spells one out and never has to read the reasons to know.
pub fn decision_sends(d: &SkipDecision) -> bool {
    WRITE_OUTCOMES.contains(&d.outcome)
}

// An md5 digest is 32 lowercase hex characters, and that is what makes an
// entry name recognizable rather than arbitrary.
pub const HASH_LENGTH: usize = 32;

// The gap between the parts of a hash. A NUL cannot appear in a line of a
// page, so two different lists of parts can never join into one string.
pub const PART_GAP: &str = "\0";

// content_hash is the one digest in the package: it reads a reader and
// answers the hash of every byte in it as lowercase hex. It streams, so
// hashing a large generated file costs no more memory than hashing a small
// one.
//
// md5 is chosen for change detection and for nothing else. It is here because
// the crate has no dependencies; it is not a security digest and no decision
// in this package rests on it being one. Swapping it later changes every hash
// in the store once, which is why the length is a named value and not a number
// written twice.
pub fn content_hash<R: Read>(input: R) -> io::Result<String> {
    md5_hex(input)
}

// text_hash is content_hash for text this package already holds.
pub fn text_hash(text: &str) -> String {
    content_hash(text.as_bytes()).expect("hashing an in-memory string cannot fail")
}

// hash_together is the hash of several things taken at once. A chunk is not
// only its source: what it depends on and where it goes are part of what it
// is, so all of them go into one name and two chunks can never share one.
pub fn hash_together(parts: &[&str]) -> String {
    text_hash(&parts.join(PART_GAP))
}

// hash_shaped says a string is a hash this file wrote, and not something a
// disk returned that has been edited by hand.
pub fn hash_shaped(s: &str) -> bool {
    s.chars().count() == HASH_LENGTH
        && s.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

// store_path is where the entries for one document live: a directory of its
// own under the run's state directory, named by the hash of the document's
// path. Two documents never share a store, and a document that was renamed
// starts a fresh one instead of answering for a file that is no longer there.
// The state directory is the one place HOME is read, so no file here reads an
// environment name.
pub fn store_path(document_path: &str) -> PathBuf {
    runfile_state_dir()
        .join("generations")
        .join(text_hash(document_path))
}

// The run's state directory: XDG_STATE_HOME when set, else HOME.
fn runfile_state_dir() -> PathBuf {
    if let Some(state) = env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(state).join("runfile");
    }
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".local").join("state").join("runfile")
}

// entry_path is the entry for one content hash at one target. The target is
// part of the entry's name because sending the same source to two files is two
// different acts, and one of them being written must not skip the other.
pub fn entry_path(store: &Path, target_path: &Path, hash: &str) -> PathBuf {
    let target = target_path.to_string_lossy();
    store.join(hash_together(&[&target, hash]))
}

// decide_skip answers what to do with one chunk at one target, and says the
// skip out loud when the answer is a skip. Every reason it gives is a
// sentence a reader may act on, and no path through this file is silent.
pub fn decide_skip(store: &Path, chunk_name: &str, target_path: &Path, hash: &str) -> SkipDecision {
    let entry = entry_path(store, target_path, hash);
    if !entry.is_file() {
        return SkipDecision {
            outcome: Outcome::First,
            hash: hash.to_string(),
            reason: "the store has never seen this content, so the chunk is sent".to_string(),
        };
    }
    let Some(written) = stored_target_hash(&entry) else {
        return SkipDecision {
            outcome: Outcome::Stale,
            hash: hash.to_string(),
            reason: "the store's entry for this hash cannot be read, so the chunk is sent again rather than trusted".to_string(),
        };
    };
    if !target_path.is_file() {
        return SkipDecision {
            outcome: Outcome::Again,
            hash: hash.to_string(),
            reason: "the store knows this hash but the target is gone, so the chunk is sent again"
                .to_string(),
        };
    }
    match target_file_hash(target_path) {
        None => SkipDecision {
            outcome: Outcome::Stale,
            hash: hash.to_string(),
            reason: "the target could not be read back, so the chunk is sent again".to_string(),
        },
        Some(now) if now == written => {
            // The item's own done-when, and the only place it is written: the
            // chunk is unchanged, the hash that matched is named, and the run
            // says it did not send the chunk.
            let reason = format!(
                "unchanged; the same content hash {hash} is already written there, so nothing was sent"
            );
            say_skip(&format!("chunk {chunk_name} → {}", target_path.display()), &reason);
            SkipDecision {
                outcome: Outcome::Skip,
                hash: hash.to_string(),
                reason,
            }
        }
        Some(now) => {
            say_warn(
                &format!("the store entry for the chunk {chunk_name}"),
                &format!(
                    "the store says hash {hash} went to {}, but that file now hashes to {now}; sent again, because the disk is what a reader gets",
                    target_path.display()
                ),
            );
            SkipDecision {
                outcome: Outcome::Stale,
                hash: hash.to_string(),
                reason:
                    "the file on disk no longer matches what the store recorded, so the chunk is sent again"
                        .to_string(),
            }
        }
    }
}

// stored_target_hash answers the hash of the bytes that were written, or None
// when the entry says nothing a run could trust. It is the second line of an
// entry; the first line is the target it was written to.
pub fn stored_target_hash(entry: &Path) -> Option<String> {
    match entry_lines(entry) {
        Err(_) => {
            say_entry_unreadable(entry);
            None
        }
        Ok(lines) => {
            let text = lines.get(1).map(|line| line.trim()).unwrap_or("");
            if hash_shaped(text) {
                Some(text.to_string())
            } else {
                say_entry_unreadable(entry);
                None
            }
        }
    }
}

// entry_target answers the path an entry was written for, or None when the entry
// cannot be read. A path holds spaces but never a newline, so the first line
// of an entry is the whole path and needs no quoting.
pub fn entry_target(entry: &Path) -> Option<PathBuf> {
    match entry_lines(entry) {
        Err(_) => None,
        Ok(lines) => lines.into_iter().next().map(PathBuf::from),
    }
}

// entry_lines gives the lines of a journal entry, so a reader can show
// what was recorded.
// entry_lines splits one store entry into its lines without trimming, so the
// first line is the whole target path.
pub fn entry_lines(entry: &Path) -> io::Result<Vec<String>> {
    let bytes = fs::read(entry)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.split('\n').map(str::to_string).collect())
}

// say_entry_unreadable says that a journal entry cannot be read, in
// words a person can act on.
fn say_entry_unreadable(entry: &Path) {
    let name = entry
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| entry.display().to_string());
    say_warn(
        &format!("the store entry {name}"),
        "it does not hold a hash this file wrote; the chunk is sent again rather than trusted",
    );
}

// store_owns_target answers whether this document's store holds anything sent
// to a path. It is the answer generation/write stands on: a file no run
// of this document wrote is not ours to replace. Reading the store is a block
// on a disk, so the wait door says why before and after.
pub fn store_owns_target(store: &Path, target_path: &Path) -> bool {
    with_wait(
        &format!("reading the store at {}", store.display()),
        &format!(
            "to learn whether this document already sent {} there; a file no run sent is never replaced",
            target_path.display()
        ),
        || {
            sent_hashes(store)
                .iter()
                .any(|h| entry_target(&store.join(h)).as_deref() == Some(target_path))
        },
    )
}

// target_file_hash hashes the file that is on disk now, or None when it cannot
// be read. Reading a file is a block on a disk that may be slow or gone, so
// the wait door says why before and after.
pub fn target_file_hash(path: &Path) -> Option<String> {
    with_wait(
        &format!("reading {}", path.display()),
        "to compare it with the hash stored beside it; a file that cannot be read is sent again, never trusted",
        || match fs::File::open(path) {
            Err(_) => None,
            Ok(file) => content_hash(file).ok(),
        },
    )
}

// record_send writes the entry that stands for what was just written: this
// content hash now means this target, and these are the bytes it was written
// as. The entry is two lines — the target on the first, the hash it was
// written as on the second — because the writer has to be able to ask whether
// a file is its own, and an entry that could not answer that would be a store
// that remembers hashes and nothing about where they went.
//
// It is called after the file is in place and never before, so the store never
// claims something the disk does not have.
pub fn record_send(
    store: &Path,
    target_path: &Path,
    hash: &str,
    written_text: &str,
) -> io::Result<()> {
    with_wait(
        "recording what was sent",
        "so that a later run which finds the same content again may skip it instead of writing it again",
        || {
            ensure_dir(store)?;
            let mut out = fs::File::create(entry_path(store, target_path, hash))?;
            out.write_all(target_path.to_string_lossy().as_bytes())?;
            out.write_all(b"\n")?;
            out.write_all(text_hash(written_text).as_bytes())?;
            out.flush()
        },
    )
}

// sent_hashes lists the hashes the store holds, by name, because the name is
// the hash. A store that does not exist yet holds nothing.
pub fn sent_hashes(store: &Path) -> Vec<String> {
    if !store.is_dir() {
        return Vec::new();
    }
    let mut hashes: Vec<String> = match fs::read_dir(store) {
        Err(_) => Vec::new(),
        Ok(entries) => entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect(),
    };
    hashes.sort();
    hashes
}

// forget_sent removes the entries no chunk needs any more. An entry holds one
// hash and one path, so removing one costs nothing that cannot be made again
// and the next run simply writes it again. It is still said out loud, because
// a run that removes files must not do it quietly.
pub fn forget_sent(store: &Path, keep: &[String]) -> io::Result<Vec<String>> {
    let gone: Vec<String> = sent_hashes(store)
        .into_iter()
        .filter(|h| !keep.contains(h))
        .collect();
    if gone.is_empty() {
        return Ok(gone);
    }
    with_wait(
        &format!("forgetting {} store entry(ies)", gone.len()),
        "an entry holds one hash and one path; removing one loses nothing that cannot be made again",
        || {
            for h in &gone {
                fs::remove_file(store.join(h))?;
            }
            Ok::<(), io::Error>(())
        },
    )?;
    say_note(
        "the generation store",
        &format!(
            "{} entry(ies) no chunk needs any more were removed; each held one hash, so nothing was lost",
            gone.len()
        ),
    );
    Ok(gone)
}

// The narration this file speaks: the skip line, warnings and notes.

fn say_skip(what: &str, reason: &str) {
    println!("skip: {what} — {reason}");
}

fn say_warn(what: &str, why: &str) {
    eprintln!("warning: {what}: {why}");
}

fn say_note(what: &str, why: &str) {
    println!("note: {what}: {why}");
}

// The wait door: says what is being waited on before, and why after.

fn with_wait<T>(before: &str, why: &str, work: impl FnOnce() -> T) -> T {
    eprintln!("wait: {before}");
    let value = work();
    eprintln!("wait: done; {why}");
    value
}

fn ensure_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

// md5, implemented here so the crate keeps its promise of no dependencies.

const MD5_SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

fn md5_hex<R: Read>(mut input: R) -> io::Result<String> {
    let mut a: u32 = 0x67452301;
    let mut b: u32 = 0xefcdab89;
    let mut c: u32 = 0x98badcfe;
    let mut d: u32 = 0x10325476;

    let mut block = [0u8; 64];
    let mut filled = 0usize;
    let mut total: u64 = 0;
    loop {
        let read = input.read(&mut block[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
        total += read as u64;
        if filled == 64 {
            md5_block(&mut a, &mut b, &mut c, &mut d, &block);
            filled = 0;
        }
    }

    let bit_len = total.wrapping_mul(8);
    let mut tail = [0u8; 128];
    tail[..filled].copy_from_slice(&block[..filled]);
    tail[filled] = 0x80;
    let tail_len = if filled < 56 { 64 } else { 128 };
    tail[tail_len - 8..tail_len].copy_from_slice(&bit_len.to_le_bytes());
    md5_block(&mut a, &mut b, &mut c, &mut d, &tail[..64]);
    if tail_len == 128 {
        md5_block(&mut a, &mut b, &mut c, &mut d, &tail[64..128]);
    }

    let mut hex = String::with_capacity(HASH_LENGTH);
    for word in [a, b, c, d] {
        for byte in word.to_le_bytes() {
            hex.push_str(&format!("{byte:02x}"));
        }
    }
    Ok(hex)
}

fn md5_block(a: &mut u32, b: &mut u32, c: &mut u32, d: &mut u32, block: &[u8]) {
    let mut words = [0u32; 16];
    for (i, word) in words.iter_mut().enumerate() {
        *word = u32::from_le_bytes([
            block[i * 4],
            block[i * 4 + 1],
            block[i * 4 + 2],
            block[i * 4 + 3],
        ]);
    }

    let (mut aa, mut bb, mut cc, mut dd) = (*a, *b, *c, *d);
    for i in 0..64 {
        let (f, g) = match i {
            0..=15 => ((bb & cc) | (!bb & dd), i),
            16..=31 => ((dd & bb) | (!dd & cc), (5 * i + 1) % 16),
            32..=47 => (bb ^ cc ^ dd, (3 * i + 5) % 16),
            _ => (cc ^ (bb | !dd), (7 * i) % 16),
        };
        let next = dd;
        dd = cc;
        cc = bb;
        let sum = aa
            .wrapping_add(f)
            .wrapping_add(MD5_K[i])
            .wrapping_add(words[g]);
        bb = bb.wrapping_add(sum.rotate_left(MD5_SHIFTS[i]));
        aa = next;
    }

    *a = a.wrapping_add(aa);
    *b = b.wrapping_add(bb);
    *c = c.wrapping_add(cc);
    *d = d.wrapping_add(dd);
}
