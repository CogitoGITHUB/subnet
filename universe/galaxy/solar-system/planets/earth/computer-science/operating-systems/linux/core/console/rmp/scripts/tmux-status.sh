#!/usr/bin/env bash
# Invoked by tmux's asynchronous #() job. No shell evaluation of user options.
set -u

socket=${1:?Expected tmux socket path}
rmp_binary=$(tmux -S "$socket" show-options -gqv @rmp-bin 2>/dev/null)
max_width=$(tmux -S "$socket" show-options -gqv @rmp-max-width 2>/dev/null)
show_artist=$(tmux -S "$socket" show-options -gqv @rmp-show-artist 2>/dev/null)

if [[ -z $rmp_binary ]]; then
    rmp_binary=$(command -v rmp 2>/dev/null || true)
    if [[ -z $rmp_binary && -x $HOME/.cargo/bin/rmp ]]; then
        rmp_binary=$HOME/.cargo/bin/rmp
    fi
fi

if [[ -z $rmp_binary ]]; then
    printf '\n'
    exit 0
fi
if [[ ! $max_width =~ ^[0-9]{1,3}$ ]] || (( 10#$max_width < 20 || 10#$max_width > 200 )); then
    max_width=50
else
    max_width=$((10#$max_width))
fi

args=(tmux status --max-width "$max_width")
if [[ $show_artist == on ]]; then
    args+=(--show-artist)
fi
"$rmp_binary" "${args[@]}" 2>/dev/null || printf '\n'
