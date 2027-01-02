import assert from "node:assert/strict";
import test from "node:test";
import { nextStop } from "../src/lib/dialog.ts";

test("Tab goes around in a dialog and never to the page behind it", () => {
  assert.equal(nextStop(4, 3, false), 0, "from the last to the first");
  assert.equal(nextStop(4, 0, true), 3);
  assert.equal(nextStop(4, 1, false), null, "in between the browser does it");
  assert.equal(nextStop(4, -1, false), 0, "the page behind had the keyboard");
  assert.equal(nextStop(4, -1, true), 3);
  assert.equal(nextStop(0, -1, false), null);
});
