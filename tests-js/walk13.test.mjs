import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");

test("a recount puts the new number in the header chip of the same mod", () => {
  assert.match(source("pages/Browser.tsx"), /openedRef\.current === counted \? \{ \.\.\.l, mod_files: now\.mod_files \}/);
});
