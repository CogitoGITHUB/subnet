//! The sha1 hex of a string, the canonical text one package plan hashes
//! over, and the two path shapes that hash feeds. It must not derive or
//! lower anything.

use std::fmt::Write as _;

// ---------------------------------------------------------------------------
// Hashing: sha1 over bytes, never a runtime hash code, which a runtime may
// salt, so two runs of one input agree.

/// The sha1 hex of the full content of `s` (stable across runs).
pub fn string_sha1hex(s: &str) -> String {
    bytes_to_hex_string(&sha1_bytes(s.as_bytes()))
}

fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let mut state: [u32; 5] = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut message = Vec::with_capacity(data.len() + 72);
    message.extend_from_slice(data);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks_exact(64) {
        let mut words = [0u32; 80];
        for (i, word) in words.iter_mut().take(16).enumerate() {
            *word = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            words[i] =
                (words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1);
        }

        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];

        for (i, word) in words.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5a82_7999),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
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

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
    }

    let mut digest = [0u8; 20];
    for (i, word) in state.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

fn bytes_to_hex_string(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

// ---------------------------------------------------------------------------
// Racket values, written the ways `~s` and `~a` write them

/// A value that can be written the way Racket's `~s` writes it.
pub trait RacketWrite {
    fn racket_write(&self, out: &mut String);
}

/// Writes `value` the way Racket's `~s` writes it.
pub fn racket_write_to_string<T: RacketWrite + ?Sized>(value: &T) -> String {
    let mut out = String::new();
    value.racket_write(&mut out);
    out
}

/// A Racket symbol: written bare by `~s`, without quotes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Symbol(pub String);

impl Symbol {
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Symbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl RacketWrite for Symbol {
    fn racket_write(&self, out: &mut String) {
        out.push_str(&self.0);
    }
}

impl RacketWrite for str {
    fn racket_write(&self, out: &mut String) {
        out.push('"');
        for c in self.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c.is_control() => {
                    let _ = write!(out, "\\u{:04x}", c as u32);
                }
                c => out.push(c),
            }
        }
        out.push('"');
    }
}

impl RacketWrite for String {
    fn racket_write(&self, out: &mut String) {
        self.as_str().racket_write(out);
    }
}

impl RacketWrite for bool {
    fn racket_write(&self, out: &mut String) {
        out.push_str(if *self { "#t" } else { "#f" });
    }
}

macro_rules! impl_racket_write_for_integer {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl RacketWrite for $ty {
                fn racket_write(&self, out: &mut String) {
                    let _ = write!(out, "{self}");
                }
            }
        )+
    };
}

impl_racket_write_for_integer!(i8, i16, i32, i64, isize, u8, u16, u32, u64, usize);

impl<T: RacketWrite> RacketWrite for [T] {
    fn racket_write(&self, out: &mut String) {
        out.push('(');
        for (i, item) in self.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            item.racket_write(out);
        }
        out.push(')');
    }
}

impl<T: RacketWrite> RacketWrite for Vec<T> {
    fn racket_write(&self, out: &mut String) {
        self.as_slice().racket_write(out);
    }
}

// ---------------------------------------------------------------------------
// The package-plan fields hashing needs

/// A version that prints the way `version->string` prints it.
pub trait VersionString {
    fn version_to_string(&self) -> String;
}

impl VersionString for str {
    fn version_to_string(&self) -> String {
        self.to_owned()
    }
}

impl VersionString for String {
    fn version_to_string(&self) -> String {
        self.clone()
    }
}

/// One build step, as far as hashing needs it.
pub trait BuildStepView {
    fn build_step_name(&self) -> String;

    /// The step's arguments, each already written the way Racket's `~s`
    /// writes it.
    fn build_step_args(&self) -> Vec<String>;
}

/// An install specification, as far as hashing needs it.
pub trait InstallSpecView {
    /// The forms `install-spec-forms` produces, written the way Racket's
    /// `~s` writes them.
    fn install_spec_forms(&self) -> String;
}

/// The package-plan view this module hashes over.
pub trait PlanHashView {
    type Version: VersionString + ?Sized;
    type Step: BuildStepView;
    type Install: InstallSpecView;
    type Check: RacketWrite + ?Sized;

    fn name(&self) -> &str;
    fn slot(&self) -> &str;
    fn version(&self) -> &Self::Version;
    fn commit(&self) -> &str;
    fn flags(&self) -> &[(String, String)];
    fn deps(&self) -> &[String];
    fn steps(&self) -> &[Self::Step];
    fn install(&self) -> &Self::Install;
    fn check(&self) -> &Self::Check;
    fn input_hash(&self) -> &str;
}

// ---------------------------------------------------------------------------
// The hashes

/// The canonical bytes the input hash covers: one fact per line, fields in
/// struct order, flags in declared order, dep identities sorted, so two
/// derivations of the same inputs hash equal.
pub fn package_plan_canonical<P: PlanHashView>(pp: &P) -> String {
    let mut lines = vec![
        format!("name {}", pp.name()),
        format!("slot {}", pp.slot()),
        format!("version {}", pp.version().version_to_string()),
        format!("commit {}", pp.commit()),
    ];

    for (key, value) in pp.flags() {
        lines.push(format!("flag {key}={value}"));
    }
    for dep in pp.deps() {
        lines.push(format!("dep {dep}"));
    }
    for step in pp.steps() {
        lines.push(format!(
            "step {} {}",
            step.build_step_name(),
            step.build_step_args().join(" ")
        ));
    }

    lines.push(format!("install {}", pp.install().install_spec_forms()));

    let mut check = String::new();
    pp.check().racket_write(&mut check);
    lines.push(format!("check {check}"));

    lines.join("\n")
}

/// The dedup identity: the same plan twice lowers once.
pub fn package_plan_identity<P: PlanHashView>(pp: &P) -> String {
    format!(
        "{}/{}/{}/{}",
        pp.name(),
        pp.slot(),
        pp.version().version_to_string(),
        pp.input_hash()
    )
}

/// The store path below `<state>/store` (D-023): `name/slot/version-hash12`;
/// two slots plan to two dirs.
pub fn package_plan_store_dir<P: PlanHashView>(pp: &P) -> String {
    let hash = pp.input_hash();
    let short = hash
        .get(..12)
        .expect("a package plan's input hash is at least 12 bytes long");
    format!(
        "{}/{}/{}-{}",
        pp.name(),
        pp.slot(),
        pp.version().version_to_string(),
        short
    )
}

// ---------------------------------------------------------------------------
// The concrete plan-actions plan, and the spec values it carries

use crate::spec::plan_actions::PackagePlan;
use crate::spec::spec::{BuildArg, BuildStep, InstallArg, InstallForm, InstallSpec};

impl RacketWrite for BuildArg {
    fn racket_write(&self, out: &mut String) {
        match self {
            BuildArg::Str(value) => value.racket_write(out),
            BuildArg::List(items) => items.as_slice().racket_write(out),
        }
    }
}

impl BuildStepView for BuildStep {
    fn build_step_name(&self) -> String {
        self.name().to_string()
    }

    fn build_step_args(&self) -> Vec<String> {
        self.args().iter().map(racket_write_to_string).collect()
    }
}

impl RacketWrite for InstallArg {
    fn racket_write(&self, out: &mut String) {
        match self {
            InstallArg::Str(value) => value.racket_write(out),
            InstallArg::Num(value) => value.racket_write(out),
        }
    }
}

impl RacketWrite for InstallForm {
    fn racket_write(&self, out: &mut String) {
        out.push('(');
        out.push_str(&self.kind);
        for arg in &self.args {
            out.push(' ');
            arg.racket_write(out);
        }
        out.push(')');
    }
}

impl InstallSpecView for InstallSpec {
    fn install_spec_forms(&self) -> String {
        self.forms().iter().map(racket_write_to_string).collect::<Vec<_>>().join(" ")
    }
}

impl PlanHashView for PackagePlan {
    type Version = str;
    type Step = BuildStep;
    type Install = InstallSpec;
    type Check = [String];

    fn name(&self) -> &str {
        &self.name
    }

    fn slot(&self) -> &str {
        &self.slot
    }

    fn version(&self) -> &Self::Version {
        &self.version
    }

    fn commit(&self) -> &str {
        &self.commit
    }

    fn flags(&self) -> &[(String, String)] {
        &self.flags
    }

    fn deps(&self) -> &[String] {
        &self.deps
    }

    fn steps(&self) -> &[Self::Step] {
        &self.steps
    }

    fn install(&self) -> &Self::Install {
        &self.install
    }

    fn check(&self) -> &Self::Check {
        self.check.as_deref().unwrap_or(&[])
    }

    fn input_hash(&self) -> &str {
        &self.input_hash
    }
}

// ---------------------------------------------------------------------------
// The plan-derive plan, whose own module keeps a parallel set of value types

impl VersionString for crate::spec::plan_derive::Version {
    fn version_to_string(&self) -> String {
        self.to_string()
    }
}

impl RacketWrite for crate::spec::plan_derive::Form {
    fn racket_write(&self, out: &mut String) {
        out.push_str(&self.to_string());
    }
}

impl RacketWrite for Option<crate::spec::plan_derive::Form> {
    fn racket_write(&self, out: &mut String) {
        if let Some(form) = self {
            form.racket_write(out);
        }
    }
}

impl BuildStepView for crate::spec::plan_derive::Form {
    fn build_step_name(&self) -> String {
        match self {
            crate::spec::plan_derive::Form::List(items) => items
                .first()
                .map(ToString::to_string)
                .unwrap_or_default(),
            other => other.to_string(),
        }
    }

    fn build_step_args(&self) -> Vec<String> {
        match self {
            crate::spec::plan_derive::Form::List(items) => {
                items.iter().skip(1).map(ToString::to_string).collect()
            }
            _ => Vec::new(),
        }
    }
}

impl InstallSpecView for crate::spec::plan_derive::InstallSpec {
    fn install_spec_forms(&self) -> String {
        self.forms
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl PlanHashView for crate::spec::plan_derive::PackagePlan {
    type Version = crate::spec::plan_derive::Version;
    type Step = crate::spec::plan_derive::Form;
    type Install = crate::spec::plan_derive::InstallSpec;
    type Check = Option<crate::spec::plan_derive::Form>;

    fn name(&self) -> &str {
        &self.name
    }

    fn slot(&self) -> &str {
        self.slot.as_deref().unwrap_or("")
    }

    fn version(&self) -> &Self::Version {
        &self.version
    }

    fn commit(&self) -> &str {
        self.source_commit.as_deref().unwrap_or("")
    }

    fn flags(&self) -> &[(String, String)] {
        &self.flags
    }

    fn deps(&self) -> &[String] {
        &self.deps
    }

    fn steps(&self) -> &[Self::Step] {
        &self.build
    }

    fn install(&self) -> &Self::Install {
        &self.install
    }

    fn check(&self) -> &Self::Check {
        &self.check_form
    }

    fn input_hash(&self) -> &str {
        &self.input_hash
    }
}
