# fuzzy-finder

A very fast, portable and hackable fuzzy finder for the terminal: the console's
picker, built as `fuzzy-finder`.

It is a fork of [television](https://github.com/alexpasmantier/television) by
Alexandre Pasmantier, renamed and folded into the console workspace. It watches a
*channel* - a source command plus a preview, a UI and keybindings - and you type
to narrow its entries, preview them, and act on the selection. It is the picker
behind the shell's jump and the directory jump's interactive mode.

## Run it

```sh
fuzzy-finder                    # the default channel for this folder
fuzzy-finder files              # a named channel
fuzzy-finder list-channels      # what channels are installed
```

## Common use

```sh
fuzzy-finder files                      # fuzzy-pick a file
find . -name '*.rs' | fuzzy-finder      # pick from any command's output
git branch | fuzzy-finder              # pick a branch
fuzzy-finder --help                    # every flag
```

## Shell setup

```sh
fuzzy-finder init nu        # or bash, zsh, fish, powershell, cmd
fuzzy-finder completions nu
```

## Keys

Type to filter, `up`/`down` (or `ctrl-p`/`ctrl-n`) to move, `enter` to accept,
`tab` to toggle the selection, `esc` to quit, `ctrl-r` to reload the source.
Press `?` in the finder for the full list; each channel can rebind them.

## Channels

A channel is a small TOML prototype under the config directory: the source
command, a preview command, keybindings and layout. `fuzzy-finder update-channels`
downloads the latest collection, and you can write your own beside them.

## Configuration

Config lives in `~/.config/fzf-tui/` (`config.toml`, plus `cable/` for the
channel prototypes); `FZF_TUI_CONFIG` and `FZF_TUI_DATA` override the config and
data directories. `UPSTREAM-VERSION.txt` records the television release this
fork was taken from.

## License

MIT. The original code is Copyright (c) 2024 Alexandre Pasmantier; see
[LICENSE](LICENSE).
