# Profiles plan (done)

## Source

- https://github.com/planesailingio/hats
- commit 8a005784f1741de33dffc367259b6631b785c0e5
- MIT, Rust, workspace member `cli`
- copy: console/hats, attribution in console/hats/UPSTREAM.md and
  console/upstream-version.txt

## What it is

Per-terminal identity switching (git, ssh, gpg, aws, azure, kube, k9s,
terraform, vscode, github, coder) through environment variables.

## Done

- Rebranded as `profiles`: crate and binary, `PROFILES_*` variables,
  `~/.profiles`, the `.profiles` folder file, and profile for every hat.
- Nushell hook instead of zsh: Nushell has no eval, so the hook applies
  `profiles env --json` itself; it is baked into the console default config
  (console-config/default_files/default_config.nu) and printed by
  `profiles shell-init nu`.
- console git-tui, ssh-manager and git-secrets read: upstream's git/ssh
  modules only compute config paths, and those three are interactive
  binaries in another workspace, so upstream logic stayed.
- Wired: console.run build stage and `bin/profiles` deliver entry; the
  `profile` command and its completion in the shell. No console-screen key
  (not a one-edit change; it belongs in command_runner.rs plus keymap.rs).
- Colours from the console style roles (text, dim, error, bg).

## Open question

Only worth it if he works as several identities (client or separate
GitHub accounts). With one account it adds little.
