# AGENTS instructions

This tree is the identity server of the profiles package: upstream kanidm
(MPL-2.0), vendored under `console/Identity/hats/kanidm` and built with
`KANIDM_BUILD_PROFILE=console`.

- Keep kanidm's internal identifiers (crate names, module names, the upstream
  book) as they are. Only the surface is rebranded: the server binary
  `profiles-identityd`, the client `profiles-identity`, help and prompt text,
  and the paths in `libs/profiles/console.toml` (`~/.config/profiles/identity`).
- Upstream attribution stays: `LICENSE.md`, `CONTRIBUTORS.md` and the book are
  kanidm's. See `README.md` and `UPSTREAM.md`.
- What the console expects of this server is owned by `console/server`
  (console-server, `../../../server`) and by the profiles CLI (`../cli`).
