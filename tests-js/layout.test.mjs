import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8").replaceAll("\r", "");
const LISTS = { "efx-list": "effects/effects.css", "phys-list": "pages/physics.css", "rc-list": "pages/recolor.css", "fb-tree": "pages/browser.css", "xt-list": "pages/extractor.css" };
/** The values a file gives to what it names, the usual one first. */
const all = (css, name, what) => [...css.matchAll(new RegExp(`\\.${name} \\{([^}]*)\\}`, "g"))].flatMap((m) => m[1].match(new RegExp(`(?<![\\w-])${what}: (\\d+)px`))?.[1] ?? []).map(Number);

test("a list dragged wide leaves the preview beside it at least 360 px", () => {
  assert.match(source("components/group-list.css"), /\.pane\.paned \{ width: min\(var\(--pane\), 45vw, max\(var\(--usual, 240px\), 100% - var\(--beside, 0px\)\)\); \}/);
  const side = { "efx-list": ["effects/effects.css", "efx-report"], "rc-list": ["pages/recolor.css", "rc-side"], "fb-tree": ["pages/images.css", "insp"] };
  for (const [name, file] of Object.entries(LISTS)) {
    const beside = all(source(file), name, "--beside");
    assert.ok(beside.length, name);
    const taken = side[name] ? all(source(side[name][0]), side[name][1], "width") : [0];
    beside.forEach((n, i) => assert.ok(n - taken[i] >= 360, `${name}: ${n} - ${taken[i]}`));
  }
});

test("the size kept is the one the panel got", () => {
  const grip = source("components/PaneGrip.tsx");
  // The last move is drawn before the size is read.
  assert.match(grip, /flushSync\(\(\) => set\(size, false\)\);\s*set\(Math\.min\(size, sizeOf\(pane\)\), true\)/);
  assert.match(source("components/group-list.css"), /\n\.pane \{ transition: none !important; \}/);
  assert.equal(grip.match(/\bkeep\((?:now|sizeOf\(pane\) \+ by), pane\)/g)?.length, 2);
});

test("the limit of a dragged list is never under its usual width", () => {
  const files = [...Object.values(LISTS), "components/group-list.css", "styles.css"].map(source);
  for (const [name, file] of Object.entries(LISTS)) {
    assert.match(source(file), new RegExp(`\\n\\.${name} \\{[^}]*--usual: [^}]*(?<!-)width: var\\(--usual\\);`), name);
    // A plain width, or the dragged one where no edge can be dragged, would part the list from its limit.
    for (const css of files) assert.doesNotMatch(css, new RegExp(`\\.${name}[\\w.-]* \\{[^}]*(?<!-)width: (?!var\\(--usual\\))`), name);
  }
});
