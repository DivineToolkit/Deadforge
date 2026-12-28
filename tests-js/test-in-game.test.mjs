import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runningText, startText } from "../src/lib/pack.ts";

const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8");

test("while Deadlock runs the card says what a pack can do", () => {
  const paks = [{ name: "pak05_dir.vpk", held: true }, { name: "pak06_dir.vpk" }];
  assert.equal(runningText({ running: false, paks }, "pak05_dir.vpk"), "");
  assert.match(runningText({ running: true, paks }, "pak05_dir.vpk"), /may have pak05_dir\.vpk open\. To replace it, close Deadlock first\. Or save as a new name/);
  for (const free of ["pak06_dir.vpk", "pak07_dir.vpk"]) assert.equal(runningText({ running: true, paks }, free), "Deadlock is running: it will see this after you restart it.");
});

test("a running game is not said to start, nor Steam to fail", () => {
  for (const launch of [true, false]) assert.equal(startText({ launched: false, running: true }, launch), " Deadlock is running: it will see this after you restart it.");
  assert.equal(startText({ launched: false }, false), "");
  assert.match(startText({ launched: true }, true), /Starting Deadlock/);
  assert.match(startText({ launched: false }, true), /Could not start Steam/);
  const card = source("components/GameTest.tsx");
  assert.match(card, /\{runningText\(info, name\)\}/);
  assert.match(card, /installedText\(r, name\) \+ startText\(r, launch\)/);
  assert.match(card, /addEventListener\("focus", load\)/);
  assert.match(card, /launch && !info\.running \? "Pack and start Deadlock"/);
});

test("small words and fields fit", () => {
  const css = source("styles.css");
  assert.match(css, /\.alpha-opt b \{ flex: none; \}/);
  assert.match(css, /\.ex2-top \.img-search input \{ flex: 1; min-width: 0; \}/);
  const page = source("pages/Extractor.tsx");
  assert.match(page, /`\$\{n\.toLocaleString\(\)\} model\$\{n === 1 \? "" : "s"\}`/);
  assert.doesNotMatch(page, /\} models`/);
});
