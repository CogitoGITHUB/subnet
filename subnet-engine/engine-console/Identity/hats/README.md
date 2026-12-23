# profiles

**Per-terminal identity switching for the console on Linux.**

A fork of [hats](https://github.com/planesailingio/hats) (MIT), rebranded and
made Nushell-only for the console. Upstream's source, commit and version are
recorded in [UPSTREAM.md](UPSTREAM.md).

The package also carries the local identity server, [kanidm](kanidm/) - a
daemon storing identities, groups, credentials and tokens - vendored whole
under `kanidm/` with its surface rebranded (`profiles-identityd` serves,
`profiles-identity` is its client) and its config under `~/.config/profiles/`.

---

## Overview

I wear a lot of profiles: several customers and products, each with its own
environments and identities. Moving between them meant exporting environment
variables, symlinking or rendering config files, running helper scripts, or
starting a container just to work as the right identity. That time should have
gone on the actual work. Over the years I tried solving it with bash aliases
and built up a collection of bash functions to help, but there had to be a
better way. `profiles` is that better way.

With profiles you can:

- Switch your shell identity
  - git identity, SSH configs, cloud credentials, kube context, tokens
  and environment variables together with one command, `profile <name>`, in the
  current terminal only.
- Keep contexts isolated. Each profile gets its own copy of shared tool config, and
  the previous profile's variables are unset on every switch, so commands such as
  `kubectl config use-context` or `aws sso login` in one terminal never affect
  another.

It ships as a single binary with no runtime dependencies.

> Think of profiles as the chezmoi for environment variables.

The upstream project also carried a dotfiles engine; this fork keeps only the
profile switcher.

## Supported Tools

Most CLI tools store their active context in a file under your home directory, so
changing it in one terminal changes it in all of them:

| Tool         | Where the active context is stored normally    | Profiles equivalent location                            | Selected by                                                   |
| ------------ | ---------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------- |
| git          | `~/.gitconfig`                                 | `~/.gitconfig.d/<profile>`                              | `GIT_CONFIG_KEY_0`, plus `GIT_AUTHOR_*` and `GIT_COMMITTER_*` |
| kubectl      | `~/.kube/config`                               | `~/.kube/config.<profile>`                              | `KUBECONFIG`                                                  |
| AWS CLI      | `~/.aws/config` and `~/.aws/credentials`       | `~/.aws/.profiles/<profile>.config` and `<profile>.credentials` | `AWS_CONFIG_FILE`, `AWS_SHARED_CREDENTIALS_FILE`              |
| Terraform    | `~/.terraformrc` and `~/.terraform.d/`         | `~/.terraform.d/.profiles/<profile>.tfrc`                   | `TF_CLI_CONFIG_FILE`                                          |
| Azure CLI    | `~/.azure/`                                    | `~/.azure/.profiles/<profile>/`                             | `AZURE_CONFIG_DIR`                                            |
| GitHub CLI   | `~/.config/gh/`                                | `~/.config/gh/.profiles/<profile>/`                         | `GH_CONFIG_DIR`                                               |
| GnuPG        | `~/.gnupg/`                                    | `~/.gnupg/.profiles/<profile>/`                             | `GNUPGHOME`                                                   |
| VS Code      | one global `settings.json`                     | a VS Code profile per profile                           | `code --profile <profile>`, then VS Code remembers the folder     |
| npm, pip     | `~/.npmrc`, a configured index URL             | the profile's `env:`                                    | `NPM_CONFIG_USERCONFIG`, `PIP_INDEX_URL`                      |
| node, python | whatever the version manager last made default | the profile's `path:`                                   | `PATH`, prepended in that shell alone                         |
| API tokens   | wherever they were last exported               | `~/.profiles/secrets.yaml`                              | the profile's `env:` keys, unset on the next `profile`                |

This causes multiple issues including:
1. Git commits with the wrong identity
2. Switching context means updating several tools by hand, and a missed step
   produces no error.
3. Tokens, registry URLs and region variables from the previous context stay
   set until something unsets them.

Existing tools each cover part of this. git's `includeIf gitdir:` handles git
identity, based on repository location. direnv sets variables based on the
current directory. kubie isolates kube contexts. None of them covers every tool,
and using several together means several mechanisms that can disagree.

profiles applies the whole context with one command and shows the active profile in
your prompt. Switching in one terminal does not affect any other. A folder can
also name its profile in a `.profiles` file, and the shell then switches on `cd` (see
[Per-folder profiles](#per-folder-profiles)).

## Quick start

### 1. Build

The console delivers the binary as `bin/profiles`:

```sh
cargo build --release --manifest-path console/hats/Cargo.toml
```

The identity server is a second workspace under `kanidm/`, built with the
`console` profile that keeps its state in `~/.config/profiles/identity`:

```sh
KANIDM_BUILD_PROFILE=console cargo build --release \
  --manifest-path console/Identity/hats/kanidm/Cargo.toml --bin profiles-identityd
```

The console shell loads the Nushell hook from its baked default config, so a
new console window has the `profile` command already. For any other Nushell,
add `profiles shell-init nu` to `config.nu`.

### 2. Initialise

```sh
profiles init
```

This asks who you are, which features you want (per-profile ssh, VS Code
profiles), and prompts for one or more profiles: git name and email, kube context
and terminal tint. Additional profiles can inherit from an existing one. It then
scaffolds the base skeletons (`~/.gitconfig`, `~/.ssh/config`,
`~/.terraformrc`, `~/.tofurc`) and every profile's per-tool files — each created
once, never touched again. Nothing needs the network.

### 3. Switch profile

Open a new console window (its default config loads the `profile` function),
then:

```nu
profile          # interactive picker (fzf-tui)
profile acme     # or switch directly
```

If you configured a secrets backend (experimental) during `profiles init`, run
`profiles secrets fetch` to download your tokens. `profiles doctor` reports anything
missing from the machine, and `profiles profile sync` recreates any scaffold that has
gone missing.

## Example: a profile's lifecycle

### Create

`profiles profile create` adds the profile to your config and creates its per-tool files:

```console
$ profiles profile create acme --git-email jane.doe@acme.com
> Inherit defaults from `normal`? Yes
> [acme] git name Jane
> [acme] terminal tint #331420
✓ added profile `acme` to ~/.profiles/config.yaml
✓ created ~/.aws/.profiles/acme.config  (copy of ~/.aws/config)
✓ created ~/.aws/.profiles/acme.credentials  (empty)
✓ created ~/.config/k9s/profiles/acme/config.yaml  (→ ~/.config/k9s/config.yaml)
✓ created ~/.gitconfig.d/acme  (comment line)
✓ created ~/.kube/config.acme  (copy of ~/.kube/config)
✓ created ~/.ssh/config.d/acme.conf  (comment line)

Put it on with `profile acme`.
```

To give the profile its own SSH key, generate one and reference it from
`~/.ssh/config.d/acme.conf`:

```ssh-config
Host *
  IdentityFile ~/.ssh/acme.id_ed25519
  IdentitiesOnly yes
```

### Use

In the terminal where the profile is active, git, SSH and kubectl all use the profile's
settings:

```console
$ profile acme
⛭ profile: acme  (git=jane.doe@acme.com  kube=acme)

$ git var GIT_AUTHOR_IDENT
Jane <jane.doe@acme.com> 1789132800 +0100

$ ssh -G github.com | grep identityfile
identityfile /Users/jane/.ssh/acme.id_ed25519

$ echo $KUBECONFIG
/Users/jane/.kube/config.acme

$ kubectl config use-context acme-staging
Switched to context "acme-staging".
```

A second terminal that was already open keeps its own profile, including its kube
context:

```console
$ profiles profile current --summary
⛭ profile: normal  (git=jane@example.com  kube=-)

$ ssh -G github.com | grep identityfile
identityfile /Users/jane/.ssh/id_ed25519

$ echo $KUBECONFIG
/Users/jane/.kube/config.normal
```

### Delete

`profiles profile delete` removes the profile from your config and moves all of its files,
including any edits you made, to a timestamped backup directory:

```console
$ profiles profile delete acme
Deleting profile `acme` removes it from ~/.profiles/config.yaml and moves its files to ~/.profiles/backups:
  - ~/.aws/.profiles/acme.config
  - ~/.aws/.profiles/acme.credentials
  - ~/.config/k9s/profiles/acme
  - ~/.gitconfig.d/acme
  - ~/.kube/config.acme
  - ~/.ssh/config.d/acme.conf
> Delete profile `acme`? Yes
✓ moved ~/.aws/.profiles/acme.config
✓ moved ~/.aws/.profiles/acme.credentials
✓ moved ~/.config/k9s/profiles/acme
✓ moved ~/.gitconfig.d/acme
✓ moved ~/.kube/config.acme
✓ moved ~/.ssh/config.d/acme.conf
✓ removed profile `acme` from ~/.profiles/config.yaml
Undo by copying back from /Users/jane/.profiles/backups/20261211T170412Z
```

No credentials, kubeconfigs or SSH host entries for the profile remain in place.

## Day-to-day use

The most frequently used commands:

```sh
profile                      # switch this terminal (picker, or `profile <name>`)
profiles profile sync            # recreate any missing scaffold or profile
profiles secrets fetch       # refresh tokens from the vault
```

Each terminal has its own profile. Opening a new terminal for a different context
means running `profile` in that terminal, unless the folder it opens in names a profile
(see [Per-folder profiles](#per-folder-profiles)).

### Changing a profile

To change a profile's settings, such as a token or AWS account, edit its entry
under `profiles:` in `~/.profiles/config.yaml`, then run `profile <name>` again in any shell
that needs the change. Nothing else is needed, because each switch reads the
config when it runs. The exception is the top-level `identity:` block, which
seeded `~/.gitconfig` when it was scaffolded; the file is yours now, so edit
it directly.

### Adding a token

Add the token to your vault (see [Secrets](#secrets)), run `profiles secrets fetch`,
and reference it from a profile as `{ secret: <key> }`.

### Per-folder profiles

A folder can name the profile its whole tree wears. Put the profile's name in a file
called `.profiles`:

```sh
echo acme > ~/work/acme/.profiles
```

From then on, `cd` into `~/work/acme` or anywhere below it puts the acme profile
on, and a terminal that opens there starts in it. The rules:

- The nearest `.profiles` at or above the current directory wins, so a subfolder can
  name a different profile from its parent.
- Leaving the tree puts back the profile that was on before the folder took over.
- A switch happens only when the `.profiles` file in effect changes. If you run
  `profile other` by hand inside a tree, that choice stays until you leave the tree
  or cross into another one.
- The file holds one profile name. Blank lines and lines starting with `#` are
  ignored. An edit to a `.profiles` already in effect is picked up the next time the
  shell enters the tree, or in a new terminal.
- A `.profiles` that names a profile this machine does not have switches nothing, and
  prints a warning on each `cd` within that tree until it is fixed.

The file contains no code, so there is nothing to approve as there is with
direnv. A `.profiles` in a repository you cloned can only select one of your own
profiles by name, and a profile that changes on `cd` is announced with the same summary
line `profile` prints.

The shell tracks this with two variables: `PROFILES_PROFILE_FILE`, the `.profiles` file in
effect, and `PROFILES_PROFILE_PREV`, the profile to go back to. `profiles env --here` prints
what the `cd` hook would run in the current directory, and prints nothing when
there is nothing to change.

### The `profile` function

`profile` is a shell function, not a `profiles` subcommand, because a child process
cannot modify its parent shell's environment. `profiles shell-init nu` defines the
function; the console's default config already carries it. `profiles env <name>`
prints the shell code a switch would run without executing it. If `profile` is not
found, the shell started before the line was in place; open a new one.

## Prompt

Switching prints a one-line summary:

```console
$ profile acme
⛭ profile: acme  (git=jane.doe@acme.com  kube=acme)
```

The console prompt shows the active profile and kube context, coloured by
environment:

```console
╭─jane@laptop ~/git/acme/platform ‹main ✔›  󱃖 acme  ☸ staging  acme-aws
╰─➤ terraform apply

╭─jane@laptop ~/git/acme/platform ‹main ✔›  󱃖 acme  🚨 ☸ prod-eu-west-1  acme-aws
╰─➤ ▏
```

Development contexts are green, staging yellow, and production bright red with
a 🚨 marker. Any prompt can do the same: the profile is just `$PROFILES_PROFILE`.

## Configuring profiles

Profiles are defined in `~/.profiles/config.yaml`, which is machine-local and not kept
in git:

```yaml
features:
  ssh: true        # per-profile ~/.ssh/config.d/<profile>.conf
  vscode: false    # per-profile VS Code profiles and the `code` wrapper
profiles:
  normal:
    colour: "#2a2040"
    identity: { name: Jane, email: jane@example.com }

  acme:
    inherits: normal
    colour: "#331420"
    identity: { email: jane.doe@acme.com }
    kube: { context: acme }
    env:
      JIRA_TOKEN: { secret: acme/jira }
      GH_TOKEN: $(gh auth token)
    envFrom:
      vault: $(vault-env --format=dotenv)
```

- `inherits` merges in the parent profile, so a child only needs to specify what
  differs.
- `{ secret: ... }` is a reference to a fetched secret. The value itself is
  never stored in this file.
- A value that is exactly `$(command)` is evaluated by the shell at switch
  time. It runs after profiles' own variables are exported, so `$(gh auth token)`
  reads the profile's own `GH_CONFIG_DIR`, not the previous profile's. A secret's
  value is never evaluated, whatever it contains; only text written in this
  file becomes code.
- `envFrom` names commands whose output is `KEY=val` lines, one variable per
  line, all exported. The keys are only known at runtime, so the switch
  records them in `PROFILES_ENVFROM_KEYS` and the next switch unsets them before
  anything else — the same no-leak guarantee as `env`, enforced dynamically.
  Lines that are empty, start with `#`, or have no well-formed key are
  skipped.

Both kinds of eval run on every new shell as well as every switch, so the
commands should be fast and safe to repeat. A failing command leaves its
variable(s) empty for that shell, with the error on stderr.

### Base skeletons

`profiles init` (and `profiles profile sync` after it) scaffolds the shared files the
per-profile mechanisms hang off, each created once and then yours:

- `~/.gitconfig` — the fallback identity, plus an `[include]` of a machine
  styling fragment (`~/.config/git/style.gitconfig`), which git skips when it
  does not exist.
- `~/.ssh/config` — the three-layer Include skeleton, plus `~/.ssh/config.d/`
  with its README and `~/.ssh/known_hosts.d/` (with `features.ssh`).
- `~/.terraformrc` and `~/.tofurc` — a shared provider cache and checkpoint
  off, plus the cache directory itself.

### Per-profile tool isolation

By default each profile gets its own configuration for the tools below, so commands
such as `kubectl config use-context`, `aws sso login`, `terraform init`,
`az login`, `gh auth login` or `gpg --import` only affect the shell that ran
them.

| Tool         | Per-profile location                                 | Selected by                                      | Opt out                             |
| ------------ | ------------------------------------------------ | ------------------------------------------------ | ----------------------------------- |
| kubectl      | `~/.kube/config.<profile>`                           | `KUBECONFIG`                                     | `kube: { isolate: false }`          |
| AWS CLI      | `~/.aws/.profiles/<profile>.config`, `<profile>.credentials` | `AWS_CONFIG_FILE`, `AWS_SHARED_CREDENTIALS_FILE` | `aws: { isolate: false }`           |
| Terraform    | `~/.terraform.d/.profiles/<profile>.tfrc`                | `TF_CLI_CONFIG_FILE`                             | `terraform: { isolate: false }`     |
| Azure CLI    | `~/.azure/.profiles/<profile>/`                          | `AZURE_CONFIG_DIR`                               | `azure: { isolate: false }`         |
| GitHub CLI   | `~/.config/gh/.profiles/<profile>/`                      | `GH_CONFIG_DIR`                                  | `github: { isolate: false }`        |
| GnuPG        | `~/.gnupg/.profiles/<profile>/`                          | `GNUPGHOME`                                      | `gpg: { isolate: false }`           |
| k9s          | `~/.config/k9s/profiles/<profile>/`                      | `K9S_CONFIG_DIR`                                 | `k9s: { isolate: false }`           |
| coder        | `~/.config/coderv2/profiles/<profile>/`                  | `CODER_CONFIG_DIR`                               | `coder: { isolate: false }`         |
| VS Code      | a profile named after the profile                    | `code --profile <profile>`, then VS Code remembers   | `features.vscode`                   |
| SSH          | `~/.ssh/config.d/<profile>.conf`                     | `PROFILES_PROFILE`, expanded in `~/.ssh/config`          | `features.ssh`                      |
| git          | `~/.gitconfig.d/<profile>`                           | `include.path` via `GIT_CONFIG_KEY_0`            | n/a                                 |

#### SSH

`~/.ssh/config` includes `~/.ssh/config.d/${PROFILES_PROFILE}.conf`, then
`~/.ssh/config.d/common.conf` for hosts shared by all profiles, then the
`Host *` defaults. ssh expands the variable per process, so each shell sees only
the hosts and keys of its active profile; `github.com` can use a different key in
each terminal without wrapper scripts. These files are machine-local, and
`~/.ssh/config.d/README` describes the layout. Requires OpenSSH 9.9 or later,
which `profiles doctor` checks.

#### git

Settings in `~/.gitconfig.d/<profile>`, such as `url.insteadOf` or
`core.sshCommand`, apply only in shells wearing that profile.

#### k9s

Each profile's k9s directory links to the shared `~/.config/k9s` files, so
plugins and aliases are kept separate per profile while the theme is shared.

#### coder

`CODER_CONFIG_DIR` also moves the session token out of the shared
credential store and into the profile's directory, so each profile has its own login.
`coder: { url: https://coder.acme.com }` exports `CODER_URL` for the profile. profiles
sets `CODER_SSH_CONFIG_FILE`, so `coder config-ssh` writes workspace hosts into
the profile's `~/.ssh/config.d/<profile>.conf` rather than the shared `~/.ssh/config`.

#### Terraform

profiles scaffolds `~/.terraformrc` and `~/.tofurc` with the same settings: a
provider cache shared by both tools at `~/.cache/opentofu/plugin-cache`
(created by `profiles profile sync`, since neither tool creates it), and Terraform's
checkpoint calls switched off. Tokens stay out of both files; give a profile
`TF_TOKEN_<host>: { secret: <key> }` in its `env:` instead.

`TF_CLI_CONFIG_FILE` points each profile at its own `.terraform.d/.profiles/<profile>.tfrc`,
seeded once from the shared `~/.terraformrc` (or `~/.tofurc`, on a machine with
only that). OpenTofu honours the variable too, so the one file serves both
tools. Seeding is one-shot: a later change to the shared files does not reach
a profile that already has its copy. Setting the variable also makes Terraform
skip the shared `~/.terraform.d` directory, so a profile's `credentials`,
`credentials_helper`, `plugin_cache_dir` and `provider_installation` settings
stand alone. Note that `terraform login` always writes its token to the shared
`~/.terraform.d/credentials.tfrc.json`, which the profile no longer reads; a profile
that wants HCP tokens per-profile writes a `credentials` block into its own tfrc
or exports `TF_TOKEN_app_terraform_io`.

#### Azure CLI

`AZURE_CONFIG_DIR` points each profile at its own `~/.azure/.profiles/<profile>/` directory,
isolating the token cache and cloud configuration from `az login` and `az account set`.

#### GitHub CLI

`GH_CONFIG_DIR` points each profile at its own `~/.config/gh/.profiles/<profile>/` directory,
isolating authentication tokens and host configuration from `gh auth login`.

#### GnuPG

`GNUPGHOME` points each profile at its own `~/.gnupg/.profiles/<profile>/` directory: its
own keyring, its own ownertrust, and its own gpg-agent, because the agent binds
its socket inside the home it serves. A key imported for one client is
invisible to the others, and a passphrase typed in one terminal is cached for
that profile alone.

A new profile's home is seeded from `~/.gnupg` with configuration and public
material only — `gpg.conf`, `gpg-agent.conf`, `dirmngr.conf`, the public
keyring and the trustdb. Secret keys are deliberately not copied: a profile's key
is imported into the profile, from a shell wearing it.

```sh
profile acme
gpg --import acme.key.asc      # or: gpg --full-generate-key
```

To sign that profile's commits with that profile's key, name the key id in the profile's
`identity: { signing_key: ... }` (a `{ secret: ... }` reference works, and
profiles exports it as `user.signingkey` per shell), then put
`[commit] gpgsign = true` in `~/.gitconfig.d/<profile>` so it applies under that
profile alone.

Worth knowing:

- `gpgconf --kill gpg-agent` stops the agent of the profile you are wearing, not
  the others. Each profile's agent starts on its first use.
- `GPG_TTY` is per-terminal rather than per-profile, so profiles neither sets nor
  clears it; `export GPG_TTY=$(tty)` belongs in your shell config.
- The agent's socket path has to fit in 104 bytes, home directory and profile name
  included, or the agent cannot bind and gpg reports only `No agent running`.
  `profiles doctor` measures it, so you are told which profile instead.
- `profiles profile delete` moves the whole home to `~/.profiles/backups/`, imported keys
  and all, rather than deleting it.

### VS Code profiles

Editor settings are not environment variables, so VS Code is handled with its
own mechanism: a profile per profile, named after the profile. Each profile has its own
global `settings.json`, seeded from yours, and shares everything else with the
default profile, extensions and their state included. Turn this on with
`features.vscode`.

**profiles creates and removes the profiles**, because a profile can only be
registered while VS Code is closed: VS Code keeps its profile list in memory
and rewrites it whenever anything changes.

- `profiles profile create` and `profiles profile sync` register the missing ones. With
  VS Code open, `create` offers to quit or force stop it, and otherwise leaves
  the profile for the next sync. `profiles doctor` lists what is outstanding.
- `profiles profile delete` unregisters the profile and moves its directory to
  `~/.profiles/backups/`, once VS Code is stopped. A profile you made by hand with
  the profile's name is never touched.

**Three things then choose the profile for a folder:**

- VS Code remembers the profile a folder was last opened with, and reopens it
  that way, whether the profile was chosen by hand or by `code`.
- In a shell wearing a profile, `code <path>` opens with that profile's profile, which
  is also how a profile that is still missing gets registered: VS Code is
  closed at that moment.
- A folder that belongs to one profile can say so in `.vscode/settings.json`:

  ```json
  { "profiles.profiles": "acme" }
  ```

  The profiles extension (in [vscode/profiles](vscode/profiles), packaged as a `.vsix` on
  each release; install it with `code --install-extension`) then offers to
  switch profile whenever that folder is opened under another one, and warns
  whenever a `.profiles` file or active profile is detected so the profile can be
  created or managed through VS Code's own profile manager. It cannot switch
  by itself: VS Code's switch command always asks, and offers no API to a
  profile.

Worth knowing:

- A folder that is already open in a window is only focused, so its profile
  does not change.
- Opening a folder from another profile's shell changes the profile VS Code
  remembers for it.
- `EDITOR="code --wait"`, run by git, does not go through the shell function.
- A window takes the environment of the shell that ran `code`, merged over
  VS Code's own. After a restart or a Dock launch, windows keep their profile
  but get the login shell's environment, so run `profile <name>` in their
  terminals.
- VS Code Insiders, OSS builds and snap or flatpak installs keep their state
  elsewhere and are not covered.

### Per-profile files

`profiles profile create` creates these files along with the profile, and `profiles profile sync`
creates any that are missing for existing profiles:

- ssh and git: a file containing a comment line
- AWS, kube and Terraform: a copy of the shared config file
- k9s: links to the shared config and theme
- coder, azure, github: an empty directory, mode 0700
- GnuPG: a directory at mode 0700 holding the shared `~/.gnupg`'s config and
  public keys, an empty `private-keys-v1.d/`, and a `gpg.conf` comment header
  when there was no shared one to copy
- VS Code: a profile registered with VS Code, its `settings.json` a copy of
  your default one, mode 0700 (only with `features.vscode`, and only while
  VS Code is closed)

After creation, profiles does not modify these files. `profiles profile delete <name>` is
the only command that removes them, and it moves them to `~/.profiles/backups/`
rather than deleting them. If you remove a profile from `config.yaml` by hand, profiles
can no longer find its files, so use `profiles profile delete` instead.

## Commands

|                                  |                                                             |
| -------------------------------- | ----------------------------------------------------------- |
| `profile [name]`                     | Switch this shell. Without a name, shows a picker.          |
| `profiles init`                      | The wizard: identity, features, profiles, secrets               |
| `profiles profile list`                  | List profiles, marking the active one                           |
| `profiles profile show <name>`           | Show one profile with inheritance resolved                      |
| `profiles profile current`               | Show the profile active in this shell                           |
| `profiles profile sync`                  | Create every missing skeleton, per-profile file and profile     |
| `profiles profile create <name>`         | Add a profile and create its files, via flags or prompts        |
| `profiles profile delete <name>`         | Remove a profile and move its files to backups                  |
| `profiles profile vscode-profile <name>` | Say whether VS Code has that profile's profile; used by `code`  |
| `profiles env <name>`                | Print the shell code a switch would run, without running it |
| `profiles pick`                     | Choose a profile with fzf-tui and print its name |
| `profiles env --here`                | The same for the nearest `.profiles` file; used by the `cd` hook |
| `profiles secrets fetch`             | Download tokens from the vault                              |
| `profiles doctor`                    | Check this machine has what profiles needs                      |
| `profiles test`                      | Run end-to-end tests of the switcher in real shells         |
| `profiles shell-init nu`             | Print the Nushell `profile` hook to paste into `config.nu`       |
| `profiles completions <shell>`       | Print the completion script for `profiles`                      |
| `profiles version`                   | Show the binary version                                     |

Every command accepts `--help`.

## Secrets

Tokens are fetched from Bitwarden or a self-hosted Vaultwarden into
`~/.profiles/secrets.yaml` (mode 0600). Shells read from this file, so switching
profiles does not require network access.

Vault items are selected by label rather than name: add a custom field named
`profiles` whose value is the secret key, or place the item in a folder named
`profiles`. Adding a secret requires no change to this repository.

The vault credentials can be encrypted to a key generated in a YubiKey's PIV
applet, which cannot be exported. `age-plugin-yubikey`, which performs the
decryption, is installed as a dependency of profiles.

```sh
profiles secrets enrol-yubikey     # generate the key and encrypt the credentials
profiles secrets fetch             # touch the YubiKey when it flashes
```

Without a YubiKey, `profiles secrets fetch` prompts for the credentials each time
and does not store them. On Linux, the plugin also requires the `pcscd` system
service to access the smartcard; `profiles doctor` checks for it.

`secrets.expected` in the config lists keys nothing in a profile refers to but
`profiles secrets status` should still warn about — `git_signing_key`, which only
the scaffolded `~/.gitconfig` reads, is seeded there by the wizard.

## File layout

| Path                         | Contents                                                                                  |
| ---------------------------- | ----------------------------------------------------------------------------------------- |
| `cli/`                       | The `profiles` source code, in Rust.                                                       |
| `~/.profiles/config.yaml`    | Your profiles, identity, features and endpoints. Machine-local, not in git.                |
| `~/.profiles/secrets.yaml`   | Fetched tokens, mode 0600.                                                                 |
| `~/.profiles/backups/`       | Files a deleted profile owned, and replaced configs.                                       |
| `~/.ssh/config.d/`           | SSH hosts and keys: `<profile>.conf` per profile, `common.conf` for all. Not in git.       |
| `~/.gitconfig.d/`            | Per-profile git settings in `<profile>`, included by shells wearing that profile. Not in git. |
| `~/.config/k9s/profiles/`    | Per-profile k9s config in `<profile>/`, linked to the shared theme. Machine-local.         |
| `~/.config/coderv2/profiles/`| Per-profile coder login in `<profile>/`: URL and session token, mode 0700.                 |
| `~/.gnupg/.profiles/`        | Per-profile GnuPG home in `<profile>/`: keyring, trustdb and agent, mode 0700.             |

## Development

```sh
cargo fmt --all
cargo test
cargo check
```

## Licence

MIT. See [LICENSE](LICENSE). This is a fork of
[hats](https://github.com/planesailingio/hats), also MIT.

The identity server under `kanidm/` is [kanidm](https://github.com/kanidm/kanidm),
MPL-2.0: see [kanidm/LICENSE.md](kanidm/LICENSE.md) and
[kanidm/UPSTREAM.md](kanidm/UPSTREAM.md).
