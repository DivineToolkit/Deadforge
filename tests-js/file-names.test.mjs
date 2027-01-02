import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";

// Windows takes `./PhysPresets` and `./physPresets.ts` for the same file: the app then opened as a white window.
test("no two code files of a folder have names that differ only in case", () => {
  const src = fileURLToPath(new URL("../src", import.meta.url));
  const seen = new Map();
  const twins = [];
  for (const f of readdirSync(src, { recursive: true })) {
    if (!/\.(tsx?|mjs|js)$/.test(f)) continue;
    const name = f.replace(/\.[^.\\/]+$/, "");
    const key = name.toLowerCase();
    if (seen.has(key)) twins.push(`${seen.get(key)} and ${f}`);
    seen.set(key, f);
  }
  assert.deepEqual(twins, []);
});
