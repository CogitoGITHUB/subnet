//! `profiles env <profile>` and `profiles shell-init <shell>`.
//!
//! These two are the profile switcher. `env` prints the shell code for one
//! switch; `shell-init` prints the `profile` function that evals it.
//!
//! `env` runs on every new shell, so it has one overriding requirement: when
//! anything goes wrong it must print *nothing* to stdout and exit cleanly under
//! `--quiet`. A login shell evaluating a partial script is a much worse failure
//! than a shell with no profile.

use anyhow::Result;

use crate::app::App;
use crate::cli::{EnvArgs, ShellInitArgs};
use crate::profile::emit::{ShellEmitter, Zsh, json, sh_quote};
use crate::profile::folder::{self, Step};
use crate::profile::{EnvOptions, EnvPlan, aws, azure, coder, github, gpg, k9s, kube, terraform};
use crate::secrets::store::Secrets;

/// The integration script, compiled into the binary so a mid-upgrade repo
/// cannot leave a shell without its `profile` function.
const NU_INIT: &str = include_str!("../../shell/profiles.nu");

pub fn env(app: &mut App, args: &EnvArgs) -> Result<()> {
    // Under --quiet nothing may reach stdout on failure. Build the whole script
    // first, then print it in one go.
    match build(app, args) {
        Ok(script) => {
            print!("{script}");
            Ok(())
        }
        Err(e) if args.quiet => {
            app.ui.warn(format!("profiles env: {e:#}"));
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn build(app: &mut App, args: &EnvArgs) -> Result<String> {
    // `--here` runs on every `cd`, and on most of them nothing changes, so
    // settle that before paying for the configuration.
    let shell = folder::Shell::from_env();
    let step = if args.here {
        match folder::decide(&std::env::current_dir()?, &shell)? {
            Step::Nothing => return Ok(String::new()),
            step => Some(step),
        }
    } else {
        None
    };

    let cfg = app.config()?;
    let secrets = Secrets::load(&app.paths.secrets)?;
    let platform = app.platform()?;

    let opts = EnvOptions {
        no_kube: args.no_kube,
        no_aws: args.no_aws,
        no_colour: args.no_colour,
        reset_only: args.reset,
    };
    let name = match (&step, &args.profile) {
        (Some(Step::Enter { profile, .. }), _) => profile.clone(),
        // The profile to go back to may have been deleted since.
        (Some(Step::Leave { prev }), _) => prev
            .clone()
            .filter(|p| cfg.profiles().contains_key(p))
            .unwrap_or_else(|| cfg.local.default_profile()),
        (_, Some(n)) => n.clone(),
        (_, None) => cfg.local.default_profile(),
    };

    // A folder that asks for the profile already on changes only the folder state.
    if let Some(step) = &step
        && shell.profile.as_deref() == Some(name.as_str())
    {
        return Ok(folder_state_only(step, args.json));
    }

    let mut plan = EnvPlan::build(&cfg, &name, &secrets, &platform.home, opts)?;

    match &step {
        Some(Step::Enter { file, prev, .. }) => {
            // At the front: PROFILES_PROFILE stays the last thing a switch sets.
            if let Some(prev) = prev {
                plan.set
                    .shift_insert(0, folder::PREV_VAR.into(), prev.clone().into());
            }
            plan.set.shift_insert(
                0,
                folder::FILE_VAR.into(),
                file.to_string_lossy().into_owned().into(),
            );
        }
        Some(Step::Leave { .. }) => {
            plan.unset
                .extend([folder::FILE_VAR.into(), folder::PREV_VAR.into()]);
            plan.unset.sort();
        }
        _ => {}
    }

    // Seed the per-profile kubeconfig and select its context here, in the
    // process, rather than emitting shell to do it. Both act on files, not on
    // the parent shell, so there is nothing to gain from deferring them, and
    // failures stay out of the evaluated script.
    if plan.aws_config.is_some() {
        match aws::isolate(&platform.home, &name) {
            Ok((config, credentials)) => {
                plan.set.insert(
                    "AWS_CONFIG_FILE".into(),
                    config.to_string_lossy().into_owned().into(),
                );
                plan.set.insert(
                    "AWS_SHARED_CREDENTIALS_FILE".into(),
                    credentials.to_string_lossy().into_owned().into(),
                );
            }
            // Falling back to the shared files would silently reintroduce the
            // leak, so drop the pointers instead and say so.
            Err(e) => {
                app.ui.detail(format!("aws isolation skipped: {e:#}"));
                plan.set.shift_remove("AWS_CONFIG_FILE");
                plan.set.shift_remove("AWS_SHARED_CREDENTIALS_FILE");
            }
        }
    }

    if let Some(kc) = plan.kubeconfig.clone() {
        match kube::isolate(&platform.home, &name) {
            Ok(path) => {
                plan.set.insert(
                    "KUBECONFIG".into(),
                    path.to_string_lossy().into_owned().into(),
                );
                if let Some(ctx) = &plan.kube_context
                    && !kube::use_context(&path, ctx)
                {
                    app.ui
                        .detail(format!("could not select kube context `{ctx}`"));
                }
            }
            Err(e) => app.ui.detail(format!("kube isolation skipped: {e:#}")),
        }
        let _ = kc;
    }

    // The theme links must be in a profile's k9s directory before k9s first runs
    // there, or k9s writes a default config.yaml and the profile loses the theme.
    if plan.k9s_config_dir.is_some() {
        match k9s::isolate(&platform.home, &name) {
            Ok(dir) => {
                plan.set.insert(
                    "K9S_CONFIG_DIR".into(),
                    dir.to_string_lossy().into_owned().into(),
                );
            }
            Err(e) => {
                app.ui.detail(format!("k9s isolation skipped: {e:#}"));
                plan.set.shift_remove("K9S_CONFIG_DIR");
            }
        }
    }

    // Once CODER_CONFIG_DIR is set the session token is written there, so the
    // directory must exist, owner-only, before the first `coder login`.
    if plan.coder_config_dir.is_some() {
        match coder::isolate(&platform.home, &name) {
            Ok(dir) => {
                plan.set.insert(
                    "CODER_CONFIG_DIR".into(),
                    dir.to_string_lossy().into_owned().into(),
                );
            }
            Err(e) => {
                app.ui.detail(format!("coder isolation skipped: {e:#}"));
                plan.set.shift_remove("CODER_CONFIG_DIR");
            }
        }
    }

    // The per-profile config directories must exist before az or gh write their
    // tokens into them, or the first login lands in a missing path.
    if plan.terraform_config_file.is_some() {
        match terraform::isolate(&platform.home, &name) {
            Ok(file) => {
                plan.set.insert(
                    "TF_CLI_CONFIG_FILE".into(),
                    file.to_string_lossy().into_owned().into(),
                );
            }
            Err(e) => {
                app.ui.detail(format!("terraform isolation skipped: {e:#}"));
                plan.set.shift_remove("TF_CLI_CONFIG_FILE");
            }
        }
    }

    if plan.azure_config_dir.is_some() {
        match azure::isolate(&platform.home, &name) {
            Ok(dir) => {
                plan.set.insert(
                    "AZURE_CONFIG_DIR".into(),
                    dir.to_string_lossy().into_owned().into(),
                );
            }
            Err(e) => {
                app.ui.detail(format!("azure isolation skipped: {e:#}"));
                plan.set.shift_remove("AZURE_CONFIG_DIR");
            }
        }
    }

    if plan.github_config_dir.is_some() {
        match github::isolate(&platform.home, &name) {
            Ok(dir) => {
                plan.set.insert(
                    "GH_CONFIG_DIR".into(),
                    dir.to_string_lossy().into_owned().into(),
                );
            }
            Err(e) => {
                app.ui.detail(format!("github isolation skipped: {e:#}"));
                plan.set.shift_remove("GH_CONFIG_DIR");
            }
        }
    }

    // gpg creates a missing GNUPGHOME itself, but at whatever the umask allows
    // and with no keyring to start from, so seed it here: an open home makes
    // gpg warn on every run, and a profile's first `gpg --import` should land next
    // to the public keys it already trusted.
    if plan.gpg_home.is_some() {
        match gpg::isolate(&platform.home, &name) {
            Ok(dir) => {
                plan.set.insert(
                    "GNUPGHOME".into(),
                    dir.to_string_lossy().into_owned().into(),
                );
            }
            // Pointing gpg at a home profiles could not make would have gpg build
            // one of its own there, mode and all, so drop the pointer: the
            // shell falls back to the shared ~/.gnupg, and says it has.
            Err(e) => {
                app.ui.detail(format!("gpg isolation skipped: {e:#}"));
                plan.set.shift_remove("GNUPGHOME");
            }
        }
    }

    if !plan.missing_secrets.is_empty() && !args.quiet {
        app.ui.warn(format!(
            "profile `{name}` refers to {} unfetched secret{}: {}. Run `profiles secrets fetch`.",
            plan.missing_secrets.len(),
            if plan.missing_secrets.len() == 1 {
                ""
            } else {
                "s"
            },
            plan.missing_secrets.join(", ")
        ));
    }

    if args.json {
        Ok(json(&plan))
    } else {
        Ok(Zsh.emit(&plan))
    }
}

/// The script for a `--here` step that keeps the profile and moves only the
/// folder state.
fn folder_state_only(step: &Step, as_json: bool) -> String {
    let (unset, set): (Vec<&str>, Vec<(&str, String)>) = match step {
        Step::Enter { file, prev, .. } => (
            Vec::new(),
            std::iter::once((folder::FILE_VAR, file.to_string_lossy().into_owned()))
                .chain(prev.iter().map(|p| (folder::PREV_VAR, p.clone())))
                .collect(),
        ),
        Step::Leave { .. } => (vec![folder::FILE_VAR, folder::PREV_VAR], Vec::new()),
        Step::Nothing => return String::new(),
    };

    if as_json {
        let view = serde_json::json!({
            "profile": null,
            "unset": unset,
            "set": set
                .iter()
                .map(|(key, value)| serde_json::json!({
                    "key": key,
                    "value": value,
                    "eval": false,
                }))
                .collect::<Vec<_>>(),
            "env_from": [],
            "path_prepend": [],
            "colour": null,
            "missing_secrets": [],
        });
        return view.to_string();
    }

    let mut out = String::new();
    for (key, value) in &set {
        out.push_str(&format!("export {key}={}\n", sh_quote(value)));
    }
    if !unset.is_empty() {
        out.push_str(&format!("unset {} 2>/dev/null\n", unset.join(" ")));
    }
    out
}

pub fn shell_init(_app: &mut App, args: &ShellInitArgs) -> Result<()> {
    // shell-init must work before `profiles init` has run: the hook only calls
    // the binary, and a missing config is handled by the binary at call time.
    if args.shell != "nu" && args.shell != "nushell" {
        anyhow::bail!(
            "profiles can only emit Nushell integration (asked for `{}`)",
            args.shell
        );
    }

    print!("{NU_INIT}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_integration_script_is_the_nushell_hook() {
        assert!(NU_INIT.contains("def --env profile"));
        assert!(NU_INIT.contains("def --env profiles-apply"));
        assert!(NU_INIT.contains("def --env profiles-here"));
        assert!(NU_INIT.contains("nu-complete profiles"));
    }

    #[test]
    fn the_baseline_is_quiet_and_cannot_break_a_shell() {
        assert!(NU_INIT.contains("^profiles env --quiet --json | complete"));
        assert!(
            NU_INIT.contains("if $run.exit_code == 0"),
            "a failed baseline must be ignored"
        );
    }

    #[test]
    fn the_cd_hook_follows_dot_profiles_files() {
        assert!(NU_INIT.contains("^profiles env --here --quiet --json"));
        assert!(NU_INIT.contains("hooks.env_change.PWD"));
        assert!(
            NU_INIT.contains("append {|| profiles-here }"),
            "the here hook is appended, not replacing the user's own"
        );
    }

    #[test]
    fn the_switch_captures_before_it_applies() {
        let capture = NU_INIT
            .find("^profiles env $target --json | complete")
            .unwrap();
        let apply = NU_INIT
            .find("profiles-apply ($run.stdout | from json)")
            .unwrap();
        assert!(
            capture < apply,
            "must not apply a stream that may fail midway"
        );
    }
}
