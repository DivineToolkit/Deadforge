import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8").replaceAll("\r", "");
const px = (css, rule) => Number(css.match(rule)?.[1]);

test("a list dragged wide leaves the preview beside it at least 360 px", () => {
  const [lists, page, effects] = ["components/group-list.css", "styles.css", "effects/effects.css"].map(source);
  assert.match(lists, /\.pane\.paned \{ width: min\(var\(--pane\), 45vw, max\(var\(--usual, 240px\), 100% - var\(--beside, 0px\)\)\); \}/);
  const wide = (name) => px(lists, new RegExp(`\\n\\.${name} \\{[^}]*--beside: (\\d+)px`));
  const small = (name) => px(lists, new RegExp(`@media[^\\n]*\\{ \\.${name} \\{[^}]*--beside: (\\d+)px`));
  // The stage of Physics has 14 px around it.
  assert.match(page, /\.phys-main \{[^}]*padding: 12px 14px;/);
  const room = [
    wide("efx-list") - px(effects, /\.efx-report \{ width: (\d+)px; flex/),
    small("efx-list") - px(effects, /\n {2}\.efx-report \{ width: (\d+)px/),
    wide("phys-list") - px(lists, /\n\.phys-side \{ width: (\d+)px/) - 28,
    small("phys-list") - px(lists, /@media[^\n]*\.phys-side \{ width: (\d+)px/) - 28,
  ];
  assert.ok(room.every((n) => n >= 360), room.join());
});

test("the width kept is the one the list got", () => {
  const grip = source("components/PaneGrip.tsx");
  // The last move is drawn before the width is read.
  assert.match(grip, /flushSync\(\(\) => set\(w, false\)\);\s*set\(Math\.min\(w, pane\.offsetWidth\), true\)/);
  assert.equal(grip.match(/\bkeep\((?:now|pane\.offsetWidth \+ by), pane\)/g)?.length, 2);
});

test("the limit of a dragged list is never under its usual width", () => {
  const [lists, page, effects] = ["components/group-list.css", "styles.css", "effects/effects.css"].map(source);
  for (const [name, css, usual] of [["efx-list", effects, effects], ["phys-list", page, lists]]) {
    assert.match(css, new RegExp(`\\n\\.${name} \\{[^}]*(?<!-)width: var\\(--usual\\);`));
    assert.match(usual, new RegExp(`\\n\\.${name} \\{[^}]*--usual: \\d+px;`));
    // A plain width would part the list from its limit.
    for (const file of [lists, page, effects]) assert.doesNotMatch(file, new RegExp(`[{}\\n] *\\.${name} \\{[^}]*(?<!-)width: \\d`));
  }
});

test("a low panel of Hero select shortens the font list, so the title's controls fit above the button", () => {
  const css = source("styles.css");
  const page = source("pages/HeroSelect.tsx");
  assert.match(css, /\.hs-side \{ container-type: size; \}/);
  assert.match(css, /@container \(max-height: 570px\) \{\s*\.hs-fonts \{ height: 66px; \}/);
  assert.match(page, /className="img-side hs-side"/);
  assert.match(page, /<select className="hs-fonts"/);
  // The way back stands beside the button that stays in view.
  assert.match(page, /"Use this title"\}\s*<\/button>\s*\{edited && \(\s*<button [^>]*onClick=\{onReset\}/);
});
