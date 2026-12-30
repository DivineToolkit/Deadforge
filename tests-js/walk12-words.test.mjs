import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");

test("physics is put into the mod; only the top bar's Save saves", () => {
  const page = source("pages/Physics.tsx");
  assert.doesNotMatch(page, /physics saved|Save physics|Saving the physics|Physics applied/);
  assert.match(page, /Physics put into the mod\. Save at the top writes it to disk\./);
  assert.doesNotMatch(source("components/GameTest.tsx"), /into the pak\./);
});
