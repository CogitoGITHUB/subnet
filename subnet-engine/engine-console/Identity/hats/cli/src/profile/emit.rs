//! Rendering an [`EnvPlan`](super::EnvPlan) as shell code.
//!
//! The output is `eval`ed by the caller's shell, so two rules matter above all:
//! every value is quoted, and the script must be inert when something goes
//! wrong. `profiles env` writes nothing to stdout on failure, because a partial
//! script evaluated by a login shell is far worse than no script.

use super::{EnvPlan, ShellValue};

/// A shell dialect profiles can emit for.
pub trait ShellEmitter {
    fn name(&self) -> &'static str;
    fn emit(&self, plan: &EnvPlan) -> String;
}

/// POSIX single-quoting: wrap in single quotes and replace each embedded quote
/// with `'\''`. Safe for every byte, including newlines and `$`.
pub fn sh_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@%_+=:,./-".contains(&b))
    {
        return s.to_string();
    }
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// zsh, and by construction bash and any POSIX shell: the emitted code uses no
/// zsh-specific syntax.
#[derive(Debug, Clone, Copy, Default)]
pub struct Zsh;

impl ShellEmitter for Zsh {
    fn name(&self) -> &'static str {
        "zsh"
    }

    fn emit(&self, plan: &EnvPlan) -> String {
        let mut out = String::new();

        out.push_str(&format!("# profiles: profile {}\n", plan.profile));

        // The previous switch's envFrom keys are only known to the shell, in
        // PROFILES_ENVFROM_KEYS, so clear them first. `eval` because zsh does not
        // word-split an unquoted variable; the keys were validated against
        // [A-Za-z0-9_] when the loop below exported them, so nothing else can
        // reach the eval.
        out.push_str(
            "[ -n \"${PROFILES_ENVFROM_KEYS:-}\" ] && \
             { eval \"unset $PROFILES_ENVFROM_KEYS\"; unset PROFILES_ENVFROM_KEYS; } 2>/dev/null\n",
        );

        // Unset before you set. `2>/dev/null` because unsetting a variable that
        // was never set is noisy in some shells and harmless in all of them.
        if !plan.unset.is_empty() {
            out.push_str("unset ");
            out.push_str(&plan.unset.join(" "));
            out.push_str(" 2>/dev/null\n");
        }

        for (k, v) in &plan.set {
            // PROFILES_PROFILE is always the last entry: the envFrom commands run
            // before it, so the profile is not marked on until they have.
            if k == "PROFILES_PROFILE" {
                for (label, command) in &plan.env_from {
                    out.push_str(&env_from_block(label, command));
                }
            }
            match v {
                ShellValue::Literal(s) => out.push_str(&format!("export {k}={}\n", sh_quote(s))),
                // The command is shell code by design, from the user's own
                // config file: it goes in verbatim.
                ShellValue::Eval(cmd) => out.push_str(&format!("export {k}=\"$({cmd})\"\n")),
            }
        }

        // Guarded so re-sourcing a profile cannot grow PATH without bound.
        for p in &plan.path_prepend {
            let q = sh_quote(p);
            out.push_str(&format!(
                "case \":$PATH:\" in *:{q}:*) ;; *) PATH={q}:\"$PATH\"; export PATH;; esac\n"
            ));
        }

        if let Some(colour) = &plan.colour {
            out.push_str(&colour_line(colour));
        }

        out
    }
}

/// The loop that exports one envFrom command's `KEY=val` output.
///
/// The command runs via a heredoc command substitution, valid in sh and zsh
/// alike. Lines that are empty, comments, or whose key is not a valid
/// variable name are skipped: the key guard is also what keeps the
/// `eval "unset $PROFILES_ENVFROM_KEYS"` on the next switch safe. The value is
/// everything after the first `=`, taken literally.
fn env_from_block(label: &str, command: &str) -> String {
    format!(
        r#"# profiles: envFrom {label}
_profiles_envfrom=''
while IFS= read -r _profiles_line; do
  case "$_profiles_line" in ''|'#'*) continue ;; esac
  _profiles_k=${{_profiles_line%%=*}}
  case "$_profiles_k" in ''|[0-9]*|*[!A-Za-z0-9_]*) continue ;; esac
  export "$_profiles_k=${{_profiles_line#*=}}"
  _profiles_envfrom="$_profiles_envfrom $_profiles_k"
done <<PROFILES_EOF
$({command})
PROFILES_EOF
[ -n "$_profiles_envfrom" ] && export PROFILES_ENVFROM_KEYS="${{PROFILES_ENVFROM_KEYS:-}}$_profiles_envfrom"
unset _profiles_envfrom _profiles_line _profiles_k 2>/dev/null
"#
    )
}

/// Tint this terminal, or this tmux pane.
///
/// Inside tmux only the current pane is recoloured, so two panes can hold two
/// profiles, matching the per-shell kubeconfig property. Outside tmux, OSC 11
/// recolours the window; terminals that do not understand it ignore it.
/// Guarded on a tty so the escape never lands in a pipe or a log.
fn colour_line(colour: &str) -> String {
    if colour == "reset" {
        return "[ -t 1 ] && { [ -n \"${TMUX:-}\" ] && tmux select-pane -P 'bg=default' \
                >/dev/null 2>&1 || printf '\\033]111\\007'; }\n"
            .to_string();
    }
    let q = sh_quote(colour);
    format!(
        "[ -t 1 ] && {{ [ -n \"${{TMUX:-}}\" ] && tmux select-pane -P bg={q} >/dev/null 2>&1 \
         || printf '\\033]11;%s\\007' {q}; }}\n"
    )
}

/// The switch as JSON, for the Nushell hook.
///
/// Nushell has no `eval`: a child process cannot change its parent shell, and
/// there is no way to evaluate a string as Nushell code at runtime. So the hook
/// reads the plan as data and applies it itself, one field at a time, through
/// `$env` and `hide-env`. The shape here is that data contract.
#[derive(serde::Serialize)]
struct JsonSet<'a> {
    key: &'a str,
    value: &'a str,
    /// True when `value` is a command to run at switch time, not a literal.
    eval: bool,
}

#[derive(serde::Serialize)]
struct JsonEnvFrom<'a> {
    label: &'a str,
    command: &'a str,
}

#[derive(serde::Serialize)]
struct JsonPlan<'a> {
    /// The profile now on, or null when only folder state changed.
    profile: Option<&'a str>,
    unset: &'a [String],
    set: Vec<JsonSet<'a>>,
    env_from: Vec<JsonEnvFrom<'a>>,
    path_prepend: &'a [String],
    colour: Option<&'a str>,
    missing_secrets: &'a [String],
}

pub fn json(plan: &EnvPlan) -> String {
    let view = JsonPlan {
        profile: Some(&plan.profile),
        unset: &plan.unset,
        set: plan
            .set
            .iter()
            .map(|(key, value)| match value {
                ShellValue::Literal(s) => JsonSet {
                    key,
                    value: s,
                    eval: false,
                },
                ShellValue::Eval(command) => JsonSet {
                    key,
                    value: command,
                    eval: true,
                },
            })
            .collect(),
        env_from: plan
            .env_from
            .iter()
            .map(|(label, command)| JsonEnvFrom { label, command })
            .collect(),
        path_prepend: &plan.path_prepend,
        colour: plan.colour.as_deref(),
        missing_secrets: &plan.missing_secrets,
    };
    serde_json::to_string(&view).expect("the plan is plain data")
}

#[cfg(test)]
mod tests {
    use super::super::testkit::*;
    use super::super::{EnvOptions, EnvPlan};
    use super::*;

    fn emit(name: &str) -> String {
        let cfg = config(PROFILES);
        let s = secrets(&[("git_signing_key", "SIGNKEY"), ("jira_token", "tok-123")]);
        let plan = EnvPlan::build(
            &cfg,
            name,
            &s,
            std::path::Path::new("/home/t"),
            EnvOptions::default(),
        )
        .unwrap();
        Zsh.emit(&plan)
    }

    #[test]
    fn simple_values_are_left_unquoted_and_awkward_ones_are_quoted() {
        assert_eq!(sh_quote("simple"), "simple");
        assert_eq!(sh_quote("eu-west-2"), "eu-west-2");
        assert_eq!(sh_quote("/home/t/.kube/config"), "/home/t/.kube/config");
        assert_eq!(sh_quote("code --wait"), "'code --wait'");
        assert_eq!(sh_quote(""), "''");
    }

    /// The property that matters: nothing inside a value can escape the quotes
    /// and execute.
    #[test]
    fn dangerous_values_cannot_break_out() {
        assert_eq!(sh_quote("$(rm -rf /)"), "'$(rm -rf /)'");
        assert_eq!(sh_quote("`whoami`"), "'`whoami`'");
        assert_eq!(sh_quote("a'b"), r"'a'\''b'");
        assert_eq!(sh_quote("two\nlines"), "'two\nlines'");
        assert_eq!(sh_quote("$HOME"), "'$HOME'");
    }

    /// A token with an apostrophe in it must survive a real shell round trip.
    #[test]
    fn a_quoted_value_survives_evaluation_by_a_real_shell() {
        let nasty = "it's $HOME `x` \"q\"";
        let script = format!("printf %s {}", sh_quote(nasty));
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&script)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), nasty);
    }

    #[test]
    fn the_unset_block_comes_before_any_export() {
        let script = emit("acme");
        let unset_at = script.find("unset ").expect("no unset block");
        let export_at = script.find("export ").expect("no exports");
        assert!(unset_at < export_at, "reset must precede set:\n{script}");
    }

    #[test]
    fn the_profile_marker_is_the_last_export() {
        let script = emit("acme");
        let exports: Vec<&str> = script
            .lines()
            .filter(|l| l.starts_with("export "))
            .collect();
        assert_eq!(*exports.last().unwrap(), "export PROFILES_PROFILE=acme");
    }

    #[test]
    fn an_eval_value_is_exported_as_a_command_substitution() {
        let script = emit("acme");
        assert!(
            script.contains(r#"export AWS_ACCOUNT="$(printf 123)""#),
            "{script}"
        );
    }

    /// The previous switch's envFrom keys are cleared first, before even the
    /// static unset list, and on every switch whether or not this profile has an
    /// envFrom of its own.
    #[test]
    fn the_dynamic_env_from_unset_comes_first_on_every_switch() {
        for profile in ["normal", "acme"] {
            let script = emit(profile);
            let dynamic = script
                .find(r#"eval "unset $PROFILES_ENVFROM_KEYS""#)
                .expect("no dynamic unset");
            let fixed = script.find("\nunset ").expect("no static unset");
            assert!(dynamic < fixed, "{script}");
        }
    }

    #[test]
    fn env_from_runs_after_every_export_but_the_marker() {
        let script = emit("acme");
        let block = script
            .find("# profiles: envFrom probe")
            .expect("no envFrom");
        let gh = script.find("export GH_CONFIG_DIR").unwrap();
        let marker = script.find("export PROFILES_PROFILE").unwrap();
        assert!(gh < block && block < marker, "{script}");
    }

    /// End to end: envFrom's KEY=val lines become variables, the exported
    /// keys are recorded, and switching to a profile without envFrom clears them.
    #[test]
    fn env_from_exports_are_set_then_cleared_by_the_next_switch() {
        let probe = format!(
            "{}\nprintf '%s|%s|%s|%s\\n' \
             \"$DYN_A\" \"$DYN_B\" \"$PROFILES_ENVFROM_KEYS\" \"$AWS_ACCOUNT\"\n\
             {}\nprintf '[%s][%s][%s]\\n' \"$DYN_A\" \"$DYN_B\" \"$PROFILES_ENVFROM_KEYS\"",
            emit("acme"),
            emit("normal")
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&probe)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "a1|two words| DYN_A DYN_B|123\n[][][]",
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Lines that are not well-formed KEY=val must be skipped, both because
    /// `export` would choke and because the recorded keys are later handed to
    /// `eval "unset ..."`.
    #[test]
    fn env_from_skips_lines_that_are_not_well_formed_pairs() {
        let block = env_from_block(
            "junk",
            r"printf 'OK=1\nnot a pair\n9BAD=2\nBAD-KEY=3\n#C=4\n\nALSO_OK=x=y\n'",
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!(
                "{block}\nprintf '%s|%s|%s' \"$OK\" \"$ALSO_OK\" \"$PROFILES_ENVFROM_KEYS\""
            ))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "1|x=y| OK ALSO_OK");
    }

    #[test]
    fn path_prepends_are_idempotent() {
        let script = emit("acme");
        assert!(
            script.contains(r#"case ":$PATH:" in *:/home/t/.tenv/bin:*) ;;"#),
            "PATH guard missing:\n{script}"
        );
    }

    #[test]
    fn the_tint_is_applied_per_pane_under_tmux() {
        let script = emit("acme");
        assert!(script.contains("tmux select-pane -P bg='#331420'"));
        assert!(script.contains(r"printf '\033]11;%s\007' '#331420'"));
        assert!(script.contains("[ -t 1 ]"), "must not tint a non-tty");
    }

    #[test]
    fn reset_restores_the_terminal_default() {
        let line = colour_line("reset");
        assert!(line.contains("bg=default"));
        assert!(line.contains(r"\033]111\007"));
    }

    /// The emitted script must be valid shell, checked by a real shell rather
    /// than by eye.
    ///
    /// `sh` is always present. `zsh` is checked when installed and skipped when
    /// not, so a runner without it reports honestly instead of failing on a
    /// missing interpreter.
    #[test]
    fn the_emitted_script_parses_in_sh_and_zsh() {
        for profile in ["normal", "acme", "plain"] {
            let script = emit(profile);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("env.sh");
            std::fs::write(&path, &script).unwrap();
            for shell in ["sh", "zsh"] {
                if which::which(shell).is_err() {
                    continue;
                }
                let out = std::process::Command::new(shell)
                    .arg("-n")
                    .arg(&path)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{shell} rejected the script for {profile}:\n{script}\n{}",
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }

    /// End to end: evaluate the script in a real shell and read the result
    /// back, which is the only way to know the switch actually works.
    #[test]
    fn evaluating_the_script_produces_the_expected_environment() {
        let script = emit("acme");
        let probe = format!(
            "{script}\nprintf '%s|%s|%s|%s\\n' \
             \"$PROFILES_PROFILE\" \"$GIT_AUTHOR_EMAIL\" \"$AWS_CONFIG_FILE\" \"$JIRA_API_TOKEN\""
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&probe)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "acme|jane@acme.example|/home/t/.aws/.profiles/acme.config|tok-123"
        );
    }

    /// The per-profile git config, proven with a real git: the include costs
    /// nothing while the file is missing, reaches it once it exists, and the
    /// signing key still resolves beside it.
    #[test]
    fn git_reads_the_profiles_own_config_file() {
        if which::which("git").is_err() {
            return;
        }
        let home = tempfile::tempdir().unwrap();
        let cfg = config(PROFILES);
        let s = secrets(&[("git_signing_key", "SIGNKEY")]);
        let opts = EnvOptions {
            no_colour: true,
            ..Default::default()
        };
        let script = Zsh.emit(&EnvPlan::build(&cfg, "acme", &s, home.path(), opts).unwrap());
        let git = |key: &str| {
            let out = std::process::Command::new("sh")
                .arg("-c")
                .arg(format!("{script}\ngit config --get {key}"))
                .current_dir(home.path())
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };

        assert_eq!(
            git("user.signingkey"),
            "SIGNKEY",
            "a missing include broke git"
        );

        let file = crate::profile::git::config_path(home.path(), "acme");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "[profiles]\n\tprobe = acme\n").unwrap();
        assert_eq!(git("profiles.probe"), "acme");
        assert_eq!(git("user.signingkey"), "SIGNKEY");
    }

    /// The leak fix, proven in a real shell: start with the previous client's
    /// variables set, switch to a profile that sets none of them, and confirm
    /// they are gone.
    #[test]
    fn switching_profiles_clears_the_previous_clients_variables() {
        let script = emit("normal");
        let probe = format!(
            "export JIRA_API_TOKEN=leaked AWS_PROFILE=acme-aws JIRA_EMAIL=old\n\
             {script}\n\
             printf '[%s][%s][%s]\\n' \"$JIRA_API_TOKEN\" \"$JIRA_EMAIL\" \"$AWS_PROFILE\""
        );
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(&probe)
            .output()
            .unwrap();
        // All three are gone: the acme-only variables because no profile sets
        // them, and AWS_PROFILE because profiles clears it on every switch now
        // that per-profile AWS files have replaced it.
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "[][][]");
    }
}
