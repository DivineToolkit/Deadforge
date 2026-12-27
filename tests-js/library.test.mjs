import test from "node:test";
import assert from "node:assert/strict";
import { addonsOf, exportMod, extractMod, NO_ADDONS, putModTogether, turnMod } from "../src/lib/library.ts";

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
