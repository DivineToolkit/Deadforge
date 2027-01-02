import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fromMod } from "../src/vfx/effectList.ts";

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
  assert.match(source("pages/VfxRecolor.tsx"), /fromMod\(mine, hideEmpty \? mine - withColors : 0\)/);
});

test("the button that uses a written title stays in view in a low window", () => {
  assert.match(source("pages/HeroSelect.tsx"), /className="ui-acts hs-use">\s*<button className="primary"[^]*?"Use this title"/);
  assert.match(source("styles.css"), /\.hs-use \{ position: sticky; bottom: -14px;[^}]*background: var\(--panel\)/);
});
