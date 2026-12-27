import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { reduce, unsaid } from "../src/lib/jobs.ts";

const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8");
const ev = (id, kind, outcome) => ({ id, kind, done: 0, total: 1, item: "", over: !!outcome, outcome });
const run = (events) => events.reduce((jobs, e) => reduce(jobs, e, 0), []);

test("an extract of a mod with nothing of its own is said once, and is no failure", () => {
  const jobs = run([ev(1, "pack", "failed"), ev(2, "pack", "cancelled"), ev(3, "export", "failed")]);
  assert.deepEqual(unsaid(jobs, "pack", "failed").map((j) => j.id), [2, 3]);
  const lib = source("lib/extract.ts");
  assert.match(lib, /kind === "pack" && empty\(e\)\) \{\s+noted\(kind, "failed"\);\s+toast\("Nothing to extract: the mod has no changes"\);/);
  assert.match(source("components/SideTools.tsx"), /editCall\("pack_vpk"[^\n]*\), "pack"\)/);
});
