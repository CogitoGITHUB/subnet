# Agent guide

rmp is a local music player: a persistent playback server with detachable
terminal clients (virtual terminal + Winamp). Music must keep playing when a TUI
exits or a tmux client detaches.

- One Rust crate, edition 2024, Rust 1.90 or newer; use `Cargo.lock`. TUI:
  ratatui + crossterm; audio: rodio; transport: Unix sockets, plus opt-in plain
  HTTP listeners for the cast and the app API; persistence: bundled SQLite. The
  `ios/` is a
  SwiftUI iPhone client of the HTTP API (iOS 18, Swift 6, XcodeGen); its Xcode
  project is generated, never committed. It plays saved video from the
  server's Matroska sidecar with its own demuxer and the phone's hardware
  decoders; playback does not transcode. Excerpt imports may encode video for
  accurate timing (see `docs/imports.md`).
- macOS is the supported platform for playback. Linux builds are headless servers
  only: no device playback, relay, media keys, or radio; AAC decodes in software
  there. CI covers both, and the Linux build is tested on Ubuntu 24.04 (aarch64).
  Keep platform code behind `cfg(target_os = "macos")`; do not claim more Linux
  support than is tested.
- Product UI and repository documentation are English. Match the user's language
  in conversation.

## Where the rules live

This file holds only cross-cutting rules for agents. Behavior specifications live in:

| Topic | Document |
| --- | --- |
| Install, first listen, keys, command table, feature overview | `README.md` |
| Loudness normalization, live radio, macOS media keys, terminal graphics, tmux status bar, Library archives, storage and troubleshooting | `docs/normalization.md`, `docs/radio.md`, `docs/media-keys.md`, `docs/terminal-graphics.md`, `docs/tmux-status.md`, `docs/archives.md`, `docs/troubleshooting.md` |
| Headless servers, casts, HTTP API, relays | `docs/remote.md` |
| CLI examples and JSON shapes for scripts and agents | `docs/agents.md` |
| Development checks, optional live checks | `docs/development.md` |
| Wire protocol, CLI/agent contracts, queue edits, receipts, scans, reservations, radio, migrations | `docs/protocol.md` |
| TUI layout and interaction, spectrum, imports and radio UI | `DESIGN.md`, `PRODUCT.md` |
| Optional yt-dlp imports, video file imports, and LLM metadata | `docs/imports.md`, `docs/llm.md` |

Read the relevant document before changing behavior and update it in the same
change. When prose disagrees with the code, check the code and correct the prose.
Put new feature details in those documents, not here.

## Code map

| Area | Location |
| --- | --- |
| Shared model, protocol version | `src/model.rs` |
| Playback state machine, batch queue edits | `src/engine.rs`, `src/queue_edit.rs` |
| Server, transport, HTTP API for apps | `src/daemon.rs`, `src/daemon/`, `src/daemon/api.rs`, `src/client.rs`, `src/wire.rs` |
| Decoding, output, radio | `src/audio.rs`, `src/audio/` |
| Ogg Opus cast for headless servers and remote listeners | `src/cast.rs`, `src/cast/` |
| Relay mode: forward commands to a remote server, play its cast locally | `src/relay.rs` |
| Spectrum analysis and drawing | `src/spectrum.rs`, `src/spectrum_view.rs`, `src/spectrum_view/` |
| Media keys, Now Playing, app bundle | `src/media_controls.rs`, `src/media_controls/`, `build.rs` |
| Library, persistence, radio registrations | `src/library.rs`, `src/store.rs`, `src/store/`, `src/streams.rs` |
| Imports and LLM metadata | `src/imports.rs`, `src/source.rs`, `src/youtube.rs`, `src/local.rs`, `src/subprocess.rs`, `src/import_config.rs`, `src/metadata.rs`, `src/covers.rs`, `src/llm.rs`, `src/llm/`, `src/prompts/` |
| CLI and TUI | `src/cli.rs`, `src/main.rs`, `src/tui.rs`, `src/tui/` |
| Artwork, console style colors, client settings | `src/artwork.rs`, `src/cover.rs`, `src/theme.rs`, `src/settings.rs` |
| tmux status | `src/tmux.rs`, `rmp.tmux`, `scripts/tmux-status.sh` |
| iPhone client of the HTTP API | `ios/` (`ios/README.md`) |
| Android client of the HTTP API | `android/` (`android/README.md`) |
| Paths and instance isolation | `src/platform.rs` |
| Icons, screenshots, live checks | `scripts/` |

## Checks

Run these for Rust changes, with targeted tests first when investigating a bug:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

CI (`.github/workflows/ci.yml`) runs the same commands. Add `--offline` when
dependencies are cached. Never update the lockfile to work around a build failure.
Documentation-only changes need no Rust rebuild.

For `scripts/` or the tmux plugin, also run
`python3 -m unittest discover -s scripts -p 'test_*.py'`. Plugin tests skip
without tmux; report skips as skips, not as live validation.

- Engine tests use a fake `PlaybackBackend` and a seeded RNG. Use fake clocks for
  timers and transaction-failure injection for queue edits.
- `tests/media.rs` holds a synthesized AAC fixture with an extended-size MP4
  `mdat` atom; preserve that regression. If a sandbox blocks AudioToolbox or
  CoreAudio, rerun outside it instead of reporting a decoder or player failure.
- Tests needing personal media, an audio device, or a desktop session are ignored
  by default (`docs/development.md`). The default suite proves neither audible
  playback nor terminal graphics.
- `tests/metadata_llm.rs` (`RMP_TEST_LLM_HOME` pointing at a directory with
  `llm.json`, run with `--ignored`) makes ten real model requests and consumes
  quota. Run it only when asked; fake-provider tests do not measure extraction quality.

For `ios/` changes, generate the project and run the unit tests on a simulator
(CI does not build the app):

```sh
xcodegen generate --spec ios/project.yml
xcodebuild -project ios/Rmp.xcodeproj -scheme Rmp \
  -destination 'platform=iOS Simulator,name=iPhone 17 Pro,OS=27.0' \
  -derivedDataPath ios/DerivedData CODE_SIGNING_ALLOWED=NO test
```

The UI test is skipped without `TEST_RUNNER_RMP_UITEST_SERVER`; report that as
a skip. Point it only at an isolated server (`ios/README.md`). The VP9 and
software AV1 tests are skipped until `ios/scripts/build-libvpx.sh` and
`ios/scripts/build-dav1d.sh` have built libvpx and dav1d into the ignored
`ios/Vendor/`; report that as a skip too, and never commit anything from
`ios/Vendor/`. Signing stays in
the untracked `ios/Local.xcconfig`; never commit a team ID. A protocol version
bump also changes `RmpClient.protocolVersion` and the app's fixtures.

For `android/` changes, build the pinned ALAC decoder with
`android/scripts/build-decoder.sh`, then run `./gradlew testDebugUnitTest
lintDebug assembleDebug` from `android/`. Run `connectedDebugAndroidTest` on an
isolated emulator. The device tests own a synthetic server and stay muted; use
`adb -s SERIAL` to avoid touching another device. Native outputs and downloads
stay in ignored `android/Vendor/`. A protocol bump must also update
`RmpClient.PROTOCOL_VERSION` and Android fixtures. See `android/README.md` for
SDK prerequisites and verification limits.

## Protect the active listening session

A listening session may be active on this machine while you work.

- Validate new builds with `target/release/rmp` explicitly; a `rmp` on PATH or
  a running daemon may be older. Inspect `status --json` and `doctor --json`
  before drawing conclusions.
- Never seek, clear, replace, stop, or restart the user's playback or server for a
  test unless that is the task, and never restart it just to upgrade.
- Mutating tests use a unique, short, absolute `RMP_HOME` (socket path under
  104 bytes), shared by every client of that instance, and stay muted:

  ```sh
  rmp_test_home=$(mktemp -d /tmp/rmp-agent.XXXXXX)
  RMP_HOME="$rmp_test_home" target/release/rmp server start
  RMP_HOME="$rmp_test_home" target/release/rmp volume 0
  # Run test commands with the same RMP_HOME.
  RMP_HOME="$rmp_test_home" target/release/rmp server stop
  ```

- Harnesses set `RMP_MEDIA_KEYS=0`, stop their own servers, and remove temporary
  files in cleanup handlers, including on failure. Scope tmux to a private socket;
  never run an unqualified `tmux kill-server`.
- Never use the user's authenticated browser profile or a real LLM provider in
  tests unless asked.
- Snapshot a live `state.db` with SQLite's backup API from a read-only
  connection; copying the file alone can omit WAL contents.
- Default paths: data in `~/Library/Application Support/rmp/` (`state.db`,
  `ui.json`, `server.log`, `macos/<generation>/rmp.app`), covers in
  `~/Library/Caches/rmp/covers/`, socket at `/tmp/rmp-<uid>/control.sock`.
- Local test music outside the repository may be used but never modified. Never
  commit music, databases, caches, logs, or standalone album art. Some tracks
  genuinely have no cover; inspect metadata and sidecar files before diagnosing a
  graphics failure.

## Invariants that are easy to break

The documents above hold the full contracts; these are the most common regressions.

- The server owns state and SQLite writes. Read-only queries (`status`, `now`,
  paginated `queue list`, search, lookups, scan and sleep status), and dry runs
  never start a server or write state. Keep JSON shapes and exit codes stable.
- A timed-out or disconnected mutation has an unknown outcome. Inspect state
  before retrying `next`, queue additions, or another non-idempotent command.
- Queue entry IDs are not library track IDs, and direct `--no-queue` IDs are
  neither. Never silently deduplicate a queue. Shuffle changes playback order, not
  visible order. Repeat-one applies only to natural endings.
- The protocol version is 15 and the database version is 9. A schema change needs
  a transactional, ID-preserving migration, a version bump, and a `docs/protocol.md`
  update.
- Casts (headless servers, and device servers started with `--cast`) carry
  audio with file loudness correction applied once; volume is a listener setting.
  Every load, seek, and resume
  begins a new logical Ogg stream, a pause fills the open stream with silence,
  and only a stop ends it. The device tap only copies samples into a lock-free
  queue; encoding runs on its own thread, and no cast path waits on sockets. A
  listener that falls behind loses pages, the server loses nothing. The HTTP
  cast exists only with `--cast-http`, speaks plain HTTP on the given address
  with a token path, and never terminates TLS; tokens live in `cast.json`.
- Decoding, format conversion, file I/O, allocation, locks, logging, FFT, and
  socket I/O stay out of the audio output callback and the spectrum tap. PCM
  decode-ahead stays bounded; underflow silence never advances position or ends a
  track. Output loss enters recovery that keeps track, position, volume, pause,
  queue, and shuffle; it is never a reason to skip a track.
- On macOS, AAC decodes only through AudioToolbox, chosen by the actual codec
  rather than the extension (ALAC stays on Symphonia). Add no AAC software
  fallback; `symphonia-codec-aac` and the no-device `rodio` build belong to the
  `cfg(not(target_os = "macos"))` dependency section only.
- AppKit and AVPlayer objects stay on the main run loop; server commands and media
  callbacks never wait on them or on the network. Do not add a global keyboard
  hook. The media-server app bundle is ad-hoc signed with an identifier equal to
  `CFBundleIdentifier`; never require a personal certificate or Apple developer account.
- Optional tools are detected at runtime, never installed or bundled. Without
  yt-dlp, no import controls, hints, help, or doctor messages appear. Video file
  imports need only FFmpeg and FFprobe; without them their CLI help is hidden,
  and the original file is never written. Child
  processes run off the playback and input loops and are cancelled by process
  group. The LLM defaults to `none`; credentials live in Keychain or an environment
  variable name, never plaintext config; connection tests send only a generic
  request, never library data.
- Radio persists user-registered URLs only; playback never replaces them with
  resolved redirect targets or refreshed tokens.
- The HTTP API exists only with `--api`. It serves catalog files by track ID
  only, refuses commands that name server paths, and never terminates TLS or
  authenticates; the private network in front of it does.
- Terminal input, server events, and artwork completions stay immediately
  actionable: no polling gate, and artwork decodes off the input loop. Text fields
  show the real terminal cursor at the caret so IME composition (for example CJK
  input) works.

## Terminal and UI verification

- The reference terminal is Ghostty inside tmux. Graphics fixes need real pixels
  there; `tmux capture-pane` and ratatui buffer tests prove only text and layout.
  Discover panes, sizes, and client capabilities instead of hardcoding them.
- Rows of `+` or `SIXEL IMAGE` are tmux placeholders, not a rendered cover.
  Ghostty + tmux uses Kitty; passthrough changes stay pane-local and are restored
  on detach or detection failure.
- After graphics or input changes, exercise track changes, rapid navigation,
  missing art, overlays, resizing, detach, and the `DESIGN.md` layout breakpoints
  (minimum 40×12).
- The tmux plugin only substitutes `#{rmp}`. Never impose colors, clocks, keys,
  refresh intervals, or width, and never interpolate metadata as shell code.


## Git and delivery

- Commits in logical units are authorized. Review the diff, stage only task
  changes, and preserve unrelated work. Do not push unless explicitly requested,
  and never ask “Should I push?”
- Use English Conventional Commits: a concise title, exactly one blank line, then
  mandatory bullets. No blank lines between bullets, no extra leading or trailing
  blank lines, and no AI attribution metadata.

  ```text
  fix(playback): shuffle newly queued tracks

  - Mix additions into the remaining unplayed pool
  - Cover natural endings and manual advancement with regression tests
  ```

- Run `git commit -m "title" -m "body"` with literal newlines, or
  `git commit -F <message-file>`. Never use ANSI-C `$'...'` quoting or wrap the
  commit in `sh -c` / `zsh -lc`.
- Report what changed, the checks run and their limits, and the commit. TUI-only
  changes take effect on reattach; engine, audio, and server changes need the
  running daemon restarted (`rmp server stop`, not `rmp stop`), because
  rebuilding never replaces a running process. Do not claim live playback or
  visual verification from unit tests alone.
- A release version lives in `Cargo.toml`; `Cargo.lock` follows on the next build.
