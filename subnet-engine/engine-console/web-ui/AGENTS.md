# web-interface

The wasm bridge (`lib.rs` at the package root), the page (`index.html`, `loader.js`,
`terminal.js`) and the canary that proves the bridge without a browser.
console-server serves this folder at http://127.0.0.1:8080.

## Read the website without a browser

Chrome for Testing, in the Playwright cache (puppeteer-core is also
installed globally for node - see "Reading the page with puppeteer-core" at
the end of this file, which is the reliable way to read the page):

```
CH=/root/.cache/ms-playwright/chromium-1259/chrome-linux-arm64/chrome
```

What works with it (Chrome 160):

- `"$CH" --headless --no-sandbox --disable-gpu --screenshot=/tmp/opencode/site.png --window-size=420,900 URL`
  writes a PNG you can look at. The screenshot is taken at the load event.
- `"$CH" --headless --no-sandbox --disable-gpu --dump-dom URL` prints the DOM,
  also at the load event - too early for this page, whose startup is async
  (`await readTheme(); await load(); fitView(); paint();`).
- `--headless=new`, `--virtual-time-budget` produce nothing in this build.
- The DevTools Protocol works: start chrome with
  `--remote-debugging-port=9223 --user-data-dir=/tmp/opencode/cp2 about:blank`,
  then `curl http://127.0.0.1:9223/json/version`. Use it to evaluate the page
  after a delay and to collect exceptions; `/tmp/opencode/cdp.mjs` is a CDP
  client that hung silently and still needs debugging.

Because the dump is early, the page reports its own state where a dump can
see it: `loader.js` writes failures as a red `err-box` div and the drawing
counts into `document.title`.

## The server

- `console-server serve` listens on 8080 (`CONSOLE_SERVER_PORT` overrides).
- Its state is `~/.local/state/console`: `root`, `runfile-root`,
  `web-interface-dir`, `server.sock`, `server.log` (no request logging).
- It serves the index of the last loaded folder: talk to it over the socket,
  one line in and one line out, holding the connection open:
  `(printf 'load /path/to/folder\n'; sleep 20) | socat - UNIX-CONNECT:~/.local/state/console/server.sock`
- `/index.db` is 404 until a folder is loaded.

## Build and test

- `cargo build --release --target wasm32-unknown-unknown` (the global cargo
  config keeps mold off wasm32; without that rustflags section the link
  fails with `invalid linker name in argument '-fuse-ld=mold'`).
- `node canary.mjs [bridge.wasm] [index.db]` - defaults to the release build
  and `canary/index.db`. Its first assertion is that the index has exactly
  one block, so it fails on any real index even when the bridge is fine;
  `load_index` returns the block count (-1 bad UTF-8, -2 a decode error).

## Reading the page with puppeteer-core (the way that works)

One-shot chrome flags (`--dump-dom`, `--screenshot`) dump at the load event,
before the page's async startup finishes, and `--headless=new` or
`--virtual-time-budget` produce nothing with this build. A real page handle
can wait, click and read the live DOM:

- puppeteer-core is installed globally for mise's node. In a
  `node script.mjs`, get it with
  `import { createRequire } from "node:module"; const require = createRequire("/root/.local/share/mise/installs/node/lts/lib/node_modules/"); const puppeteer = require("puppeteer-core");`
- Launch with `executablePath: "/root/.cache/ms-playwright/chromium_headless_shell-1259/chrome-headless-shell-linux-arm64/chrome-headless-shell"`, `headless: "shell"`, `args: ["--no-sandbox", "--disable-gpu"]`.
- `node web-read.mjs [url] [wait-ms]` in this folder does it: it prints
  console lines, page errors and failed requests, then
  `STATE {title, divs, canvas, err, bodyBg}` and writes `live.png`.
- The page reports itself: after each draw `document.title` holds
  `f <frames> c <cards> kids <layer children> z <zoom> <ox>,<oy>`, and the
  `err-box` div (top left, red) holds any exception.

Use it before claiming a page works: screenshot and STATE are the proof.
