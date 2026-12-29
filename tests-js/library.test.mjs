import test from "node:test";
import assert from "node:assert/strict";
import { addonsOf, busyText, tornNote, exportMod, extractMod, NO_ADDONS, putModTogether, turnMod } from "../src/lib/library.ts";

const sent = [];
globalThis.window = { __TAURI_INTERNALS__: { invoke: async (cmd, args) => (sent.push([cmd, args]), "done") } };

const every = {
  library_toggle: (info) => turnMod(info, "pak05_dir.vpk", false),
  library_put_together: (info) => putModTogether(info, "pak05_dir.vpk"),
  library_extract: (info) => extractMod(info, "pak05_dir.vpk", "C:/out", "Hat"),
  library_export: (info) => exportMod(info, "pak05_dir.vpk", "C:/out.zip"),
};

test("nothing is asked of the backend without an addons folder, and the page says what to do", async () => {
  for (const run of Object.values(every)) {
    for (const info of [null, { dir: null }, { dir: "" }]) await assert.rejects(run(info), (e) => String(e) === NO_ADDONS);
  }
  assert.deepEqual(sent, []);
});

test("with one, it goes along", async () => {
  for (const [cmd, run] of Object.entries(every)) {
    assert.equal(await run({ dir: "C:/addons" }), "done");
    const [name, args] = sent.at(-1);
    assert.deepEqual([name, args.dir, args.id], [cmd, "C:/addons", "pak05_dir.vpk"]);
  }
  assert.equal(addonsOf({ dir: "x" }), "x");
});

test("a card says what is being done to its mod", () => {
  for (const [what, word] of [["on", "Turning it on"], ["off", "Turning it off"], ["together", "Putting it together"], ["export", "zip"]]) assert.match(busyText(what), new RegExp(word));
  assert.match(busyText("off"), /Deadlock does not have it open/);
  assert.doesNotMatch(busyText("on"), /Deadlock/);
});

test("a torn mod is not extracted: it says to put it together first", () => {
  assert.equal(tornNote(undefined), null);
  assert.match(tornNote({ text: "Its files lie apart.", ready: true }), /^Put it together first/);
  assert.equal(tornNote({ text: "Its files lie apart.", ready: false }), "It can't be extracted yet. Its files lie apart.");
});
