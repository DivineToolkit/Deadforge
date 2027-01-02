import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { isColorless, leftOut } from "../src/vfx/effectList.ts";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");

test("every button of the bottom bar has a name when a narrow window hides its words", () => {
  const bar = source("components/BottomBar.tsx");
  const starts = [...bar.matchAll(/<button\b/g)].map((m) => bar.slice(m.index, bar.indexOf("</button>", m.index)));
  assert.ok(starts.length > 3);
  for (const b of starts) assert.match(b, /\btitle=/, b);
  assert.match(starts.find((b) => b.includes("bar-back")), /title="Back to main menu" aria-label="Back to main menu"/);
});

test("the list says how many of the mod's effects it leaves out, and shows them", () => {
  assert.equal(leftOut(9), "9 effects of your mod without colors are not listed.");
  assert.equal(leftOut(1), "1 effect of your mod without colors is not listed.");
  const page = source("pages/VfxRecolor.tsx");
  assert.match(page, /const empty = hideEmpty \? mineRows\.filter\(isColorless\)\.length : 0;/);
  assert.match(page, /\{leftOut\(empty\)\} <button [^>]*onClick=\{\(\) => setOnlyColored\(false\)\}/);
});

test("an effect that could not be read stays in the list and is not counted as one without colors", () => {
  const row = (path, colors, error = null, origin = "mod") => ({ path, colors, error, origin });
  const rows = [row("fire", 2), row("smoke", 0), row("damaged", null, "bad file"), row("game", null, null, "game")];
  assert.deepEqual(rows.filter((f) => !isColorless(f)).map((f) => f.path), ["fire", "damaged", "game"]);
  assert.deepEqual(rows.filter(isColorless).map((f) => f.path), ["smoke"]);
  assert.match(source("pages/VfxRecolor.tsx"), /!\(hideEmpty && isColorless\(f\)\)/);
});
