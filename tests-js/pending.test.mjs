import test from "node:test";
import assert from "node:assert/strict";
import { afterPending, hasPending, notPut, onPending, setPending } from "../src/lib/pending.ts";

test("saving puts a page's changes in first", async () => {
  const did = [];
  const page = {};
  setPending(page, async () => did.push("apply"));
  assert.equal(await afterPending(async () => (did.push("save"), "saved")), "saved");
  assert.deepEqual(did, ["apply", "save"]);
  setPending(page, null);
  await afterPending(async () => did.push("save"));
  assert.deepEqual(did, ["apply", "save", "save"]);
});

test("changes that can't be put in stop the save and stay", async () => {
  const page = {};
  let saved = false;
  setPending(page, async () => {
    throw "no";
  });
  await assert.rejects(afterPending(async () => (saved = true)), (e) => e === "no");
  assert.deepEqual([saved, hasPending()], [false, true]);
  setPending(page, null);
});

test("only the first and the last page with changes are told", () => {
  const told = [];
  const stop = onPending(() => told.push(hasPending()));
  const [a, b] = [{}, {}];
  setPending(a, async () => {});
  setPending(b, async () => {});
  setPending(a, async () => {});
  setPending(a, null);
  setPending(b, null);
  setPending(b, null);
  assert.deepEqual(told, [true, false]);
  stop();
  setPending(a, async () => {});
  setPending(a, null);
  assert.equal(told.length, 2);
});

test("a change that stops the save says where it is and what to do", () => {
  const said = notPut("Physics", "The physics of Geist", "no such bone.");
  assert.match(said, /^Nothing was saved\. The physics of Geist could not be put into the mod: no such bone\. Open the Physics page/);
});
