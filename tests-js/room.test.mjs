import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");

test("every button of the bottom bar has a name when a narrow window hides its words", () => {
  const bar = source("components/BottomBar.tsx");
  const starts = [...bar.matchAll(/<button\b/g)].map((m) => bar.slice(m.index, bar.indexOf("</button>", m.index)));
  assert.ok(starts.length > 7);
  for (const b of starts) assert.match(b, /\btitle=/, b);
  assert.match(starts.find((b) => b.includes("bar-back")), /title="Back to main menu" aria-label="Back to main menu"/);
});
