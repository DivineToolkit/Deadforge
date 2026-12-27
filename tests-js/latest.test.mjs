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

test("a folder that fails to open leaves the shown folder's thumbnails loading", async () => {
  const asked = latest();
  const shown = latest();
  let samples = "";
  let reply;
  const open = (dir, ok) => {
    const current = asked();
    if (!ok || !current()) return;
    const stillShown = shown();
    return new Promise((done) => (reply = done)).then((got) => stillShown() && (samples = got));
  };
  const loading = open("a", true);
  open("broken", false);
  reply("thumbnails of a");
  await loading;
  assert.equal(samples, "thumbnails of a");
  // A folder that does open takes over.
  const older = open("a", true);
  const answerOlder = reply;
  const newer = open("b", true);
  reply("thumbnails of b");
  answerOlder("late ones of a");
  await Promise.all([older, newer]);
  assert.equal(samples, "thumbnails of b");
  const page = readFileSync(new URL("../src/pages/Browser.tsx", import.meta.url), "utf8");
  assert.match(page, /const stillShown = listShown\(\);\s+editCall\("dir_samples"[^\n]*\s+\.then\(\(x\) => stillShown\(\) && setSamples\(x\)\)/);
});
