import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { latest } from "../src/lib/latest.ts";

test("replies out of order: only the latest request sets the list", async () => {
  const asked = latest();
  let list = "";
  const reply = {};
  const load = async (dir) => {
    const current = asked();
    const got = await new Promise((done) => (reply[dir] = done));
    if (current()) list = got;
  };
  const all = [load("a"), load("b"), load("c")];
  reply.c("files of c");
  reply.a("files of a");
  reply.b("files of b");
  await Promise.all(all);
  assert.equal(list, "files of c");
});

test("the browser drops a folder's late reply, errors included", () => {
  const page = readFileSync(new URL("../src/pages/Browser.tsx", import.meta.url), "utf8");
  const load = page.slice(page.indexOf("const loadDir = useCallback"), page.indexOf("async function openVpk"));
  assert.match(load, /const list = [^\n]*editCall\("list_dir"[^\n]*;\s+if \(!current\(\)\) return;\s+setListing\(list\);/);
  assert.match(load, /if \(!current\(\)\) return;\s+wanted\.current = dirRef\.current;\s+setStatus/);
  // A reload after a file change asks for the folder last asked for, not the one still shown.
  assert.match(page, /void loadDir\(wanted\.current\);/);
});
