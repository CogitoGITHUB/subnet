# Built-in default config, evaluated before the user config.nu.
# Holds the history hook and the CTRL-R / Up keybindings,
# so history works out of the box with no setup.
# Source this in your ~/.config/nushell/config.nu
# minimum supported version = 0.93.0
module compat {
  export def --wrapped "random uuid -v 7" [...rest] { console history uuid }
}
use (if not (
    (version).major > 0 or
    (version).minor >= 103
) { "compat" }) *

if 'CONSOLE_SHELL_HISTORY_SESSION' not-in $env or ('CONSOLE_SHELL_HISTORY_SHLVL' not-in $env) or ($env.CONSOLE_SHELL_HISTORY_SHLVL != ($env.SHLVL? | default "")) {
    $env.CONSOLE_SHELL_HISTORY_SESSION = (random uuid -v 7 | str replace -a "-" "")
    $env.CONSOLE_SHELL_HISTORY_SHLVL = ($env.SHLVL? | default "")
}
hide-env -i CONSOLE_SHELL_HISTORY_HISTORY_ID

def _shell_history_osc133_command_executed [] {
    if 'CONSOLE_SHELL_HISTORY_PTY_PROXY_ACTIVE' not-in $env {
        return
    }
    if 'CONSOLE_SHELL_HISTORY_HISTORY_ID' not-in $env or ($env.CONSOLE_SHELL_HISTORY_HISTORY_ID | is-empty) {
        return
    }

    print -n $"(char -u '1b')]133;C(char bel)"
}

def _shell_history_osc133_command_finished [exit_code: int] {
    if 'CONSOLE_SHELL_HISTORY_PTY_PROXY_ACTIVE' not-in $env {
        return
    }
    if 'CONSOLE_SHELL_HISTORY_HISTORY_ID' not-in $env or ($env.CONSOLE_SHELL_HISTORY_HISTORY_ID | is-empty) {
        return
    }

    print -n $"(char -u '1b')]133;D;($exit_code);history_id=($env.CONSOLE_SHELL_HISTORY_HISTORY_ID);session_id=($env.CONSOLE_SHELL_HISTORY_SESSION)(char bel)"
}

# Magic token to make sure we don't record commands run by keybindings
let CONSOLE_SHELL_HISTORY_KEYBINDING_TOKEN = $"# (random uuid)"

let _shell_history_pre_execution = {||
    if ($nu | get history-enabled?) == false {
        return
    }
    let cmd = (commandline)
    if ($cmd | is-empty) {
        return
    }
    if not ($cmd | str starts-with $CONSOLE_SHELL_HISTORY_KEYBINDING_TOKEN) {
        $env.CONSOLE_SHELL_HISTORY_HISTORY_ID = (console history history start -- $cmd | complete | get stdout | str trim)
        _shell_history_osc133_command_executed
    }
}

let _shell_history_pre_prompt = {||
    let last_exit = $env.LAST_EXIT_CODE
    if 'CONSOLE_SHELL_HISTORY_HISTORY_ID' not-in $env {
        return
    }
    _shell_history_osc133_command_finished $last_exit
    with-env { CONSOLE_SHELL_HISTORY_LOG: error } {
        if (version).minor >= 104 or (version).major > 0 {
            job spawn {
                ^console history history end $'--exit=($env.LAST_EXIT_CODE)' -- $env.CONSOLE_SHELL_HISTORY_HISTORY_ID | complete
            } | ignore
        } else {
            do { console history history end $'--exit=($last_exit)' -- $env.CONSOLE_SHELL_HISTORY_HISTORY_ID } | complete
        }

    }
    hide-env -i CONSOLE_SHELL_HISTORY_HISTORY_ID
}

def _shell_history_search_cmd [...flags: string] {
    if (version).minor >= 106 or (version).major > 0 {
        [
            $CONSOLE_SHELL_HISTORY_KEYBINDING_TOKEN,
            ([
                `with-env { CONSOLE_SHELL_HISTORY_LOG: error, CONSOLE_SHELL_HISTORY_QUERY: (commandline), CONSOLE_SHELL_HISTORY_SHELL: nu } {`,
                    ([
                        'let output = (run-external console history search',
                        ($flags | append [--interactive] | each {|e| $'"($e)"'}),
                        'e>| str trim)',
                    ] | flatten | str join ' '),
                    'if ($output | str starts-with "__shell_history_accept__:") {',
                    'commandline edit --accept ($output | str replace "__shell_history_accept__:" "")',
                    '} else {',
                    'commandline edit $output',
                    '}',
                `}`,
            ] | flatten | str join "\n"),
        ]
    } else {
        [
            $CONSOLE_SHELL_HISTORY_KEYBINDING_TOKEN,
            ([
                `with-env { CONSOLE_SHELL_HISTORY_LOG: error, CONSOLE_SHELL_HISTORY_QUERY: (commandline) } {`,
                    'commandline edit',
                    '(run-external console history search',
                        ($flags | append [--interactive] | each {|e| $'"($e)"'}),
                    ' e>| str trim)',
                `}`,
            ] | flatten | str join ' '),
        ]
    } | str join "\n"
}

$env.config = ($env | default {} config).config
$env.config = ($env.config | default {} hooks)
$env.config = (
    $env.config | upsert hooks (
        $env.config.hooks
        | upsert pre_execution (
            $env.config.hooks | get pre_execution? | default [] | append $_shell_history_pre_execution)
        | upsert pre_prompt (
            $env.config.hooks | get pre_prompt? | default [] | append $_shell_history_pre_prompt)
    )
)

$env.config = ($env.config | default [] keybindings)

$env.config = ($env.config | upsert keybindings (
  $env.config.keybindings | append {
    name: shell_history
    modifier: control
    keycode: char_r
    mode: [emacs, vi_normal, vi_insert]
    event: {
      send: executehostcommand
      cmd: (_shell_history_search_cmd)
    }
  }
))

$env.config = ($env.config | upsert keybindings (
  $env.config.keybindings | append {
    name: shell_history_up
    modifier: none
    keycode: up
    mode: [emacs, vi_normal, vi_insert]
    event: {
      until: [
        { send: menuup }
        {
          send: executehostcommand
          cmd: (_shell_history_search_cmd '--shell-up-key-binding')
        }
      ]
    }
  }
))

# Start the local history server and register, once per shell.
if (version).minor >= 104 or (version).major > 0 {
    job spawn { ^console history ensure | complete } | ignore
}

# profiles: per-shell identity switching.
#
# A child process cannot change its parent shell, and Nushell has no `eval`,
# so `profiles env` prints the switch as JSON (`profiles env --json`) and this
# hook applies it: set the variables, unset the old ones, run the per-profile
# `envFrom` commands. The same code is `profiles shell-init nu`; keep the two
# in step when editing.

# Apply one plan from `profiles env --json`.
#
# Every unset happens in this one scope on purpose: a hide-env inside a nested
# call does not survive the next hide-env in the caller, so clearing the last
# switch's envFrom keys and the plan's unset list cannot be two functions.
def --env profiles-apply [plan: record] {
    # Undo what the previous switch's envFrom commands exported.
    if ($env.PROFILES_ENVFROM_KEYS? | is-not-empty) {
        for key in ($env.PROFILES_ENVFROM_KEYS | split row ' ' | where {|k| $k != '' }) {
            hide-env -i $key
        }
        hide-env -i PROFILES_ENVFROM_KEYS
    }

    for key in ($plan.unset | default []) {
        hide-env -i $key
    }

    mut envfrom = ''
    for entry in ($plan.set | default []) {
        # PROFILES_PROFILE is last in the plan: the envFrom commands run
        # before the profile is marked on.
        if $entry.key == 'PROFILES_PROFILE' {
            for command in ($plan.env_from | default []) {
                let run = (do -i { ^$nu.current-exe -c $command.command } | complete)
                for line in ($run.stdout | lines) {
                    let text = ($line | str trim)
                    if $text == '' or ($text | str starts-with '#') { continue }
                    let pair = ($text | split row '=')
                    if ($pair | length) < 2 { continue }
                    let key = ($pair | first)
                    if not ($key =~ '^[A-Za-z_][A-Za-z0-9_]*$') { continue }
                    load-env { ($key): ($pair | skip 1 | str join "=") }
                    $envfrom = $envfrom + ' ' + $key
                }
            }
            if $envfrom != '' {
                let had = ($env.PROFILES_ENVFROM_KEYS? | default '')
                $env.PROFILES_ENVFROM_KEYS = ($had + $envfrom)
            }
        }

        if $entry.eval {
            let run = (do -i { ^$nu.current-exe -c $entry.value } | complete)
            load-env { ($entry.key): ($run.stdout | str trim) }
        } else {
            load-env { ($entry.key): $entry.value }
        }
    }

    # Guarded so re-applying a profile cannot grow PATH without bound.
    for dir in ($plan.path_prepend | default []) {
        if $dir not-in ($env.PATH? | default []) {
            $env.PATH = ($dir | prepend ($env.PATH? | default []))
        }
    }

    if $plan.colour? != null {
        if 'TMUX' in $env {
            if $plan.colour == 'reset' {
                ^tmux select-pane -P 'bg=default' | ignore
            } else {
                ^tmux select-pane -P $'bg=($plan.colour)' | ignore
            }
        } else if $plan.colour == 'reset' {
            print -n $"\e]111\a"
        } else {
            print -n $"\e]11;($plan.colour)\a"
        }
    }
}

# Follow the nearest .profiles file at or above the current directory.
# `profiles env --here` prints nothing unless the file in effect changed, so a
# profile chosen by hand inside a tree stays on until the shell leaves it.
def --env profiles-here [] {
    let run = (^profiles env --here --quiet --json | complete)
    if $run.exit_code == 0 and ($run.stdout | str trim) != '' {
        profiles-apply ($run.stdout | from json)
    }
}

def "nu-complete profiles" [] {
    ^profiles profile list --plain | lines
}

# Switch this shell to a profile. With no argument, pick one with fzf.
def --env profile [name?: string@"nu-complete profiles"] {
    mut target = $name
    if ($target | is-empty) {
        if (which fzf | is-empty) {
            print --stderr 'profile: give a name, or install fzf for the picker'
            ^profiles profile list
            return
        }
        let picked = (^profiles profile list --plain
            | fzf --prompt 'profile > ' --height 40% --reverse
            | complete)
        if $picked.exit_code != 0 { return }
        $target = ($picked.stdout | str trim)
    }
    if ($target | is-empty) { return }

    # Capture first, apply second: a failed `profiles env` prints nothing, so a
    # broken config can never half-apply a profile to a live shell.
    let run = (^profiles env $target --json | complete)
    if ($run.stderr | is-not-empty) { print --stderr $run.stderr }
    if $run.exit_code != 0 { return }
    profiles-apply ($run.stdout | from json)
    ^profiles profile current --summary
}

if (which profiles | is-not-empty) {
    # Baseline for every new shell. Quiet and failure-tolerant: if profiles is
    # mid-upgrade or unconfigured, the shell must still open normally.
    if 'PROFILES_PROFILE' not-in $env {
        let run = (^profiles env --quiet --json | complete)
        if $run.exit_code == 0 and ($run.stdout | str trim) != '' {
            profiles-apply ($run.stdout | from json)
        }
    }

    $env.config = ($env.config | default {} hooks)
    $env.config.hooks = ($env.config.hooks | default {} env_change)
    $env.config.hooks.env_change = ($env.config.hooks.env_change | default {});
    $env.config.hooks.env_change = ($env.config.hooks.env_change | default [] PWD)
    $env.config.hooks.env_change.PWD = (
        $env.config.hooks.env_change.PWD | append {|| profiles-here }
    )

    # A terminal opened inside a tree wears its profile from the start.
    profiles-here
}
