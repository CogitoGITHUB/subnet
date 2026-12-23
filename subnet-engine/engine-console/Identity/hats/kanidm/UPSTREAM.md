# Upstream

- source: <https://github.com/kanidm/kanidm>
- version: 1.13.0-dev (the workspace version in Cargo.toml)
- licence: MPL-2.0 (upstream LICENSE.md kept)
- rebrand: the surface only - `profiles-identityd` is the server,
  `profiles-identity` the client, and the `console` build profile
  (libs/profiles/console.toml) keeps config, data and certificates under
  `~/.config/profiles/identity`.

The tree in this directory is upstream kanidm, kept whole so upstream updates
stay possible. Crate names, internal identifiers and the upstream book are
kanidm's own. Build it with `KANIDM_BUILD_PROFILE=console`.
