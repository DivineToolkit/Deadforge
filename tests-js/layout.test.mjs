import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8").replaceAll("\r", "");
const px = (css, rule) => Number(css.match(rule)?.[1]);

test("a list dragged wide leaves the preview beside it at least 360 px", () => {
  const [lists, page, effects] = ["components/group-list.css", "styles.css", "effects/effects.css"].map(source);
  assert.match(lists, /\.pane\.paned \{ width: min\(var\(--pane\), 45vw, max\(240px, 100% - var\(--beside, 0px\)\)\); \}/);
  const wide = (name) => px(lists, new RegExp(`\\n\\.${name} \\{ --beside: (\\d+)px`));
  const small = (name) => px(lists, new RegExp(`@media[^\\n]*\\{ \\.${name} \\{ --beside: (\\d+)px`));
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
  assert.match(source("components/PaneGrip.tsx"), /set\(Math\.min\(now, pane\.offsetWidth\), true\)/);
});
