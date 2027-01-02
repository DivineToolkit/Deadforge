import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");

test("a narrow player keeps the line's name", () => {
  const css = source("styles.css");
  // The player keeps the line's name at any width: only the time goes.
  const player = source("pages/voicelines.css");
  const hidden = [...player.matchAll(/([^{}]+)\{[^{}]*display: none[^{}]*\}/g)].map((m) => m[1]);
  assert.deepEqual(hidden.filter((s) => /\.vl-(now|big|scrub|vol)\b/.test(s)), []);
  // A refused picture's long path wraps in the browser's panel.
  assert.match(source("pages/browser.css"), /\.fb-note \{[^}]*overflow-wrap: anywhere; \}/);
  // The hint to open a VPK is not added to a message that names the VPK Browser itself.
  assert.match(source("pages/Voicelines.tsx"), /!loadError\.includes\("VPK Browser"\)/);
});

test("clip names are shown whole and a slot's buttons wrap", () => {
  const css = source("pages/animations.css");
  assert.doesNotMatch(css.match(/\.an-name \{[^}]*\}/)[0], /nowrap|ellipsis/);
  assert.match(css.match(/\.an-slot-body > div \{[^}]*\}/)[0], /flex-wrap: wrap/);
});
