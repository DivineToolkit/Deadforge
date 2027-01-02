import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { alsoWords, groupWords, manyAlso, replacePlan, rowAlso, rowTakes, takesOf as ofRow } from "../src/lib/voiceAsk.ts";

const none = { hero: null, category: null, perspective: null, group: null, sub: null, topic: null, edited: null, origin: null, text: "", min_duration: null, max_duration: null, only_with_clips: false };
const line = (hero, group, text, ...clips) => ({ hero, group, text, clips });
const whole = (t) => ({ touched: { also: [], ...t } });
// Two lines share a take, and one has none.
const LINES = [
  line("violet", "kill", "laugh one", "v1", "v2"),
  line("violet", "kill", "taunt", "v2"),
  line("violet", "power1", "laugh two", "v3"),
  line("haze", "kill", "laugh", "h1"),
  line("haze", "kill", "empty"),
  line("bebop", "kill", "boom", "b1"),
  line("abrams", "kill", "boom", "a1"),
];
const passes = (f) => LINES.filter((l) => (!f.hero || l.hero === f.hero) && (!f.group || l.group === f.group) && l.text.includes(f.text) && l.clips.length);
const takesOf = (lines) => new Set(lines.flatMap((l) => l.clips)).size;
const search = async (f) => {
  const lines = passes(f);
  const also = LINES.filter((l) => !lines.includes(l) && l.clips.some((c) => lines.some((x) => x.clips.includes(c))));
  return whole({ lines: lines.length, clips: takesOf(lines), speakers: [...new Set(lines.map((l) => l.hero))].sort(), also: also.map((l) => ({ speaker: l.hero, label: l.text })) });
};
const label = (h) => h[0].toUpperCase() + h.slice(1);
const kill = { patch: { group: "kill" }, name: "Kill" };

for (const [what, filter, branch, says] of [
  ["no filter", none, { patch: {}, name: "Everything" }, 'Replace 6 lines (6 takes) in "Everything" with this file?\n\nWhose lines: 4 voices.'],
  ["a group", none, kill, 'Replace 5 lines (5 takes) in "Kill" with this file?\n\nWhose lines: 4 voices.'],
  ["a hero", { ...none, hero: "violet" }, kill, 'Replace 2 lines (2 takes) in "Kill" (Violet) with this file?\n\nWhose lines: Violet.'],
  ["a search", { ...none, text: "laugh" }, kill, 'Replace 2 lines (3 takes) in "Kill" (search "laugh") with this file?\n\nWhose lines: Haze, Violet.\n\n1 more line elsewhere shares these takes and changes too: Violet "taunt".'],
])
  test(`with ${what}, the question counts the lines the command gets`, async () => {
    const { where, question } = await replacePlan(search, filter, branch, 1, label);
    assert.ok(question.startsWith(says), question);
    const got = passes(where);
    const [, lines, takes] = question.match(/^Replace (\d+) lines? \((\d+) takes?\)/).map(Number);
    assert.deepEqual([lines, takes], [got.length, takesOf(got)]);
  });

test("a mod of one hero is never called all heroes, whatever the filter", async () => {
  const one = async () => whole({ lines: 921, clips: 1034, speakers: ["violet"] });
  const { question } = await replacePlan(one, none, kill, 3, label);
  assert.match(question, /^Replace 921 lines \(1\D?034 takes\) in "Kill" with these 3 files in random order\?\n\nWhose lines: Violet\./);
});

test("lines elsewhere that share the takes are counted and named, and left out when there are none", () => {
  const some = (n) => Array.from({ length: n }, (_, i) => ({ speaker: "haze", label: `line ${i + 1}` }));
  assert.equal(alsoWords([], label), "");
  assert.equal(alsoWords(some(2), label), '2 more lines elsewhere share these takes and change too: Haze "line 1", Haze "line 2".');
  assert.match(alsoWords(some(12), label), /^12 more lines elsewhere .*"line 3", 9 more\.$/);
  assert.equal(alsoWords(some(1), label, true), '1 more line elsewhere shares these takes, silent there too: Haze "line 1".');
  const page = readFileSync(new URL("../src/pages/Voicelines.tsx", import.meta.url), "utf8");
  assert.match(page, /const also = alsoWords\(\(await countLines\(those\)\)\.touched\?\.also \?\? \[\], label, true\);\s+const n = await editCall\("voice_mute_matching", \{ filter: those, mute: true \}\);/);
});

test("a change from a row names the other lines that play its takes", async () => {
  const row = (l) => ({ ...l, event: l.text, source: "a" });
  const asked = [];
  const count = async (line) => {
    asked.push(line);
    const also = LINES.filter((l) => l.text !== line.event && l.clips.some((c) => line.clips.includes(c)));
    return whole({ also: also.map((l) => ({ speaker: l.hero, label: l.text })) });
  };
  const laugh = row(LINES[0]);
  assert.equal(await rowAlso(count, ofRow(laugh), label), ' 1 more line elsewhere shares these takes and changes too: Violet "taunt".');
  assert.equal(await rowAlso(count, ofRow(laugh, ["v2"]), label, true), ' 1 more line elsewhere shares this take, silent there too: Violet "taunt".');
  assert.equal(await rowAlso(count, ofRow(laugh, ["v1"]), label), "");
  assert.deepEqual(asked[0], { event: "laugh one", source: "a", clips: ["v1", "v2"] });
  // Every way the page changes a line counts before it and says it after.
  const page = readFileSync(new URL("../src/pages/Voicelines.tsx", import.meta.url), "utf8");
  assert.match(page, /const also = await manyAlso\(countLine, targets, label\);\s+let long = 0;\s+if \(used\.length === 1\) long = \(await editCall\("voice_replace", /);
  assert.match(page, /const also = await manyAlso\(countLine, targets, label, true\);\s+const n = await editCall\("voice_mute_clips", \{ clips, mute: true \}\);/);
  assert.match(page, /const also = line \? await rowAlso\(countLine, line, label\) : "";\s+const r = await editCall\("voice_replace_spread", /);
  assert.equal(page.split("${also}`").length, 4);
  assert.match(page, /\$\{n \? also : ""\}`/);
});

test("a change of several lines names the lines outside the selection only", async () => {
  const row = (l) => ({ ...l, event: l.text, source: "a", label: l.text });
  const count = async (line) => whole({ also: LINES.filter((l) => l.text !== line.event && l.clips.some((c) => line.clips.includes(c))).map((l) => ({ speaker: l.hero, label: l.text })) });
  const [laugh, taunt] = [LINES[0], LINES.find((l) => l.text === "taunt")].map((l) => rowTakes(row(l)));
  assert.equal(await manyAlso(count, [laugh, taunt], label), "");
  assert.equal(await manyAlso(count, [laugh], label), await rowAlso(count, laugh, label));
  const other = rowTakes(row(LINES.find((l) => !l.clips.some((c) => [...laugh.clips, ...taunt.clips].includes(c)))));
  assert.match(await manyAlso(count, [laugh, other], label), /^ 1 more line elsewhere shares these takes and changes too: Violet "taunt"\.$/);
  // Counting takes a question for each line.
  let asked = 0;
  assert.equal(await manyAlso(async () => (asked++, whole({ also: [] })), Array(41).fill(laugh), label), "");
  assert.equal(asked, 0);
});

test("nothing is asked where no line has a sound", async () => {
  assert.equal((await replacePlan(search, { ...none, text: "empty" }, kill, 1, label)).question, null);
});

test("the filters that narrow a group are named, not those the group sets", () => {
  assert.equal(groupWords(none, kill, label), '"Kill"');
  assert.equal(groupWords({ ...none, group: "kill", topic: "taunt", edited: "muted" }, kill, label), '"Kill" (only "taunt", your other filters)');
  assert.equal(groupWords({ ...none, topic: "taunt" }, { patch: { group: "kill", sub: "", topic: "taunt" }, name: "taunt" }, label), '"taunt"');
});

test("the page replaces by the filter that was counted", () => {
  const page = readFileSync(new URL("../src/pages/Voicelines.tsx", import.meta.url), "utf8");
  assert.match(page, /const \{ where, question \} = await replacePlan\(countLines, filter, b, paths\.length, label\);/);
  assert.match(page, /if \(await confirm\(question\)\) return spread\(\{ filter: where \}, paths,/);
  assert.doesNotMatch(page, /all heroes"/);
});
