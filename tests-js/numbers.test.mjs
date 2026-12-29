import test from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { grouped, stepped, typedNumber } from "../src/lib/numbers.ts";

test("numbers have a comma for thousands and a point for decimals on every PC", () => {
  assert.deepEqual([0, 999, 1942, 104938, 1234567].map(grouped), ["0", "999", "1,942", "104,938", "1,234,567"]);
  assert.equal(typedNumber("0,55"), "0.55");
  assert.equal(typedNumber("-1.5"), "-1.5");
  const read = { "1,000": "1000", "12,000": "12000", "1,234": "1234", "1,234.5": "1234.5", "1,234,567": "1234567", "-1,000": "-1000", "0,55": "0.55", "0,123": "0.123", "-0,123": "-0.123", "1,23": "1.23", "1,": "1." };
  assert.deepEqual(Object.keys(read).map(typedNumber), Object.values(read));
});

test("the arrow keys step a number field", () => {
  assert.equal(stepped("0.1", 1), "1.1");
  assert.equal(stepped("0.3", -1), "-0.7");
  assert.equal(stepped("", 1), "1");
  assert.equal(stepped("1e", 1), null);
});

test("no page writes a number the way the PC does", () => {
  const src = new URL("../src/", import.meta.url);
  for (const f of readdirSync(src, { recursive: true })) {
    if (!/\.tsx?$/.test(f)) continue;
    const code = readFileSync(new URL(f.replaceAll("\\", "/"), src), "utf8");
    // Dates name their language.
    assert.doesNotMatch(code, /toLocale(Date|Time)?String\(\s*(\)|undefined|\[\])/, f);
    assert.doesNotMatch(code, /type="number"/, f);
    if (!f.endsWith("numbers.ts")) assert.doesNotMatch(code, /NumberFormat/, f);
  }
});
