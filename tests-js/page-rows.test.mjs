import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { blamed, isShown, reduce } from "../src/lib/jobs.ts";

const ev = (kind, outcome) => ({ id: 1, kind, done: 1, total: 5, item: "", over: !!outcome, outcome });
for (const kind of ["voice_open", "voice_mute", "voice_replace", "recolor"])
  for (const outcome of ["failed", "cancelled"])
    test(`a ${kind} job that ${outcome === "failed" ? "failed" : "was cancelled"} is in the strip until its page says it`, () => {
      const jobs = [ev(kind), ev(kind, outcome)].reduce((j, e) => reduce(j, e, 0), []);
      assert.equal(isShown(jobs[0], 100), true);
    });

// The hook and the strip in React, without a window: the backend's events are made up.
let tell;
const on = { addEventListener() {}, removeEventListener() {} };
globalThis.window = Object.assign(new EventTarget(), {
  HTMLIFrameElement: class {},
  __TAURI_INTERNALS__: {
    transformCallback: (f) => f,
    invoke: (name, args) => {
      if (name === "plugin:event|listen") tell = (payload) => args.handler({ payload });
      return Promise.resolve(1);
    },
  },
});
globalThis.document = { ...on, nodeType: 9, activeElement: null, body: null };
// A row that lingers does not hold up the end of the tests.
const later = globalThis.setTimeout;
globalThis.setTimeout = (f, ms, ...rest) => {
  const t = later(f, ms, ...rest);
  return ms > 1000 ? t.unref() : t;
};
const React = (await import("react")).default;
const { createRoot } = (await import("react-dom/client")).default;
const { stateText, useJobs } = await import("../src/lib/jobs.ts");
const { useSaidHere } = await import("../src/lib/saidHere.ts");

// `act` returns when what `f` set off has been drawn and its effects have run: no clock to lose against.
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
const act = (f) => React.act(async () => void (await f()));
let strip = [];
let said;
const Strip = () => ((strip = useJobs().filter((j) => j.state !== "running").map(stateText)), null);
const Page = ({ onScreen }) => ((said = useSaidHere(onScreen)), null);
let id = 0;
const now = Date.now;
let ahead = 0;
Date.now = () => now() + ahead;

async function page() {
  ahead += 60_000;
  const root = createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
  const show = async (onScreen) => {
    await act(() => root.render([React.createElement(Strip, { key: 1 }), React.createElement(Page, { key: 2, onScreen })]));
  };
  await show(true);
  return { show, end: () => act(() => root.unmount()) };
}
const job = async (kind, outcome) => {
  await act(() => tell({ id: ++id, kind, done: 0, total: 5, item: "", over: false }));
  if (outcome) await act(() => tell({ id, kind, done: 0, total: 5, item: "", over: true, outcome }));
};

for (const first of ["event", "answer"])
  for (const [outcome, error, row] of [
    ["failed", "the file is torn", "Recolor failed: the file is torn"],
    ["cancelled", "Cancelled.", "Recolor cancelled."],
  ])
    test(`a row ${outcome} behind another page stays until the page is opened, when the ${first} comes first`, async () => {
      for (const onScreen of [true, false]) {
        const p = await page();
        await p.show(onScreen);
        await job("recolor");
        const event = () => tell({ id, kind: "recolor", done: 0, total: 5, item: "", over: true, outcome });
        const steps = [event, () => said.ended("recolor", error)];
        if (first === "answer") steps.reverse();
        for (const step of steps) await act(step);
        assert.deepEqual(strip, onScreen ? [] : [row]);
        await p.show(true);
        assert.deepEqual(strip, []);
        await p.end();
      }
    });

test("a message taken off the page unread leaves the row in the strip", async () => {
  const p = await page();
  await p.show(false);
  await job("voice_mute", "failed");
  await act(() => said.ended("voice_mute", "no"));
  await act(() => said.forget("voice_mute"));
  await p.show(true);
  assert.deepEqual(strip, ["Mute voicelines failed: no"]);
  await p.end();
});

test("the voice and recolor pages note each job's end where it shows", () => {
  const source = (f) => readFileSync(new URL(`../src/pages/${f}`, import.meta.url), "utf8");
  const voice = source("Voicelines.tsx");
  assert.match(voice, /useSaidHere\(active\)/);
  for (const kind of ["voice_open", "voice_mute", "voice_replace"]) assert.ok(voice.includes(`said.ended("${kind}", e);`), kind);
  const recolor = source("VfxRecolor.tsx");
  assert.match(recolor, /useSaidHere\(active && view === "edit" && !!file\)/);
  assert.equal(recolor.split('said.ended("recolor", e);').length - 1, 2);
});

test("a reason goes to the newest failed row, not to an overtaken one", () => {
  const failed = (id) => ({ id, kind: "animations", done: 0, total: 5, item: "", over: true, outcome: "failed" });
  const jobs = [failed(1), failed(2)].reduce((j, e) => reduce(j, e, 0), []);
  assert.deepEqual(blamed(jobs, "animations", "torn").map((j) => j.reason), [undefined, "torn"]);
});
