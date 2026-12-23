# console: how to use it (the only way)

Everything is built and installed through the PM. Never run cargo, raco or a separate build by hand. Never symlink into /usr/local/bin.

## Commands (run from the console root)
- console-entry status: what is installed- console-entry live NAME: fast incremental build, runs from the live build
- console-entry dev NAME: full build through the PM and the server, rolls back on failure
- console-entry update [--dry]: rebuild only what changed (fingerprints)
- console-entry apply: apply the whole manifest
- console-entry serve / stop: start or stop the shared server (shell starts it by itself)
- console-entry devmode on|off|toggle|status: dev mode flag, off builds everything changed
- console-entry devwatch: started by dev mode on, live-builds every installed package whose source changed (log ~/.local/state/console/devwatch.log)
- console-entry screen / edit / editor / state: multiplexer, editor, package manager

## AI commands
- runpm ai https://github.com/owner/repo: clone the repository, draft a .run manifest for what it builds, apply it through the PM, and prove the installed binary runs. A failed apply goes back to the AI backend with its log, at most three attempts.
- runpm ai https://github.com/owner/repo/tree/ref/subdir: the same, from a subdirectory of the repository.
- runpm ai diagnose: read the last failed apply log and ask the AI backend what failed, why, and how to fix it.
- The AI backend is `opencode run "<prompt>"`; RUNPM_AI_MODEL overrides the model. The draft is written to runpm/manifests/subnet-ecosystem/NAME.run and the last log to ~/.local/share/state/ai/last-apply.log.

## Keys (shell screen, visual mode, also inside the multiplexer)
- m: dev mode on or off, off builds everything changed through the PM
- M: build everything changed now
- z: zoxide picker, Z: add this directory to zoxide

## Boxes in the multiplexer
- RUN server box at the top: running, stopped or not installed
- red DEV MODE ACTIVE box next to it while dev mode is on
- the shell screen shows the same boxes right above its own bar when it runs outside the multiplexer

## Never break
- builds write logs to files, never pipe a build to head
- state lives in ~/.local/state/console (dev-mode flag, fingerprints, devmode.log)
- runpm restores a missing ~/.cargo/config.toml with the phone's fast build defaults before it does anything; an existing file is never touched. Builds depend on it.

## Errors
- failed builds in dev mode write the compile text to ~/.local/state/console/dev-errors/NAME.log (a good build deletes it)
- a failed update also includes the last lines of the server build log (~/.local/state/console/dev.log)
- console-entry deverrors: print all of them, console-entry deverrors clear: wipe them
- the multiplexer dev box shows only the error count

## Launch line (when console-entry is not on PATH)
Run the installed shell directly, logging to a file:

~/.local/share/state/prefix/console/current/bin/console > /tmp/console-live.log 2>&1

- console-entry carries the subcommands (status, update, apply, serve, dev, stop, edit, editor, screen, settings, state): run console-entry --help for them.
- The package is console (it includes console-screen), not a crate name.
- Read the result with: tail -c 1200 /tmp/console-live.log
