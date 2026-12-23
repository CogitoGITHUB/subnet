# directory-jump

A smarter `cd`: it remembers the folders you visit and jumps to the best match
by name, so you never type a long path twice. A zoxide fork, kept in the console
tree and built as `directory-jump` (library `shell_jump`).

## Run it

```sh
directory-jump init bash      # or zsh, fish, nu, ... print the shell hook
eval "$(directory-jump init bash)"
```

The hook defines `z` (jump) and `zi` (interactive pick) and records every `cd`.

## Commands

```sh
directory-jump add PATH        # add a folder or raise its rank
directory-jump query NAME      # print the best match for NAME
directory-jump remove PATH     # forget a folder
directory-jump edit            # inspect or change the database
directory-jump import z       # import from z, z.lua, zsh-z, autojump, fasd, atuin
```

`import` takes `--merge` to keep the existing database.

## Example

```sh
z subnet        # jump to the best-scoring folder whose path matches "subnet"
z core console  # several words: all must match, in any order
zi              # pick interactively (uses fzf-tui) when the match is ambiguous
```

The database lives under the data directory (`_ZO_DATA_DIR` overrides it); the
scoring is the usual frecency - how often a folder is used, decayed by how long
ago.
