import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { latest, listReplies } from "../src/lib/latest.ts";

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
  assert.match(load, /const list = [^\n]*editCall\("list_dir"[^\n]*;\s+if \(!request\.apply\(d === dirRef\.current\)\) return;\s+setListing\(list\);/);
  assert.match(load, /if \(!request\.latest\(\)\) return;\s+wanted\.current = dirRef\.current;\s+setStatus/);
  // A reload after a file change reads the shown folder, then the one being opened.
  assert.match(page, /const clicked = wanted\.current;\s+void loadDir\(dirRef\.current\);\s+if \(clicked !== dirRef\.current\) void loadDir\(clicked\);/);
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

// The page's way with them: the shown folder is "a"; each request is answered by hand.
function browser() {
  const asked = listReplies();
  const page = { shown: "a", list: "old a" };
  const open = (dir) => {
    const request = asked();
    return {
      reply(list) {
        if (!request.apply(dir === page.shown)) return;
        page.shown = dir;
        page.list = list;
      },
      fail: () => request.latest(),
    };
  };
  return { page, open };
}

test("a re-read of the shown folder is applied when a clicked folder fails, in either order", () => {
  for (const failFirst of [true, false]) {
    const { page, open } = browser();
    const reread = open("a");
    const click = open("broken");
    if (failFirst) assert.equal(click.fail(), true);
    reread.reply("new a");
    if (!failFirst) assert.equal(click.fail(), true);
    assert.deepEqual(page, { shown: "a", list: "new a" });
  }
});

test("a re-read does not replace a folder opened after it, and an older folder still does not", () => {
  const { page, open } = browser();
  const reread = open("a");
  open("b").reply("b");
  reread.reply("new a");
  assert.deepEqual(page, { shown: "b", list: "b" });
  const older = open("c");
  const newer = open("d");
  older.reply("c");
  assert.equal(page.list, "b");
  newer.reply("d");
  assert.deepEqual(page, { shown: "d", list: "d" });
  // Two re-reads answered backwards: the later one stays.
  const first = open("d");
  open("d").reply("d again");
  first.reply("d before");
  assert.equal(page.list, "d again");
});
