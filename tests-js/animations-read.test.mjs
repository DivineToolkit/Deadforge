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
  "../components/GameTest": `export default () => null;`,
};
const hooks = registerHooks({
  resolve: (name, context, next) => {
    if (context.parentURL === PAGE.href && FAKES[name]) return { url: `data:text/javascript,${encodeURIComponent(FAKES[name])}`, shortCircuit: true };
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
const on = { addEventListener() {}, removeEventListener() {} };
globalThis.window = Object.assign(new EventTarget(), {
  HTMLIFrameElement: class {},
  __TAURI_INTERNALS__: {
    transformCallback: (f) => f,
    invoke: (name, args) => {
      if (name === "plugin:event|listen") return (tell = (payload) => args.handler({ payload })), Promise.resolve(1);
      return new Promise((_, fail) => name === "anim_heroes" && reads.push(fail));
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
const { default: Animations } = await import(PAGE.href);
hooks.deregister();

const settle = async () => {
  for (let i = 0; i < 30; i++) await new Promise((r) => setTimeout(r, 1));
};
const text = (x) => (Array.isArray(x) ? x.map(text).join("") : typeof x === "string" ? x : "");
const count = (all, what) => all.filter((x) => x.includes(what)).length;

let strip = [];
const Strip = () => ((strip = useJobs().map(stateText)), null);
let job = 0;
const event = (id, outcome) => tell({ id, kind: "animations", done: 0, total: 5, item: "", over: !!outcome, outcome });

/** The page as it starts to read, with the job that does it. */
async function start() {
  reads = [];
  const root = createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
  const show = async (epoch) => {
    root.render([React.createElement(Strip, { key: 1 }), React.createElement(Animations, { key: 2, active: true, epoch })]);
    await settle();
    event(++job);
    return job;
  };
  return { id: await show(0), show, said: () => drawn.map((p) => text(p.children)), end: async () => (root.unmount(), await settle()) };
}

const TORN = { message: "the file is torn", kind: "other" };
const ENDS = [
  ["failed", "failed", TORN, "Could not read animations: the file is torn"],
  ["was cancelled", "cancelled", { message: "Cancelled.", kind: "cancelled" }, "Reading the animations was cancelled."],
];
for (const [what, outcome, error, words] of ENDS)
  for (const first of ["event", "answer"])
    test(`a read that ${what} is said once, on the page, when the ${first} comes first`, async () => {
      const p = await start();
      const steps = [() => event(p.id, outcome), () => reads[0](error)];
      if (first === "answer") steps.reverse();
      for (const step of steps) {
        step();
        await settle();
      }
      assert.equal(count(p.said(), words), 1);
      assert.deepEqual(strip, []);
      await p.end();
    });

test("a failed read of the last mod is said nowhere", async () => {
  const p = await start();
  const next = await p.show(1);
  event(p.id, "failed");
  reads[0](TORN);
  await settle();
  assert.deepEqual([count(p.said(), "torn"), count(strip, "failed")], [0, 0]);
  event(next, "done");
  await p.end();
});
