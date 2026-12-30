import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");

test("the hero filter keeps its height and a narrow player keeps the line's name", () => {
  const css = source("styles.css");
  assert.match(css, /\.vo-heroes \{ flex: none;/);
  // The player hides nothing at any width: it takes a second row instead.
  const hidden = [...css.matchAll(/([^{}]+)\{[^{}]*display: none[^{}]*\}/g)].map((m) => m[1]);
  assert.deepEqual(hidden.filter((s) => /\.vo-(time|vol|level|bar|now)/.test(s)), []);
  assert.match(css, /\.vo-bar \{[^}]*flex-wrap: wrap/);
  // A refused picture's long path wraps in the browser's panel.
  assert.match(css, /\.details p \{ overflow-wrap: anywhere; \}/);
  // The hint to open a VPK is not added to a message that names the VPK Browser itself.
  assert.match(source("pages/Voicelines.tsx"), /!loadError\.includes\("VPK Browser"\)/);
});

test("clip names are shown whole and a slot's buttons wrap", () => {
  const css = source("styles.css");
  assert.doesNotMatch(css.match(/\.anim-clip-name \{[^}]*\}/)[0], /nowrap|ellipsis/);
  assert.doesNotMatch(css.match(/\.anim-actions \{[^}]*\}/)[0], /nowrap/);
  const page = source("pages/Animations.tsx");
  assert.ok(page.indexOf("Only clips made for this hero") < page.indexOf('className="anim-clips"'));
});
