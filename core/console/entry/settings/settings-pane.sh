#!/usr/bin/env bash
# The settings pane: the Settings tab of the Rust console-settings tool.
R=$(cat "$HOME/.local/state/console/root" 2>/dev/null)
[ -n "$R" ] && cd "$R"
exec console-settings settings
