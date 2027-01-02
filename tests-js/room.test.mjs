import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fromMod, isColorless } from "../src/vfx/effectList.ts";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");

test("every button of the bottom bar has a name when a narrow window hides its words", () => {
  const bar = source("components/BottomBar.tsx");
  const starts = [...bar.matchAll(/<button\b/g)].map((m) => bar.slice(m.index, bar.indexOf("</button>", m.index)));
  assert.ok(starts.length > 7);
  for (const b of starts) assert.match(b, /\btitle=/, b);
  assert.match(starts.find((b) => b.includes("bar-back")), /title="Back to main menu" aria-label="Back to main menu"/);
});

test("the count of the mod's effects says how many the list leaves out", () => {
  assert.equal(fromMod(40, 9), " · 40 from your mod (9 without colors not shown)");
  assert.equal(fromMod(40, 0), " · 40 from your mod");
  assert.equal(fromMod(0, 0), "");
  assert.match(source("pages/VfxRecolor.tsx"), /fromMod\(mine, hideEmpty \? mineRows\.filter\(isColorless\)\.length : 0\)/);
});

test("an effect that could not be read stays in the list and is not counted as one without colors", () => {
  const row = (path, colors, error = null, origin = "mod") => ({ path, colors, error, origin });
  const rows = [row("fire", 2), row("smoke", 0), row("damaged", null, "bad file"), row("game", null, null, "game")];
  assert.deepEqual(rows.filter((f) => !isColorless(f)).map((f) => f.path), ["fire", "damaged", "game"]);
  assert.equal(fromMod(3, rows.filter(isColorless).length), " · 3 from your mod (1 without colors not shown)");
  assert.match(source("pages/VfxRecolor.tsx"), /!\(hideEmpty && isColorless\(f\)\)/);
});

test("the button that uses a written title stays in view in a low window", () => {
  assert.match(source("pages/HeroSelect.tsx"), /className="ui-acts hs-use">\s*<button className="primary"[^]*?"Use this title"/);
  assert.match(source("styles.css"), /\.hs-use \{ position: sticky; bottom: -14px;[^}]*background: var\(--panel\)/);
});
