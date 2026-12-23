// Reads one web page the way a browser does: opens it with the chrome on
// this phone through puppeteer-core, waits, prints every console line, page
// error and failed request, then the page state and a screenshot.
// Usage: node web-read.mjs [url] [wait-ms]
import { createRequire } from "node:module";

const require = createRequire("/root/.local/share/mise/installs/node/lts/lib/node_modules/");
const puppeteer = require("puppeteer-core");

const chrome = "/root/.cache/ms-playwright/chromium_headless_shell-1259/chrome-headless-shell-linux-arm64/chrome-headless-shell";
const url = process.argv[2] || "http://127.0.0.1:8080";
const wait = Number(process.argv[3] || 6000);

const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: "shell",
  args: ["--no-sandbox", "--disable-gpu"],
});
try {
  const page = await browser.newPage();
  await page.setViewport({ width: 420, height: 900 });
  page.on("console", (m) => console.log("CONSOLE", m.type(), m.text()));
  page.on("pageerror", (e) => console.log("PAGEERROR", e.message));
  page.on("error", (e) => console.log("CRASH", e.message));
  page.on("requestfailed", (r) =>
    console.log("REQ-FAILED", r.url(), r.failure() && r.failure().errorText),
  );
  page.on("response", (r) => {
    if (r.status() >= 400) console.log("HTTP", r.status(), r.url());
  });
  await page
    .goto(url, { waitUntil: "domcontentloaded", timeout: 30000 })
    .catch((e) => console.log("GOTO", e.message));
  await new Promise((r) => setTimeout(r, wait));
  try {
    const state = await page.evaluate(() => ({
      title: document.title,
      divs: document.querySelectorAll("div").length,
      canvas: document.querySelectorAll("canvas").length,
      err: (document.getElementById("err-box") || {}).textContent || "",
      bodyBg: getComputedStyle(document.body).backgroundColor,
    }));
    console.log("STATE", JSON.stringify(state));
  } catch (e) {
    console.log("EVAL-FAILED", e.message);
  }
  try {
    await page.screenshot({ path: "./live.png" });
    console.log("SHOT ./live.png");
  } catch (e) {
    console.log("SHOT-FAILED", e.message);
  }
} finally {
  await browser.close().catch(() => {});
}
