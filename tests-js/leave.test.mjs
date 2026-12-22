import test from "node:test";
import assert from "node:assert/strict";
import { decideLeave } from "../src/lib/leave.ts";

function creator({ unsaved, answer, saves = true }) {
  const did = [];
  return {
    did,
    unsaved: async () => unsaved,
    ask: async () => (did.push("ask"), answer),
    save: async () => {
      did.push("save");
      if (!saves) throw "disk full";
    },
  };
}

test("nothing unsaved leaves without a question", async () => {
  const c = creator({ unsaved: false, answer: "discard" });
  assert.equal(await decideLeave(c), "go");
  assert.deepEqual(c.did, []);
});

test("unsaved changes are only given up when the creator says so", async () => {
  for (const [answer, result, did] of [
    ["save", "go", ["ask", "save"]],
    ["discard", "discard", ["ask"]],
    ["cancel", "stay", ["ask"]],
    [null, "stay", ["ask"]],
  ]) {
    const c = creator({ unsaved: true, answer });
    assert.equal(await decideLeave(c), result);
    assert.deepEqual(c.did, did);
  }
});

test("a save that fails never leaves", async () => {
  await assert.rejects(decideLeave(creator({ unsaved: true, answer: "save", saves: false })), (e) => e === "disk full");
});
