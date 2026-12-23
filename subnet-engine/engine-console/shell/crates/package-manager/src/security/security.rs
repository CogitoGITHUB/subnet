//! security.rs -- the policy, pure (S-01, D-037). One place that
//! answers "may state do this?", with no I/O so it can be reasoned about
//! and tested exhaustively. No other module may answer a security
//! question: choke points call these predicates and refuse on `false`.
//!
//! Seven named rules. Each predicate is total (never panics) over its
//! contract; refusal with a message is the caller's job (S-02), so the
//! policy stays testable without fixtures.
//!
//! Section 9 holds the SAME rules as DATA: every rule has an id, and a
//! refusal cites that id instead of typing a name of its own, so a user
//! can look the name up and two copies of one policy cannot drift.

// ---------------------------------------------------------------------------
// 1. Source trust. A git source is pinned to an exact commit id,
// never a branch, a tag or "latest". The 40-or-64-hex shape is
// git-id.rkt's format answer; PINNED here means present and shaped.

/// A string shaped like a git object id: 40 or 64 hex characters.
fn git_id(s: &str) -> bool {
    let n = s.len();
    (n == 40 || n == 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// any -> boolean
pub fn commit_pinned(v: &str) -> bool {
    git_id(v)
}

/// any -> boolean, `None` refuses: nothing requested pins nothing
pub fn source_pinned(pin: Option<&str>) -> bool {
    match pin {
        Some(p) => commit_pinned(p),
        None => false,
    }
}

// ---------------------------------------------------------------------------
// 2. Origin. state fetches over the network or not at all. file:// and
// plain paths exist only so TEST fixtures work, and only when the
// caller says test explicitly: there is no environment sniffing
// here, so a forgotten variable cannot open the hole (DEFAULT D-037).

/// string boolean -> boolean
pub fn origin_allowed(url: &str, test: bool) -> bool {
    if url.is_empty() {
        return false;
    }
    test || !(url.starts_with("file://")
        || url.starts_with('/')
        || url.starts_with("./")
        || url.starts_with("../"))
}

// ---------------------------------------------------------------------------
// 3 and 4. Paths. Lexical containment is pure: both sides absolute
// simplified text, target equal to the prefix or under it with a slash
// boundary, so /prefix-evil never passes for /prefix. Symlink targets
// arrive already resolved by the caller with an exists flag, because
// resolution itself needs the filesystem and this module has none.

/// string string -> boolean
pub fn path_contained(prefix: &str, target: &str) -> bool {
    target == prefix || target.starts_with(&format!("{prefix}/"))
}

/// string string boolean -> boolean
pub fn symlink_target_ok(prefix: &str, resolved: &str, exists: bool) -> bool {
    exists && path_contained(prefix, resolved)
}

// ---------------------------------------------------------------------------
// 5. Install mode. The only modes state ever writes are 755 for
// bin/libexec and 644 for everything else. A requested mode outside
// those two refuses rather than being widened or narrowed.

/// any -> boolean
pub fn install_mode_allowed(mode: u32) -> bool {
    mode == 0o755 || mode == 0o644
}

// ---------------------------------------------------------------------------
// 6. Credentials. One redaction path (trace-redact in log.rkt) runs
// before any destination; this predicate is its gate test: a URL
// carrying user:password refuses before it can reach a message.

/// Matches `://[^/:@ \t]+:[^/@ \t]+@` anywhere in the string.
fn has_credential(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    while let Some(pos) = s[i..].find("://") {
        let mut j = i + pos + 3;
        let user_start = j;
        while j < bytes.len() && !matches!(bytes[j], b'/' | b':' | b'@' | b' ' | b'\t') {
            j += 1;
        }
        if j > user_start && j < bytes.len() && bytes[j] == b':' {
            j += 1;
            let pass_start = j;
            while j < bytes.len() && !matches!(bytes[j], b'/' | b'@' | b' ' | b'\t') {
                j += 1;
            }
            if j > pass_start && j < bytes.len() && bytes[j] == b'@' {
                return true;
            }
        }
        i += pos + 1;
    }
    false
}

/// string -> boolean
pub fn credential_safe(s: &str) -> bool {
    !has_credential(s)
}

// ---------------------------------------------------------------------------
// 7. Confirmation. These commands change the machine and need the
// human token at every interface; approval at one layer is never
// authorisation in state. The token comparison itself lives with the
// session (MCP) or the asker (OpenCode); this names the set.

/// any -> boolean
pub fn state_changing(cmd: &str) -> bool {
    matches!(
        cmd,
        "fetch" | "apply" | "update" | "activate" | "rollback" | "remove" | "hold"
    )
}

// ---------------------------------------------------------------------------
// 8. The confirmation itself. There are FOUR ways to be refused and each
// one gets its OWN name, because a caller that cannot tell "you sent
// nothing" from "you sent the wrong secret" from "that secret already
// spent itself" from "that secret approved a different plan" cannot act
// on any of them. `None` means: the token may be spent NOW.
//
// Pure: the caller owns the state and passes the four facts in, so the
// CLI and the MCP server ask this one predicate the same question and
// cannot drift apart. No clock and no timer (D-015): a token dies by USE
// or by session end, never by the wall clock.
//
// `given`: the caller supplied a token at all
// `correct`: it is this session's token
// `spent`: it already approved one call
// `same_plan`: it was issued for THIS plan
// -> the refusal name, or `None` to allow

pub fn confirmation_refusal(
    given: bool,
    correct: bool,
    spent: bool,
    same_plan: bool,
) -> Option<&'static str> {
    if !given {
        Some("needs a confirmation token")
    } else if !correct {
        Some("wrong confirmation token")
    // The plan check comes before the spent one: a token issued for
    // another plan is not a token for this call at all, so "already
    // used" would name a fact the caller cannot act on. The test pins
    // this order; the four refusals stay four distinct names.
    } else if !same_plan {
        Some("confirmation token is for a different plan")
    } else if spent {
        Some("confirmation token already used")
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// 9. The named rule set, as DATA (S2-03).
//
// A refusal that names the mistake but not the RULE leaves the reader
// hunting: "not a commit id" says what happened, "source-trust" says
// which promise was broken and where the full rule is written down. So
// every rule here is one value with three parts:
//
//   id          the kebab-case name a refusal cites and a user greps for.
//               Spelled the way the refusal sites ALREADY spelled it
//               ("[source-trust]", "[origin]", "[path-escape]",
//               "[install-mode]"), so no message changes what it means.
//   predicate   the policy predicate that answers this rule, or `None`
//               when the rule is a table the reader checks instead of a
//               question one predicate answers.
//   condition   the one sentence the rule stands for, so the data says
//               what it is for and not only what it is called.
//
// One definition, no second copy: a raise site writes
// `RULE_INSTALL_MODE.id`, never the string it names. The set is pure
// data, so a test can ask it the questions a user asks.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecurityRule {
    pub id: &'static str,
    /// The predicate's name, or `None` when no single predicate answers it.
    pub predicate: Option<&'static str>,
    pub condition: &'static str,
}

pub static RULE_COMMIT_PINNED: SecurityRule = SecurityRule {
    id: "commit-pinned",
    predicate: Some("commit-pinned?"),
    condition: "a git source pins one exact commit id, never a ref that can move",
};

pub static RULE_SOURCE_TRUST: SecurityRule = SecurityRule {
    id: "source-trust",
    predicate: Some("source-pinned?"),
    condition: "a declaration either pins an exact commit id or pins nothing at all",
};

pub static RULE_ORIGIN: SecurityRule = SecurityRule {
    id: "origin",
    predicate: Some("origin-allowed?"),
    condition: "over the network or not at all; file:// only when the caller says test?",
};

pub static RULE_PATH_ESCAPE: SecurityRule = SecurityRule {
    id: "path-escape",
    predicate: Some("path-contained?"),
    condition: "an install destination stays under the prefix: no absolute, no ..",
};

pub static RULE_SYMLINK_TARGET: SecurityRule = SecurityRule {
    id: "symlink-target",
    predicate: Some("symlink-target-ok?"),
    condition: "a symlink resolves inside the prefix and its target exists",
};

pub static RULE_INSTALL_MODE: SecurityRule = SecurityRule {
    id: "install-mode",
    predicate: Some("install-mode-allowed?"),
    condition: "state writes only 755 for bin and libexec and 644 for everything else",
};

pub static RULE_CREDENTIAL_SAFE: SecurityRule = SecurityRule {
    id: "credential-safe",
    predicate: Some("credential-safe?"),
    condition: "no user:password in a URL, before any destination can see it",
};

pub static RULE_STATE_CHANGING: SecurityRule = SecurityRule {
    id: "state-changing",
    predicate: Some("state-changing?"),
    condition: "the commands that change the machine need the human token",
};

// The one rule with no predicate behind it. A declaration is a FILE state
// reads as data (D-014), and exactly one (spec ...) form lives in it, so
// an unreadable file, an empty file and a file with a second top-level
// form all break THIS rule and refuse by its name.
pub static RULE_READABLE_DECLARATION: SecurityRule = SecurityRule {
    id: "readable-declaration",
    predicate: None,
    condition: "a declaration is one file state reads as data, holding one (spec ...) form",
};

/// Every rule above, in predicate order. The list exists so the set can be
/// counted and checked as one thing; a raise site cites a member.
pub static RULE_SET: [&SecurityRule; 9] = [
    &RULE_COMMIT_PINNED,
    &RULE_SOURCE_TRUST,
    &RULE_ORIGIN,
    &RULE_PATH_ESCAPE,
    &RULE_SYMLINK_TARGET,
    &RULE_INSTALL_MODE,
    &RULE_CREDENTIAL_SAFE,
    &RULE_STATE_CHANGING,
    &RULE_READABLE_DECLARATION,
];

/// string -> rule or `None`, when no rule carries that id.
/// WHY this exists: a refusal goes out carrying the id alone ("origin"),
/// because that is what fits in a message line and what a user greps for.
/// The reader who has that id and wants the whole rule -- what it stands
/// for, which predicate answers it, where it is enforced -- asks here, so
/// id -> rule is one lookup in one place instead of a switch each reader
/// writes. Pure: the answer comes from `RULE_SET`, never from a module
/// that might have loaded a different policy.
pub fn rule_by_id(id: &str) -> Option<&'static SecurityRule> {
    RULE_SET.iter().copied().find(|r| r.id == id)
}

/// The rule a state-changing command answers to.
pub fn rule_state_changing() -> &'static SecurityRule {
    &RULE_STATE_CHANGING
}

/// The stable id a refusal cites for `rule`.
pub fn security_rule_id(rule: &SecurityRule) -> &'static str {
    rule.id
}
