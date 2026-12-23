// The node canary: prove the wasm without a browser.
//
//   node canary.mjs [bridge.wasm] [index.db]
//
// It loads the recorded index in canary/index.db and checks the checklist
// text, one compiled panel, one search and the scene text (its boxes and its
// links, broken ones included).
import fs from "node:fs";
import assert from "node:assert";

const wasmPath = process.argv[2] || "target/wasm32-unknown-unknown/release/bridge.wasm";
const indexPath = process.argv[3] || new URL("canary/index.db", import.meta.url).pathname;

const env = { send: () => {}, rect: () => {}, line: () => {}, text: () => {} };
const { instance } = await WebAssembly.instantiate(fs.readFileSync(wasmPath), { env });
const e = instance.exports;
const dec = new TextDecoder();
const mem = () => new Uint8Array(e.memory.buffer);

const put = (text) => {
  const b = new TextEncoder().encode(text);
  const p = e.alloc(b.length);
  mem().set(b, p);
  return [p, b.length];
};
const take = (fn, ptr, len) => {
  const n = fn();
  return n > 0 ? dec.decode(mem().slice(ptr(), ptr() + n)) : "";
};

const [ip, in_] = put(fs.readFileSync(indexPath, "utf8"));
assert.equal(e.load_index(ip, in_), 1, "the index loads its block");

const checklist = take(e.checklist, e.checklist_ptr);
assert.match(checklist, /^day\.run$/m, "the track is named");
assert.match(checklist, /^\[x\] warm-up {2}\(done\)$/m, "a done step is a checked box");
assert.match(checklist, /^\[ \] stretch {2}\(pending {2}every 1h\)$/m, "a repeat shows on the step line");

const [pp, pn] = put("facts");
const facts = take(() => e.panel(pp, pn), e.panel_ptr);
assert.match(facts, /^facts 1$/m, "one fact");
assert.match(facts, /^page\.run:2 fact-one$/m, "a fact with its place");

const [sp, sn] = put("name:shared");
const search = JSON.parse(take(() => e.search(sp, sn), e.search_ptr));
assert.equal(search.length, 3, "the duplicate and both name rows");
assert.equal(search[0][1], 1, "a duplicate is marked bad");
assert.match(search[0][0], /page\.run:2/, "the duplicate lists the first place");
assert.match(search[0][0], /other\.run:2/, "the duplicate lists the second place");

const [rp, rn] = put("ref:other");
const refs = JSON.parse(take(() => e.search(rp, rn), e.search_ptr));
assert.equal(refs.length, 1, "one reference");
assert.match(refs[0][0], /^reference other \(see-other\) {2}page\.run:10$/, "a reference with its place");

const [tp, tn] = put("todo:");
const todos = JSON.parse(take(() => e.search(tp, tn), e.search_ptr));
assert.equal(todos.length, 1, "one todo");
assert.match(todos[0][0], /^todo finish the canary {2}page\.run:12$/, "a todo with its place");

const [np, nn] = put("rename:");
const renames = JSON.parse(take(() => e.search(np, nn), e.search_ptr));
assert.equal(renames.length, 1, "one rename");
assert.match(renames[0][0], /^rename old-step -> new-step {2}at 1700000100$/, "a rename with its time");

const scene = JSON.parse(take(() => e.scene(800), e.scene_ptr));
assert.equal(scene.c.length, 2, "two cards in the layout");
const normal = scene.l.filter((l) => l[6] === 0);
const broken = scene.l.filter((l) => l[6] === 1);
assert.equal(normal.length, 1, "one link that resolves");
assert.equal(broken.length, 1, "one link that does not");
assert.equal(broken[0][7], "nowhere.run", "a broken link keeps its target");

console.log("canary ok: checklist, facts, search and scene");
console.log("  " + checklist.trim().split("\n").join(" | "));
console.log("  " + facts.trim().replace("\n", " | "));
console.log("  links " + JSON.stringify(scene.l));
