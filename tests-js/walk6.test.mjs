import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { awaitsReason, reduce, sayFailed, unsaid } from "../src/lib/jobs.ts";
import { tellApart } from "../src/lib/modelHeroes.ts";
import { outsideText, searchModels } from "../src/lib/modelSearch.ts";

const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8");

test("a search says how many models its filter hides", () => {
  const models = ["heroes_wip/wraith/wraith", "heroes_staging/wraith/wraith", "heroes_wip/artist/artist", "props/wraith_sign"];
  const search = (q, filter) => searchModels(models, q, (m) => m, (m) => m.includes(filter));
  assert.deepEqual(search("WRAITH", "artist"), { shown: [], outside: 3 });
  assert.deepEqual(search("wip wraith", "heroes_"), { shown: [models[0]], outside: 0 });
  assert.deepEqual(search("wraith", "heroes_"), { shown: models.slice(0, 2), outside: 1 });
  // Without a search the filter is what was asked for.
  assert.deepEqual(search(" ", "artist"), { shown: [models[2]], outside: 0 });
  assert.equal(outsideText("Violet", 0, 6), "Nothing in Violet matches. 6 models match elsewhere.");
  assert.equal(outsideText("Heroes", 2, 1), "Only Heroes is shown. 1 more model matches elsewhere.");
});

test("the extractor clears the filter in one click, and shows the chosen hero's chip", () => {
  const page = source("pages/Extractor.tsx");
  assert.match(page, /outside > 0 && \([\s\S]{0,260}onClick=\{\(\) => \(setGroup\("all"\), setHero\(null\)\)\}>\s+Search everything/);
  assert.match(page, /!shown\.length && !outside && <p[^>]*>Nothing matches\./);
  assert.match(page, /querySelector\("\.ex2-hero\.on"\)[\s\S]{0,300}scrollIntoView\([^)]*\);\s+\}, \[active, group, hero, heroes\]\);/);
  assert.match(page, /className="ex2-heroes" ref=\{stripRef\}/);
});

test("two models of one name are told apart in the extract list", () => {
  const paths = ["models/heroes_staging/wraith/wraith.vmdl_c", "models/heroes_wip/wraith/wraith.vmdl_c"];
  assert.deepEqual([...tellApart(paths, () => "wraith").values()], ["wraith · heroes_staging/wraith", "wraith · heroes_wip/wraith"]);
  assert.match(source("pages/Extractor.tsx"), /queued = tellApart\(\[\.\.\.picked\], stem\)[\s\S]+\{queued\.get\(p\)\}/);
});

test("the extractor's last lines wrap, and a cancel is said in a small window too", () => {
  const css = source("styles.css");
  assert.match(css, /\n\.ex2-side \{[^}]*overflow-wrap: anywhere;/);
  assert.match(css, /\.ex2-queue \{ flex: none;/);
  // The small layout hides the column's muted lines.
  assert.match(css, /\.ex2-side > p\.muted[^{]*\{ display: none; \}/);
  assert.match(source("pages/Extractor.tsx"), /\{stopped && <p className="ex2-stopped small">/);
});

test("a refused extract is said once: by its row, or by a toast when there is none", () => {
  const ev = (id, over) => ({ id, kind: "pack", done: 0, total: 0, item: "", over, outcome: over ? "failed" : undefined });
  const failed = reduce([], ev(1, true), 0);
  assert.equal(awaitsReason(failed, "pack"), true);
  assert.equal(awaitsReason(failed, "extract"), false);
  // The answer came first: the toast says it, and the row that ends later does not.
  const early = reduce([], ev(2, false), 0);
  assert.equal(awaitsReason(early, "pack"), false);
  assert.equal(awaitsReason(reduce(unsaid(early, "pack", "failed"), ev(2, true), 0), "pack"), false);
  const toasts = [];
  globalThis.window = { dispatchEvent: (e) => toasts.push(e.detail) };
  try {
    sayFailed("pack", "Choose a different output file.", "Could not extract");
  } finally {
    delete globalThis.window;
  }
  assert.deepEqual(toasts, ["Could not extract: Choose a different output file."]);
  const lib = source("lib/extract.ts");
  assert.equal(lib.match(/sayFailed\(/g).length, 2);
  assert.doesNotMatch(lib, /showError|blame\(/);
});

test("the test card says why it waits, and drops a cancel after a while", () => {
  const card = source("components/GameTest.tsx");
  assert.match(card, /<\/button>\s+\{!modName\.trim\(\) && [^}]*>Name the mod first\.<\/span>\}/);
  assert.match(card, /if \(!note\?\.brief\) return;\s+const t = setTimeout\(\(\) => setNote\(null\), LINGER\.cancelled\);\s+return \(\) => clearTimeout\(t\);/);
  assert.equal(card.match(/cancelled\.", brief: true/g).length, 2);
});
