//! `profiles profile` — the profiles configured on this machine.
//!
//! Switching a shell's environment is `profiles env` plus the shell integration
//! (a child process cannot mutate its parent's environment). This command is
//! everything else: list, show, current and the derived reset list read the
//! config; create and delete change it, along with the per-profile files.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};

use crate::app::App;
use crate::cli::{ProfileArgs, ProfileCommand, ProfileCreateArgs};
use crate::commands::init::{PALETTE, non_empty};
use crate::config::Config;
use crate::config::profile::{IdentitySpec, KubeSpec, ProfileSpec};
use crate::error::ConfigError;
use crate::profile::scaffold::{self, tilde};
use crate::profile::{skeleton, vscode};
use crate::secrets::store::Secrets;

/// Run the subcommand. Returns the process exit code.
pub fn run(app: &mut App, args: &ProfileArgs) -> Result<i32> {
    let cfg = app.config()?;
    match args.command.as_ref() {
        None | Some(ProfileCommand::List { plain: false }) => list(app, &cfg, false).map(|()| 0),
        Some(ProfileCommand::List { plain: true }) => list(app, &cfg, true).map(|()| 0),
        Some(ProfileCommand::Show { name, json }) => show(app, &cfg, name, *json).map(|()| 0),
        Some(ProfileCommand::Current { summary }) => current(app, &cfg, *summary).map(|()| 0),
        Some(ProfileCommand::ResetList) => reset_list(app, &cfg).map(|()| 0),
        Some(ProfileCommand::Sync) => sync(app, &cfg).map(|()| 0),
        Some(ProfileCommand::Create(args)) => create(app, cfg, args).map(|()| 0),
        Some(ProfileCommand::Delete { name, yes }) => delete(app, cfg, name, *yes),
        Some(ProfileCommand::VscodeProfile { name, ensure }) => {
            vscode_profile(app, &cfg, name, *ensure)
        }
    }
}

/// Whether VS Code has a profile for this profile, for the `code` shell function.
///
/// It says nothing and fails nothing: the function falls back to plain `code`
/// on any non-zero exit, so a broken config or an unreadable profile list must
/// not put an error between the user and their editor.
fn vscode_profile(app: &App, cfg: &Config, name: &str, ensure: bool) -> Result<i32> {
    let Ok(platform) = app.platform() else {
        return Ok(1);
    };
    let home = &platform.home;

    // The moment VS Code is certainly closed is just before the shell starts
    // it, so this is the other chance to register what `profiles profile sync` could
    // not.
    if ensure && cfg.vscode_enabled() && !vscode::running(home) {
        for profile in cfg.profile_names() {
            let _ = vscode::register(home, &profile);
        }
    }
    Ok(i32::from(!vscode::has_profile(home, name).unwrap_or(false)))
}

/// Offer to stop VS Code so profiles can change its profile list, explaining why
/// that is needed. Returns whether VS Code is now stopped.
///
/// Answering is the only way this stops VS Code: with no one to ask, it
/// reports that VS Code is still running and the caller waits or stops.
fn stop_vscode(app: &mut App, home: &Path, purpose: &str, allow_later: bool) -> Result<bool> {
    if !vscode::running(home) {
        return Ok(true);
    }
    app.ui.warn(format!(
        "VS Code is running. It keeps its list of profiles in memory and rewrites its state \
         file whenever anything changes, so a profile added now would be overwritten. \
         VS Code has to be stopped to {purpose}."
    ));
    if !app.ui.prompter.is_interactive() {
        return Ok(false);
    }

    const QUIT: &str = "Quit VS Code (asks about unsaved files)";
    const FORCE: &str = "Force stop VS Code";
    const LATER: &str = "Leave VS Code alone";
    let mut options = vec![QUIT, FORCE];
    if allow_later {
        options.push(LATER);
    }

    // A prompt that cannot be answered (no terminal, or cancelled) means
    // VS Code stays up, which every caller already handles.
    let Ok(choice) = app
        .ui
        .prompter
        .select("profile.vscode.stop", "VS Code is running:", &options)
    else {
        return Ok(false);
    };
    let stopped = match choice.as_str() {
        QUIT => vscode::quit(home, Duration::from_secs(60))?,
        FORCE => {
            app.ui.warn(
                "Force stopping ends every integrated terminal and whatever is running in \
                 them. Unsaved editors are backed up a second or two after each change, so \
                 they come back when VS Code restarts, but the last moments of typing and \
                 the window layout may be lost.",
            );
            if !app
                .ui
                .prompter
                .confirm("profile.vscode.force", "Force stop VS Code now?", false)
                .unwrap_or(false)
            {
                return Ok(false);
            }
            vscode::force_stop(home, Duration::from_secs(10))?
        }
        _ => return Ok(false),
    };

    if !stopped {
        app.ui
            .warn("VS Code is still running (a dialog may be waiting for an answer).");
    }
    Ok(stopped)
}

fn list(app: &App, cfg: &Config, plain: bool) -> Result<()> {
    let active = active_profile();
    let default = cfg.local.default_profile();

    if plain {
        // Consumed by fzf and by shell completion: names only, nothing else.
        for name in cfg.profile_names() {
            app.ui.say(name);
        }
        return Ok(());
    }

    if cfg.profiles().is_empty() {
        app.ui.warn("no profiles configured. Run `profiles init`.");
        return Ok(());
    }

    for name in cfg.profile_names() {
        let resolved = cfg.resolve_profile(&name);
        let marker = match (&active, name == default) {
            (Some(a), _) if *a == name => "*",
            (_, true) => "·",
            _ => " ",
        };
        let detail = match &resolved {
            Ok(p) => {
                let mut bits = Vec::new();
                if let Some(e) = &p.identity.email {
                    bits.push(e.clone());
                }
                if let Some(k) = &p.kube.context {
                    bits.push(format!("kube={k}"));
                }
                bits.join("  ")
            }
            Err(e) => format!("BROKEN: {e}"),
        };
        app.ui.say(format!("{marker} {name:<14} {detail}"));
    }

    app.ui.say("");
    app.ui.say(format!("* active   · default ({default})"));
    Ok(())
}

fn show(app: &App, cfg: &Config, name: &str, json: bool) -> Result<()> {
    let p = cfg
        .resolve_profile(name)
        .with_context(|| format!("resolving profile `{name}`"))?;

    if json {
        app.ui.say(serde_json::to_string_pretty(&p)?);
        return Ok(());
    }

    app.ui.say(format!("profile       {}", p.name));
    if let Some(d) = &p.description {
        app.ui.say(format!("about     {d}"));
    }
    if let Some(spec) = cfg.profiles().get(name)
        && let Some(parent) = &spec.inherits
    {
        app.ui.say(format!("inherits  {parent}"));
    }
    if let Some(n) = &p.identity.name {
        app.ui.say(format!("git name  {n}"));
    }
    if let Some(e) = &p.identity.email {
        app.ui.say(format!("git email {e}"));
    }
    if p.identity.signing_key.is_some() {
        app.ui.say("signing   set (value withheld)");
    }
    app.ui
        .say(format!("aws       isolated: {}", p.aws_isolated()));
    app.ui.say(format!(
        "kube      {} (isolated: {})",
        p.kube.context.as_deref().unwrap_or("-"),
        p.kube_isolated()
    ));
    app.ui
        .say(format!("k9s       isolated: {}", p.k9s_isolated()));
    app.ui.say(format!(
        "coder     {} (isolated: {})",
        p.coder.url.as_deref().unwrap_or("-"),
        p.coder_isolated()
    ));
    if let Some(c) = &p.colour {
        app.ui.say(format!("tint      {c}"));
    }
    if !p.path.is_empty() {
        app.ui.say(format!("path      {}", p.path.join(", ")));
    }
    if !p.env.is_empty() {
        app.ui.say("env");
        for (k, v) in &p.env {
            let shown = match v.secret_ref() {
                Some(s) => format!("«secret:{s}»"),
                None => match v {
                    crate::config::profile::EnvValue::Literal(l) => l.clone(),
                    _ => unreachable!(),
                },
            };
            app.ui.say(format!("  {k}={shown}"));
        }
    }
    if !p.env_from.is_empty() {
        app.ui.say("envFrom");
        for (label, command) in &p.env_from {
            app.ui.say(format!("  {label}: $({command})"));
        }
    }
    Ok(())
}

fn current(app: &App, cfg: &Config, summary: bool) -> Result<()> {
    let Some(name) = active_profile() else {
        app.ui
            .say("no profile on in this shell. Run `profile <name>`.");
        return Ok(());
    };

    if !summary {
        app.ui.say(name);
        return Ok(());
    }

    // The one-line confirmation the shell function prints after a switch.
    let git = std::env::var("GIT_AUTHOR_EMAIL").unwrap_or_else(|_| "-".into());
    let kube = cfg
        .resolve_profile(&name)
        .ok()
        .and_then(|p| p.kube.context)
        .unwrap_or_else(|| "-".into());
    app.ui
        .say(format!("⛭ profile: {name}  (git={git}  kube={kube})"));
    Ok(())
}

fn reset_list(app: &App, cfg: &Config) -> Result<()> {
    // The union across every profile: this is what makes the old
    // `_profile_reset` leak impossible.
    for key in cfg.all_env_keys() {
        app.ui.say(key);
    }
    Ok(())
}

/// Create everything profiles scaffolds and does not yet exist: the base
/// skeletons, every profile's per-tool files, and VS Code profiles.
pub fn sync(app: &mut App, cfg: &Config) -> Result<()> {
    let platform = app.platform()?;
    let home = platform.home.clone();

    // The signing key seeds the ~/.gitconfig scaffold; a secret-shaped one
    // needs the store, and renders absent rather than empty when unfetched.
    let secrets = Secrets::load(&app.paths.secrets)?;
    let signing_key = cfg
        .local
        .identity
        .as_ref()
        .and_then(|i| i.signing_key.as_ref())
        .map(|v| match v {
            crate::config::profile::EnvValue::Literal(s) => s.clone(),
            crate::config::profile::EnvValue::Secret { secret } => secrets.value_or_empty(secret),
        })
        .filter(|s| !s.is_empty());

    let mut created = 0;
    let base = skeleton::wanted(cfg, &platform, signing_key.as_deref());
    let per_profile = scaffold::wanted(cfg, &home);
    for s in base.iter().chain(per_profile.iter()) {
        if scaffold::create(s, &home)? {
            created += 1;
            app.ui.ok(format!("created {}  ({})", s.display, s.how));
        }
    }
    if created == 0 {
        app.ui.say("Everything is already in place.");
    }

    let pending = scaffold::vscode_pending(cfg, &home);
    if !pending.is_empty() {
        app.ui.warn(format!(
            "VS Code is running: no profile for {} yet. Quit VS Code and run \
             `profiles profile sync` again, or open a folder with `code` from a shell \
             wearing the profile.",
            pending
                .iter()
                .map(|h| format!("`{h}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Ok(())
}

/// Add a profile to the config, then give it the per-profile files a sync would.
fn create(app: &mut App, mut cfg: Config, args: &ProfileCreateArgs) -> Result<()> {
    let name = args.name.trim();
    scaffold::check_name(name)?;
    if cfg.profiles().contains_key(name) {
        bail!(
            "profile `{name}` already exists. `profiles profile show {name}` shows it; \
             edit it in {}.",
            app.paths.config.display()
        );
    }

    let spec = ask_new_profile(app, &cfg, name, args)?;
    cfg.local.profiles.insert(name.to_string(), spec);
    // Before anything is written, so a bad parent never reaches the file.
    cfg.resolve_profile(name)?;

    let platform = app.platform()?;
    let home = &platform.home;
    let backup = backup_dir(app);
    save_config(app, &cfg, &backup)?;
    app.ui.ok(format!(
        "added profile `{name}` to {}",
        tilde(&app.paths.config, home)
    ));

    for s in scaffold::for_profile(&cfg, home, name) {
        if scaffold::create(&s, home)? {
            app.ui.ok(format!("created {}  ({})", s.display, s.how));
        }
    }

    // The VS Code profile is the one thing a running editor can undo, so it is
    // offered separately rather than scaffolded above.
    if scaffold::vscode_pending(&cfg, home)
        .iter()
        .any(|p| p == name)
    {
        let purpose = format!("give `{name}` its own VS Code profile");
        if stop_vscode(app, home, &purpose, true)? && vscode::register(home, name)? {
            app.ui.ok(format!("created VS Code profile `{name}`"));
            app.ui
                .say("Start VS Code again when you are ready; it restores your windows.");
        } else {
            app.ui.warn(format!(
                "no VS Code profile for `{name}` yet: run `profiles profile sync` with VS Code \
                 closed, or open a folder with `code` from a shell wearing it."
            ));
        }
    }

    app.ui.say("");
    app.ui.say(format!("Put it on with `profile {name}`."));
    Ok(())
}

/// The new profile's spec, from flags where given and questions where not.
///
/// Only what differs from what the profile would get anyway is recorded, as the
/// wizard does, so a child profile stays a few lines.
fn ask_new_profile(
    app: &mut App,
    cfg: &Config,
    name: &str,
    args: &ProfileCreateArgs,
) -> Result<ProfileSpec> {
    // A new client is usually "me, with a different email and cluster", so
    // inheriting from the default profile is the suggestion.
    let inherits = match (&args.inherits, args.no_inherit) {
        (_, true) => None,
        (Some(parent), false) => Some(parent.clone()),
        (None, false) => {
            let base = cfg.local.default_profile();
            let yes = cfg.profiles().contains_key(&base)
                && app.ui.prompter.confirm(
                    "profile.create.inherits",
                    &format!("Inherit defaults from `{base}`?"),
                    true,
                )?;
            yes.then_some(base)
        }
    };

    // What the profile gets without saying anything: the parent's identity, or
    // the machine identity for a profile that inherits nothing.
    let base = match &inherits {
        Some(parent) => {
            cfg.resolve_profile(parent)
                .with_context(|| format!("`{name}` would inherit from `{parent}`"))?
                .identity
        }
        None => cfg.local.identity.clone().unwrap_or_default(),
    };

    let git_name = answer(
        app,
        args.git_name.as_deref(),
        "profile.create.git_name",
        &format!("[{name}] git name"),
        base.name.as_deref().unwrap_or(""),
    )?;
    let git_email = answer(
        app,
        args.git_email.as_deref(),
        "profile.create.git_email",
        &format!("[{name}] git email"),
        base.email.as_deref().unwrap_or(""),
    )?;
    let kube_context = answer(
        app,
        args.kube_context.as_deref(),
        "profile.create.kube_context",
        &format!("[{name}] kube context (blank for none)"),
        "",
    )?;
    let colour = answer(
        app,
        args.colour.as_deref(),
        "profile.create.colour",
        &format!("[{name}] terminal tint"),
        PALETTE[cfg.profiles().len() % PALETTE.len()],
    )?;

    let identity = IdentitySpec {
        name: non_empty(git_name).filter(|n| Some(n) != base.name.as_ref()),
        email: non_empty(git_email).filter(|e| Some(e) != base.email.as_ref()),
        signing_key: None,
    };
    Ok(ProfileSpec {
        inherits,
        description: args.description.clone().and_then(non_empty),
        colour: non_empty(colour),
        identity: (identity != IdentitySpec::default()).then_some(identity),
        kube: non_empty(kube_context).map(|context| KubeSpec {
            context: Some(context),
            isolate: None,
        }),
        ..Default::default()
    })
}

/// A flag's value when it was given, else the question.
fn answer(
    app: &mut App,
    flag: Option<&str>,
    key: &str,
    message: &str,
    default: &str,
) -> Result<String> {
    match flag {
        Some(value) => Ok(value.to_string()),
        None => app.ui.prompter.text(key, message, Some(default)),
    }
}

/// Remove a profile from the config and move every file it owns to the backups,
/// including the ones profiles scaffolded and never managed. Returns 1 when the
/// user says no.
fn delete(app: &mut App, mut cfg: Config, name: &str, yes: bool) -> Result<i32> {
    if !cfg.profiles().contains_key(name) {
        return Err(ConfigError::UnknownProfile {
            name: name.to_string(),
            known: cfg.profile_names(),
        }
        .into());
    }
    scaffold::check_name(name).with_context(|| {
        format!(
            "not touching files for it; remove it from {} by hand",
            app.paths.config.display()
        )
    })?;

    // Refuse anything that would leave the config broken.
    let children: Vec<&str> = cfg
        .profiles()
        .iter()
        .filter(|(_, spec)| spec.inherits.as_deref() == Some(name))
        .map(|(child, _)| child.as_str())
        .collect();
    if !children.is_empty() {
        bail!(
            "{} inherit{} from `{name}`. Delete {}, or point `inherits:` elsewhere, first.",
            children.join(", "),
            if children.len() == 1 { "s" } else { "" },
            if children.len() == 1 { "it" } else { "them" },
        );
    }
    if cfg.local.default_profile() == name {
        bail!(
            "`{name}` is the default profile, the one new shells start in. \
             Set `meta.default_profile` to another profile in {} first.",
            app.paths.config.display()
        );
    }

    let platform = app.platform()?;
    let home = &platform.home;
    let files: Vec<PathBuf> = scaffold::owned_paths(home, name)
        .into_iter()
        .filter(|p| p.symlink_metadata().is_ok())
        .collect();

    let profile = vscode::owns_profile(home, name).unwrap_or(false);

    app.ui.say(format!(
        "Deleting profile `{name}` removes it from {} and moves its files to {}:",
        tilde(&app.paths.config, home),
        tilde(&app.paths.backups, home)
    ));
    if files.is_empty() && !profile {
        app.ui.say("  (it has no files)");
    }
    for f in &files {
        app.ui.say(format!("  - {}", tilde(f, home)));
    }
    if profile {
        app.ui.say(format!(
            "  - its VS Code profile, `{name}`, is unregistered"
        ));
    }

    // Asked before the delete confirm: nothing has been touched yet, so
    // declining here leaves the profile exactly as it was. `--yes` is for scripts,
    // which must never have VS Code stopped underneath them.
    if profile && vscode::running(home) {
        let purpose = format!("remove the `{name}` profile");
        if yes || !stop_vscode(app, home, &purpose, false)? {
            bail!("quit VS Code first: profile `{name}` has a VS Code profile. Nothing deleted.");
        }
    }

    if !yes {
        let go = app.ui.prompter.confirm(
            "profile.delete.confirm",
            &format!("Delete profile `{name}`?"),
            false,
        )?;
        if !go {
            app.ui.say("Nothing deleted.");
            return Ok(1);
        }
    }

    let backup = backup_dir(app);
    // Before the files: a profile whose directory has moved would have VS Code
    // rebuild an empty one, while an entry left after a failed move is found
    // and removed by running the delete again.
    if profile {
        vscode::unregister(home, name)?;
        app.ui.ok(format!("unregistered VS Code profile `{name}`"));
    }
    // Files before the config: if one cannot be moved, the profile is still
    // there and running the delete again picks up where this one stopped.
    for f in &files {
        scaffold::retire(f, &backup, home)?;
        app.ui.ok(format!("moved {}", tilde(f, home)));
    }
    cfg.local.profiles.shift_remove(name);
    save_config(app, &cfg, &backup)?;
    app.ui.ok(format!(
        "removed profile `{name}` from {}",
        tilde(&app.paths.config, home)
    ));
    app.ui
        .say(format!("Undo by copying back from {}", backup.display()));

    if active_profile().as_deref() == Some(name) {
        app.ui.warn(format!(
            "this shell is still wearing `{name}`. Switch with `profile {}`.",
            cfg.local.default_profile()
        ));
    }
    Ok(0)
}

/// One backup directory per command, timestamped like a bosun backup.
fn backup_dir(app: &App) -> PathBuf {
    app.paths
        .backups
        .join(chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string())
}

/// Write the config, keeping the previous one in `backup`. Saving writes the
/// file afresh from what was parsed, so comments added by hand do not
/// survive it; the copy does.
fn save_config(app: &App, cfg: &Config, backup: &Path) -> Result<()> {
    let path = &app.paths.config;
    std::fs::create_dir_all(backup).with_context(|| format!("creating {}", backup.display()))?;
    std::fs::copy(path, backup.join("config.yaml"))
        .with_context(|| format!("backing up {}", path.display()))?;
    cfg.local
        .save(path)
        .with_context(|| format!("writing {}", path.display()))
}

/// The profile this shell is wearing, from `PROFILES_PROFILE`.
fn active_profile() -> Option<String> {
    std::env::var("PROFILES_PROFILE")
        .ok()
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test, not several: the process environment is global, so separate
    /// tests mutating it would race under the default parallel runner.
    #[test]
    fn active_profile_reads_profiles_profile_and_treats_empty_as_unset() {
        // SAFETY: the whole environment dance is confined to this one test, so
        // no other test observes these variables.
        unsafe {
            std::env::remove_var("PROFILES_PROFILE");
            assert_eq!(active_profile(), None, "nothing set means no profile on");

            std::env::set_var("PROFILES_PROFILE", "work");
            assert_eq!(active_profile().as_deref(), Some("work"));

            std::env::set_var("PROFILES_PROFILE", "");
            assert_eq!(active_profile(), None, "an empty value is not a profile");

            std::env::remove_var("PROFILES_PROFILE");
        }
    }
}
