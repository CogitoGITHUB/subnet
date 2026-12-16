# profiles shell integration for Nushell.
#
# A child process cannot change its parent shell, and Nushell has no `eval`,
# so `profiles env` prints the switch as JSON (`profiles env --json`) and this
# file applies it: set the variables, unset the old ones, run the per-profile
# `envFrom` commands. The same code is baked into the console's default config
# (crates/console-config/default_files/default_config.nu), so a console shell
# needs no setup; keep the two in step when editing.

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
