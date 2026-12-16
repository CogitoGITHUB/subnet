//! One job: the refusals as data — every rule this format has, by id.
//!
//! "the total predicates: output-safe?, state-changing?, refusals".
//! (the tree lands).
//!
//! A rule is a row of four: the id that says what is refused, the predicate
//! that decides it, what it refuses, and what the reader may do instead. It is
//! data, not code that runs — this module decides nothing and refuses nothing,
//! so a reader may enumerate every rule and look one up by id without running
//! one check. `refuse` is the only door that makes a refusal.
//!
//! Every id here points at a real check. Four are `literate::targets`'s
//! writable-path door, one is `whole_file_target` there, one is
//! `generation::write`'s `require_replaceable`, and one is `literate::chunks`
//! reading a chunk header out of a body the parser does not read as runfile.
//! That last one is named because it is a real gap, and a vocabulary that
//! hides a gap is not a vocabulary.

/// The pure question a rule asks about a value, named.
///
/// The checks themselves live with the shapes they decide (`shapes`); this
/// vocabulary only names them, so a rule stays data and predicates are
/// compared by identity, as Racket compares procedures with `eq?`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Predicate {
    /// `path-names-no-file?`
    PathNamesNoFile,
    /// `path-is-a-directory?`
    PathIsADirectory,
    /// `path-climbs-out?`
    PathClimbsOut,
    /// `path-is-absolute?`
    PathIsAbsolute,
    /// `target-names-the-document?`
    TargetNamesTheDocument,
    /// `place-not-writable?`
    PlaceNotWritable,
    /// `opaque-body-reached?`
    OpaqueBodyReached,
}

impl Predicate {
    /// The predicate's name, as the shapes vocabulary spells it.
    pub const fn name(self) -> &'static str {
        match self {
            Predicate::PathNamesNoFile => "path-names-no-file?",
            Predicate::PathIsADirectory => "path-is-a-directory?",
            Predicate::PathClimbsOut => "path-climbs-out?",
            Predicate::PathIsAbsolute => "path-is-absolute?",
            Predicate::TargetNamesTheDocument => "target-names-the-document?",
            Predicate::PlaceNotWritable => "place-not-writable?",
            Predicate::OpaqueBodyReached => "opaque-body-reached?",
        }
    }
}

/// The predicates a writer passes on the way to a byte.
pub const WRITE_FACING_PREDICATES: &[Predicate] = &[
    Predicate::PathNamesNoFile,
    Predicate::PathIsADirectory,
    Predicate::PathClimbsOut,
    Predicate::PathIsAbsolute,
    Predicate::TargetNamesTheDocument,
    Predicate::PlaceNotWritable,
];

/// A rule:
///
/// - `id` — a name that says what is refused
/// - `predicate` — the pure question that decides it; `true` refuses the value
/// - `refuses` — what it refuses, in words
/// - `remedy` — what the reader may do instead, in words
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SecurityRule {
    pub id: &'static str,
    pub predicate: Predicate,
    pub refuses: &'static str,
    pub remedy: &'static str,
}

impl SecurityRule {
    pub const fn new(
        id: &'static str,
        predicate: Predicate,
        refuses: &'static str,
        remedy: &'static str,
    ) -> Self {
        SecurityRule {
            id,
            predicate,
            refuses,
            remedy,
        }
    }
}

/// The rules, in the order a writer meets them: what the path is, where it
/// points, where it lands, and finally what may be read out of an opaque body.
pub const SECURITY_RULES: &[SecurityRule] = &[
    SecurityRule::new(
        "target-names-no-file",
        Predicate::PathNamesNoFile,
        "an into: value that names no file",
        "write a path after into:",
    ),
    SecurityRule::new(
        "target-is-a-directory",
        Predicate::PathIsADirectory,
        "a target that names a directory; a target is one file",
        "name the one file the chunk belongs in",
    ),
    SecurityRule::new(
        "path-escapes-root",
        Predicate::PathClimbsOut,
        "a target that climbs out with \"..\"",
        "write the target inside the document's own directory",
    ),
    SecurityRule::new(
        "absolute-target",
        Predicate::PathIsAbsolute,
        "a target written as an absolute path",
        "write the target beside the document, relative to it",
    ),
    SecurityRule::new(
        "target-is-the-document",
        Predicate::TargetNamesTheDocument,
        "a target that is the document itself",
        "point the into: line at a file of its own",
    ),
    SecurityRule::new(
        "unwritable-place",
        Predicate::PlaceNotWritable,
        "a heading or block place; this build writes whole files only",
        "send to the whole file, or leave the place to the owner",
    ),
    SecurityRule::new(
        "opaque-body-reached",
        Predicate::OpaqueBodyReached,
        "a declaration no rule registers, read out of a code body",
        "register the keyword as a declaration, or write the rule",
    ),
];

/// `rule_by_id` returns the rule with that id, or `None` when no rule carries
/// it. It never invents a rule and never refuses: a caller that finds `None`
/// has a typo or a rule this vocabulary does not carry, and that is a
/// different message.
pub fn rule_by_id(id: &str) -> Option<&'static SecurityRule> {
    SECURITY_RULES.iter().find(|rule| rule.id == id)
}

/// `rule_ids` lists every id in rule order, for a message that offers the
/// reader the whole vocabulary instead of one name.
pub fn rule_ids() -> Vec<&'static str> {
    SECURITY_RULES.iter().map(|rule| rule.id).collect()
}

/// `state_changing` answers whether refusing this rule stops a change of
/// state: whether its predicate is one a writer passes on the way to a byte.
/// The answer is `false` for anything that is not a rule, so the predicate
/// stays total, and `false` for `OpaqueBodyReached`, which governs a reading
/// decision and writes nothing.
pub fn state_changing(rule: Option<&SecurityRule>) -> bool {
    rule.is_some_and(|rule| WRITE_FACING_PREDICATES.contains(&rule.predicate))
}
