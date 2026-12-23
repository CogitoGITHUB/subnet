# prompt

The console's prompt: a fast, customizable cross-shell prompt. A starship fork,
built as `prompt` (the crate and library keep the `starship` name).

It prints a prompt line made of modules - directory, git branch and status,
language versions, exit status, time - each shown only when it applies. The
console's default config already sources it; this package is for using it by
hand or changing what it shows.

## Run it

```sh
prompt init nu        # print the hook for a shell (nu, bash, zsh, fish, ...)
```

Add the printed line to your shell's startup file. After that the prompt is
drawn by the shell on every command.

## Commands

```sh
prompt prompt          # print the prompt once (what the shell calls)
prompt module DIR      # print one module, e.g. directory or git_branch
prompt preset          # print a preset config to start from
prompt print-config    # the config in effect, merged from the files
prompt config KEY VALUE  # edit one setting
prompt toggle MODULE     # turn a module on or off
prompt config-schema     # the schema of every setting
prompt explain         # why the last prompt looked like it did
prompt timings         # how long each module took
```

## Configuration

The config is `~/.config/starship.toml` (or `STARSHIP_CONFIG`). The console
style roles are the default palette, so the prompt follows the console theme.

## Example

```sh
prompt init nu | save -f ~/.cache/prompt.nu
# in config.nu: source ~/.cache/prompt.nu

prompt preset > ~/.config/starship.toml   # start from a preset
prompt module directory                    # see one module's output
```
