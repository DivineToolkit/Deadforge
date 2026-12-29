import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { builtFrom, collect, render, uncommitted } from "../scripts/notices.mjs";

const pkg = (name, texts = ["text of " + name], license = "MIT") => ({ name, version: "1.0.0", license, url: "u", texts, read: (f) => `${name}/${f}` });
const none = { packages: {}, parts: [] };
const text = (f) => "hand " + f;

test("a package without a licence text is refused", () => {
  assert.throws(() => collect([pkg("fine"), pkg("bare", [])], none, text), /bare 1\.0\.0: no licence file/);
  assert.throws(() => collect([pkg("silent", ["x"], null)], none, text), /silent 1\.0\.0: names no licence/);
});

test("hand entries give the missing texts and notes", () => {
  const hand = { packages: { "sym*": { texts: ["mpl.txt"], note: "a note" }, lz: { files: ["lib/LICENSE"] }, twin: { like: "fine" } } };
  const got = collect([pkg("fine"), pkg("sym-core", []), pkg("lz"), pkg("twin", [])], hand, text);
  assert.deepEqual(got.map((p) => p.texts), [["text of fine"], ["hand mpl.txt"], ["text of lz", "lz/lib/LICENSE"], ["text of fine"]]);
  assert.match(render("intro", got, []), /sym-core 1\.0\.0: MIT\. u\n {4}a note\n/);
});

test("a hand entry for a package that left is refused", () => {
  assert.throws(() => collect([pkg("fine")], { packages: { gone: { texts: ["x"] } } }, text), /gone: .*not part of the app/);
});

test("the app's own packages must name their licence", () => {
  assert.throws(() => collect([{ name: "mine", version: "1", license: null, own: true }], none, text), /mine: its licence is not set/);
});

test("a text shared by packages is written once", () => {
  const got = render("intro", collect([pkg("a", ["same  text"]), pkg("b", ["same\ntext"])], none, text), []);
  assert.equal(got.match(/same/g).length, 1);
  assert.match(got, /For a 1\.0\.0, b 1\.0\.0:/);
});

test("the commit built from does not make the notices stale", () => {
  const a = builtFrom("0.3.0", "0.2.0", "a".repeat(40));
  assert.match(a, /Deadforge v0\.3\.0.*deadlock-toolkit v0\.2\.0.*commit aaaa/);
  assert.equal(uncommitted(`x\n${a}\ny`), uncommitted(`x\n${builtFrom("0.3.0", "0.2.0", null)}\ny`));
  assert.notEqual(uncommitted(a), uncommitted(builtFrom("0.4.0", "0.2.0", null)));
  assert.notEqual(uncommitted(a), uncommitted(builtFrom("0.3.0", "0.3.0", null)));
});

test("the committed notices are current", (t) => {
  if (!existsSync(new URL("../../DTK/deadlock-toolkit/Cargo.toml", import.meta.url))) {
    const why = "the toolkit is not beside the app (../DTK/deadlock-toolkit), so the crates cannot be listed";
    if (process.env.CI) assert.fail(why);
    return t.skip(why);
  }
  execFileSync(process.execPath, ["scripts/notices.mjs", "--check"], { stdio: "inherit" });
});

test("the committed notices name what they must", () => {
  const file = readFileSync("THIRD-PARTY-NOTICES.txt", "utf8");
  for (const s of ["Uses LAME (LGPL) for MP3 encoding", "GNU GENERAL PUBLIC LICENSE", "not affiliated with or endorsed by Valve", "SIL OPEN FONT LICENSE", "Intel Corporation", "Yann Collet", "https://github.com/DivineToolkit/Deadforge", "[patch.crates-io]", "nsis_tauri_utils", "VoidZero"]) assert.ok(file.includes(s), s);
});
