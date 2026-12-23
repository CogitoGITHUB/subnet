# AGENTS.md — vendored Android clones

This directory holds open-source Android projects cloned from upstream so
their source is kept here and can be modified freely in place. It is the
Android counterpart of `../UPSTREAM.md` (console clones); this file is the
canonical record for the projects below.

## Hard rules (learned the hard way)

1. **Clone without history, always.** Use shallow clones only:

   ```sh
   git clone --depth 1 <upstream-url> <directory>
   ```

   Never a plain/full `git clone`: it downloads the entire upstream
   history (wmkeyboard's history alone was ~956 MB / ~1 GB on disk for a
   899 MB source tree). Do not repeat that mistake.

2. **Delete the clone's `.git`, always.** These clones are vendored into
   the `subnet` repo, not nested repositories, and the owner re-clones
   shallow whenever an update is wanted — so the inner `.git` has no
   reason to exist. Delete it outright (`rm -rf <directory>/.git`); do
   not move it aside, back it up, or strip-and-keep it elsewhere. If a
   `.git` directory is present in the tree, `git add` in `subnet` stages
   a gitlink instead of the source — that is wrong, and a stray inner
   repo left lying around will interfere with the owner's own repo.

3. **Record the version in `UPSTREAM.md`, every time.** Before deleting
   `.git`, capture `git rev-parse HEAD`. Add or update exactly one row in
   `UPSTREAM.md` in this directory:

   ```md
   | <directory> | <upstream-url> | <short-commit> |
   ```

   `UPSTREAM.md` is how the owner knows which upstream version was
   cloned. A clone without its `UPSTREAM.md` row is not done.

4. **Check size before cloning and before pushing.** For a new upstream,
   check its repo size first (e.g. GitHub API `size` field) and say so
   before a long download. After deleting `.git`, confirm no single
   file is over GitHub's 100 MB push limit (`find <dir> -size +90M`).

## Adding a project

1. `git clone --depth 1 <upstream-url> <directory>` (rule 1), then
   `git rev-parse HEAD` in the clone.
2. Delete `<directory>/.git` outright (rule 2). No backups of it.
3. Add the `UPSTREAM.md` row with that commit (rule 3).
4. Commit in the `subnet` repo staging **only** `<directory>/` and
   `UPSTREAM.md` (and this file when it changes) — never unrelated dirty
   files. Push when the owner asks.

## Updating a project

Re-clone shallow at the new upstream version (or fetch that one commit
depth-1 into a fresh tree), replace the old tree, delete `.git`, and
update the project's `UPSTREAM.md` commit in the same commit. Never
`git pull` inside a vendored clone — there is no `.git` to pull into.

## Current projects

See `UPSTREAM.md` beside this file for the directory → upstream →
commit table. Do not duplicate that table here; `UPSTREAM.md` is the
single record.
