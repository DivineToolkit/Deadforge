import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import ts from "typescript";

// The page and the strip's jobs in React, without a window: what the page draws is noted, and the backend is made up.
const PAGE = new URL("../src/pages/Animations.tsx", import.meta.url);
let drawn = [];
globalThis.page = { note: (_type, props) => (drawn.push(props), null), anew: () => (drawn = []) };
const FAKES = {
  "react/jsx-runtime": `const { note } = globalThis.page; export { note as jsx, note as jsxs }; export const Fragment = "all";`,
  // Asked at every drawing of the page.
  "../lib/heroes": `const names = {}; export const useHeroNames = () => (globalThis.page.anew(), names); export const heroNames = async () => names;
    export const heroLabel = (x) => x; export const rememberedHero = () => null; export const rememberHero = () => {};`,
  "../lib/toast": `export const toast = () => {};`,
  "./animations.css": "",
  "lucide-react": `export const ${["ArrowLeft", "Check", "ExternalLink", "FileClock", "ListVideo", "Loader2", "Shuffle", "SquareStack", "TriangleAlert", "Undo2"].join(" = null, ")} = null;`,
  ...Object.fromEntries(["ClipStage", "FindBox", "HeroPick"].map((c) => [`../components/${c}`, "export default () => null;"])),
};
const hooks = registerHooks({
  resolve: (name, context, next) => {
    if (context.parentURL === PAGE.href && name in FAKES) return { url: `data:text/javascript,${encodeURIComponent(FAKES[name])}`, shortCircuit: true };
    return name.startsWith(".") && existsSync(new URL(`${name}.ts`, context.parentURL)) ? next(`${name}.ts`, context) : next(name, context);
  },
  load: (url, context, next) => {
    if (!/\/src\/.*\.tsx?$/.test(url)) return next(url, context);
    const { outputText } = ts.transpileModule(readFileSync(new URL(url), "utf8"), { fileName: url, compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } });
    return { format: "module", source: outputText, shortCircuit: true };
  },
});

let tell;
let reads = [];
/** What other commands answer. */
let answers = {};
const on = { addEventListener() {}, removeEventListener() {} };
globalThis.window = Object.assign(new EventTarget(), {
  HTMLIFrameElement: class {},
  __TAURI_INTERNALS__: {
    transformCallback: (f) => f,
    invoke: (name, args) => {
      if (name === "plugin:event|listen") return (tell = (payload) => args.handler({ payload })), Promise.resolve(1);
      if (name in answers) return Promise.resolve(answers[name](args));
      return new Promise((_, fail) => name === "anim_heroes" && reads.push(fail));
    },
  },
});
globalThis.document = { ...on, nodeType: 9, activeElement: null, body: null };
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
// A row that lingers does not hold up the end of the tests.
const later = globalThis.setTimeout;
globalThis.setTimeout = (f, ms, ...rest) => {
  const t = later(f, ms, ...rest);
  return ms > 1000 ? t.unref() : t;
};
const React = (await import("react")).default;
const { createRoot } = (await import("react-dom/client")).default;
const { stateText, useJobs } = await import("../src/lib/jobs.ts");
const { default: Animations } = await import(PAGE.href);
hooks.deregister();

/** Does `f` and waits for all that React and the backend do after it. */
const act = (f) => React.act(async () => void (await f()));
const text = (x) => (Array.isArray(x) ? x.map(text).join("") : typeof x === "string" ? x : "");

let strip = [];
const Strip = () => ((strip = useJobs().filter((j) => j.state !== "running").map(stateText)), null);
let job = 0;
const event = (id, outcome) => tell({ id, kind: "animations", done: 0, total: 5, item: "", over: !!outcome, outcome });
// Each test starts after the rows of the one before are gone.
const now = Date.now;
let ahead = 0;
Date.now = () => now() + ahead;

/** The page as it starts to read, with the job that does it. */
async function start() {
  ahead += 60_000;
  reads = [];
  const root = createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
  let epoch = 0;
  /** `null`: the page is closed. */
  const show = async (active) => {
    await act(() => root.render([React.createElement(Strip, { key: 1 }), active !== null && React.createElement(Animations, { key: 2, active, epoch })]));
  };
  await show(true);
  await act(() => event(++job));
  return {
    id: job,
    show,
    nextMod: async () => (epoch++, await show(true), await act(() => event(++job)), job),
    said: (words) => drawn.filter((p) => text(p.children).includes(words)).length,
    end: () => act(() => root.unmount()),
  };
}

/** The job's last event and the command's answer, in either order. */
async function finish(first, id, outcome, answer, error) {
  const steps = [() => event(id, outcome), () => answer(error)];
  if (first === "answer") steps.reverse();
  for (const step of steps) await act(step);
}

const TORN = { message: "the file is torn", kind: "other" };
const ENDS = [
  ["failed", "failed", TORN, "Could not read animations: the file is torn", "Read animations failed: the file is torn"],
  ["was cancelled", "cancelled", { message: "Cancelled.", kind: "cancelled" }, "Reading the animations was cancelled.", "Read animations cancelled."],
];
for (const first of ["event", "answer"]) {
  for (const [what, outcome, error, words, row] of ENDS) {
    test(`a read that ${what} is said once, on the page, when the ${first} comes first`, async () => {
      const p = await start();
      await finish(first, p.id, outcome, reads[0], error);
      assert.deepEqual([p.said(words), strip], [1, []]);
      await p.end();
    });

    test(`a read that ${what} behind another page is in the strip until the page is opened, when the ${first} comes first`, async () => {
      const p = await start();
      await p.show(false);
      await finish(first, p.id, outcome, reads[0], error);
      assert.deepEqual(strip, [row]);
      await p.show(true);
      assert.deepEqual([p.said(words), strip], [1, []]);
      await p.end();
    });

  test(`a read that ${what} stays in the strip past its time while another page is open, when the ${first} comes first`, async (t) => {
      t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: (ahead += 60_000) + now() });
      const p = await start();
      await p.show(false);
      await finish(first, p.id, outcome, reads[0], error);
      await act(() => t.mock.timers.tick(30_000));
      assert.deepEqual(strip, [row]);
      await p.show(true);
      assert.deepEqual([p.said(words), strip], [1, []]);
      await p.end();
    });
  }

  test(`the late answer of an older read leaves the newer job alone, when its ${first} comes first`, async () => {
    const p = await start();
    const next = await p.nextMod();
    await finish(first, p.id, "failed", reads[0], TORN);
    assert.equal(p.said("torn"), 0);
    await p.show(false);
    await finish("event", next, "failed", reads[1], TORN);
    assert.equal(strip.length, 2);
    await p.end();
  });
}

test("a page opened between the answer and the event says it alone", async () => {
  const p = await start();
  await p.show(false);
  await act(() => reads[0](TORN));
  await p.show(true);
  await act(() => event(p.id, "failed"));
  assert.deepEqual([p.said(ENDS[0][3]), strip], [1, []]);
  await p.end();
});

test("a read that failed after the page was closed is in the strip", async () => {
  const p = await start();
  await p.show(null);
  await finish("event", p.id, "failed", reads[0], TORN);
  assert.deepEqual(strip, [ENDS[0][4]]);
  await p.end();
});

test("a hero whose graphs cannot be read is marked in the list, and the page names the files", async () => {
  const graph = { path: "g/goo.vnmgraph_c", name: "hero_ui", edited: 0, roles: ["Menu"], helper: false, shared: [] };
  const hero = (variation, more) => ({ variation, skeleton: "", model: null, in_mod: false, ...more });
  const torn = { path: "g/ice.vnmgraph_c", why: "no DATA block" };
  answers = {
    anim_heroes: () => [hero("ice", { unread: [torn] }), hero("goo")],
    anim_graphs: ({ variation }) => (variation === "goo" ? [graph] : []),
  };
  const p = await start();
  assert.deepEqual([p.said("Could not read this hero's animations:")], [1]);
  const picker = () => drawn.find((x) => x.onPick);
  assert.deepEqual(picker().heroes, [{ id: "ice", note: "could not be read in full" }, { id: "goo", note: undefined }]);
  assert.deepEqual([p.said("g/ice.vnmgraph_c: no DATA block"), p.said("Nothing to show"), p.said("has no animation graph")], [1, 1, 0]);
  await act(() => picker().onPick("goo"));
  assert.deepEqual([p.said("Could not read"), p.said("no DATA block")], [0, 0]);
  answers = {};
  await act(() => event(p.id, "done"));
  await p.end();
});

test("a hero that plays another's menu graph is shown on its own model, a helper on the graph's", async () => {
  const graph = { path: "g/ui.vnmgraph+wizard", name: "hero_ui", edited: 0, roles: ["Menu"], helper: false, shared: [] };
  const seen = [];
  const read = async (skeleton) => {
    answers = {
      anim_heroes: () => [{ variation: "man", skeleton: "m/man.vnmskel", model: "m/man.vmdl_c", in_mod: false }],
      anim_graphs: () => [graph],
      anim_graph: () => ({ info: { skeleton, slots: [], nodes: 0 }, swaps: [], loops: [], own_pose: [], model: "m/wizard.vmdl_c" }),
      anim_clips: (asked) => (seen.push(asked), []),
    };
    const p = await start();
    answers = {};
    await act(() => event(p.id, "done"));
    await p.end();
  };
  await read("m/man.vnmskel");
  await read("m/bird.vnmskel");
  assert.deepEqual(seen, [{ skeleton: "m/man.vnmskel", model: "m/man.vmdl_c" }, { skeleton: "m/bird.vnmskel", model: "m/wizard.vmdl_c" }]);
});
