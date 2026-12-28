import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { groupWords, replacePlan } from "../src/lib/voiceAsk.ts";

const none = { hero: null, category: null, perspective: null, group: null, sub: null, topic: null, edited: null, origin: null, text: "", min_duration: null, max_duration: null, only_with_clips: false };
const line = (hero, group, text, ...clips) => ({ hero, group, text, clips });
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
  return { touched: { lines: lines.length, clips: takesOf(lines), speakers: [...new Set(lines.map((l) => l.hero))].sort() } };
};
const label = (h) => h[0].toUpperCase() + h.slice(1);
const kill = { patch: { group: "kill" }, name: "Kill" };

for (const [what, filter, branch, says] of [
  ["no filter", none, { patch: {}, name: "Everything" }, 'Replace 6 lines (6 takes) in "Everything" with this file?\n\nWhose lines: 4 voices.'],
  ["a group", none, kill, 'Replace 5 lines (5 takes) in "Kill" with this file?\n\nWhose lines: 4 voices.'],
  ["a hero", { ...none, hero: "violet" }, kill, 'Replace 2 lines (2 takes) in "Kill" (Violet) with this file?\n\nWhose lines: Violet.'],
  ["a search", { ...none, text: "laugh" }, kill, 'Replace 2 lines (3 takes) in "Kill" (search "laugh") with this file?\n\nWhose lines: Haze, Violet.'],
])
  test(`with ${what}, the question counts the lines the command gets`, async () => {
    const { where, question } = await replacePlan(search, filter, branch, 1, label);
    assert.ok(question.startsWith(says), question);
    const got = passes(where);
    const [, lines, takes] = question.match(/^Replace (\d+) lines? \((\d+) takes?\)/).map(Number);
    assert.deepEqual([lines, takes], [got.length, takesOf(got)]);
  });

test("a mod of one hero is never called all heroes, whatever the filter", async () => {
  const one = async () => ({ touched: { lines: 921, clips: 1034, speakers: ["violet"] } });
  const { question } = await replacePlan(one, none, kill, 3, label);
  assert.match(question, /^Replace 921 lines \(1\D?034 takes\) in "Kill" with these 3 files in random order\?\n\nWhose lines: Violet\./);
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
  assert.match(page, /const \{ where, question \} = await replacePlan\(count, filter, b, paths\.length, label\);/);
  assert.match(page, /if \(await confirm\(question\)\) return spread\(\{ filter: where \}, paths,/);
  assert.doesNotMatch(page, /all heroes"/);
});
