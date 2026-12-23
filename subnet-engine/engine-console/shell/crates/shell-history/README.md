# shell-history

Magical shell history: one searchable, syncable history shared by every shell
and terminal on the machine.

## Run it

```sh
shell-history search        # interactive history search
shell-history init nu       # the shell hook (nu, bash, zsh, fish ...)
shell-history import        # pull in an existing history file
```

Install the hook from your shell's startup file, and every command you type is
recorded. `shell-history` then searches all of it, from any terminal.

## Commands

```sh
shell-history history ...       # manipulate the stored history
shell-history stats             # what you run, how often
shell-history search            # interactive search
shell-history init SHELL        # print the init script for a shell
shell-history import ...        # import from another shell's history
shell-history store ...         # manage the local data store
shell-history info              # where the files and variables are
shell-history doctor            # check the setup for common problems
shell-history default-config    # the default config.toml
shell-history server            # the local history server
shell-history sync ...          # sync between machines (feature)
shell-history account ...       # the sync account (feature)
```

`--json` output is available for scripting, and completions come from
`shell-history completions SHELL`.

## Example

```sh
# in ~/.config/nu/config.nu, after installing:
shell-history init nu | save -f ~/.cache/shell-history.nu
source ~/.cache/shell-history.nu

# later, in any shell:
shell-history search   # type a few words of an old command, press Enter
```

Data lives under the XDG data directory; `shell-history info` prints the exact
paths on this machine.
