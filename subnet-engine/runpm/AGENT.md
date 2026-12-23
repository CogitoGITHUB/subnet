# CyberDeck agent rules

Applies to any session working in `CyberDeck/`. These exist because each
one was learned by getting it wrong first.

## Use the built-in file tools. Never edit files with shell scripts.

| to do this | use this | never this |
|------------|----------|------------|
| look at a file | `read` (gives line numbers) | `cat`, `sed -n` |
| change a file | `edit` (exact match, fails if 0 or >1) | python/sed/heredoc |
| create a file | `write` | shell redirection |
| check it parses | `rustfmt --check <file>` | a one-off brace one-liner |

The built-in `edit` tool refuses to run when the old text is missing or
ambiguous. That refusal is the whole point: it makes silent corruption
impossible. Every mangled file in this project came from bypassing it
with a python heredoc — `[root]` became `(root)`, a closing paren was
dropped twice, a shebang and `#lang` got reordered. None of those could
have happened through `edit`.

## How to move fast (this is what worked, 2026-10-10)

1. **Read the source before theorising.** Every guess about a Racket API
   cost a 40-second test run to disprove. Reading
   `collects/racket/system.rkt` gave the `subprocess` signature in one
   second.
2. **Use the built-in `read` and `edit`.** `read` shows line numbers and
   `edit` fails loudly on a bad match. Never `python3 <<EOF`, `sed -i`,
   or heredocs for file changes.
3. **Reproduce in `/tmp` before touching the repo.** A standalone replica
   of one test's choreography runs in ~2s instead of 40s, so the loop
   stops costing minutes.
4. **Let the error name the mistake.** Racket's contract errors were
   exact every time. Read the whole error: `expected: at least 4,
   given: 3` is what revealed that `subprocess` takes three stream
   redirections before the exe.
5. **Instrument the child, not the parent.** Markers written to a
   captured stderr file show exactly how far a spawned process got,
   instead of inferring it.
6. **Kill orphans first.** One stale process holding a lock makes every
   later run hang, and the symptom looks like a fresh bug each time.
   Check with `ps -eo args | grep <fixture-prefix>` before starting.

## What cost the most time, so it is not repeated

- Guessing at an API instead of reading its definition.
- Editing through a shell script, which silently corrupted three files.
- Chasing a hang whose real cause was 16 leftover processes holding a
  lock, while the code under test was fine.
- Assuming `jobs.rkt` had a handshake bug when the handshake was correct
  and a stale lock holder was the actual blocker.

## No fast/slow tiers

Everything is checked, always, in ONE process tree. A file that hangs or
fails is an ERROR to isolate and fix, never a reason to give it a
separate tier.

## Scripts exist to RUN things, not to change text.

## Commit and push constantly

Never leave work uncommitted. After every change:

1. `rustfmt --check <the file>` (and `cargo check` when it is in a crate)
2. `git add` the explicit paths, `git commit`
3. `git push`

**Never** use `git checkout -- <file>` to undo an edit. It discards
every uncommitted change in that file, not just the one you meant to
revert; it destroyed a green working tree twice. `git stash` puts work
aside without destroying it. If a file is broken, save it with
`git diff HEAD -- <file> > docs/patches/<name>.patch` and then restore
the committed version.

## Use the scripts that exist. Do not improvise equivalents.

| need | command |
|------|---------|
| compile the PM crate | `cargo check` in `package-manager/` |

**Never** write a python heredoc to patch a `.rs`, and never re-derive a
syntax check by hand. `rustfmt --check` is the syntax check. If it does
not cover the case you need, fix or extend it, then use it.

## When a script cannot do the job, build it, then use it

If a task needs the same mechanics three times, that is a missing script,
not a repeated command. Add it under `tools/`, make it take arguments
rather than hard-coded paths, and run it from then on.

## Ground rules

- **No timers.** No `timeout`, `sleep`, polling loop, or foreground wait,
  in the project **or in shell commands**. Long runs are launched as the
  tracked background command itself — no `nohup ... &`, which detaches
  the run from its task and loses the exit code. Wait on process exit.
- **Synthetic fixtures only** in tests (T-10). Real package names and pins
  appear only in docs, pasted from real output.
- **One commit per unit, explicit paths.** Save uncommitted work to
  `docs/patches/` before any `git checkout`; a checkout once destroyed a
  green working tree.
- **Never claim "verified" without pasting the output.**
- Racket is 9.3 CS **minimal**. `racket/glob`, `racket/environment` and
  `directory-list-recursively` do not exist. `json` IS bundled.
  `read-line-evt` modes are exactly
  `'(linefeed return return-linefeed any any-one)` — `'line` does not
  exist. The parameter is `exit-handler`, not `current-exit-handler`.
  See `docs/RACKET-TOOLING.org`.

## Before editing any `.rs`

1. `rustfmt --check <the file>` — clean before the edit.
2. Make the edit.
3. `rustfmt --check <the file>` — clean after the edit, with a
   `file:line` if not.
4. Run `cargo check` in `package-manager/`; unit tests live beside the
   code (in `ai-draft`, `ai-github`, `pkgs`) and run with `cargo test`.

## The `ai` commands

`package-manager/src/ai/` holds `runpm ai`: `ai-github` parses and clones a
GitHub link, `ai-draft` detects the build system and drafts a `.run`
manifest, `ai-apply` applies it through the engine in a child
`apply ... --confirm` and proves the delivered binaries run, `ai-backend`
is the AI seam (one `opencode run` per prompt, `RUNPM_AI_MODEL`
overrides the model), and `ai-command` is the two jobs.

- The draft goes into `runpm/manifests/subnet-ecosystem/NAME.run`; never
  overwrite a manifest that belongs to another origin.
- The last apply log is `~/.local/share/state/ai/last-apply.log`, which
  `runpm ai diagnose` reads.
- The AI is optional: when `opencode` is missing the command fails
  honestly with the log instead of pretending.

## Startup cost, measured

Process startup on this phone is slow and varies with the filesystem
under proot, not compute. Every separate process pays it. Prefer one
process doing many things over many processes doing one thing.

## Current state

`package-manager/src/queue/jobs.rkt` is red and the handshake is NOT the bug. Established
with output: the O_RDWR open, `'linefeed` mode and `read-line-evt` are
correct; `subprocess-wait` returns immediately in this Racket even while
the child runs, so a reaper thread plus semaphore cannot be trusted to
signal death. The design that removes the dependency is to CLOSE the
parent's own write end of the fifo right after opening it, so the holder
is the only writer and its death shows up as EOF on the read end. A
holder that writes `"up"` and then blocks on a fifo is the real shape;
there are no timers in it. Verify this in a `/tmp` replica first.

## The standing rule: names, structure, register first

Four rules bind before the first line of a component is written, and they
apply to every change, not only to new areas:

1. **The name says what the thing is or does.** No vague names, and no
   abbreviations outside `plan/NAMING-REGISTER.org`.
2. **One purpose per file, one topic per directory.** Small specialised
   files, an index per directory, no dumping grounds.
3. **Register first.** Every name and every location is registered in
   `plan/NAMING-REGISTER.org` BEFORE any code uses it. A name that is
   not in the register is a name that does not exist yet.
4. **The one-way law holds for the new component too.** The area order
   is in `plan/ARCHITECTURE.org`; nothing new sits outside it, and
   nothing new requires a higher area.

They exist because each was paid for. The over-loaded files recorded in
`plan/FILE-INVENTORY.org`, the lying identifiers the register lists, and
the 34 unpaid edges the one-way lint prints every run are one habit: a
name or a place picked at the moment of writing instead of before it.
