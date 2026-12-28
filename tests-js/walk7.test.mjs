import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import ts from "typescript";

// The Voicelines page and the strip in React, without a window: what they draw is noted, and the backend is made up.
const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8").replaceAll("\r", "");
const PAGE = new URL("../src/pages/Voicelines.tsx", import.meta.url);
const STRIP = new URL("../src/components/JobBar.tsx", import.meta.url);
let drawn = [];
globalThis.page = { note: (type, props) => (drawn.push({ type, props }), null) };
const JSX = `const { note } = globalThis.page; export { note as jsx, note as jsxs }; export const Fragment = "all";`;
/** Empty stand-ins for what `text` takes from a module. */
const standIn = (text, name) => {
  const taken = text.split("\n").find((l) => l.startsWith("import ") && l.includes(`"${name}"`)) ?? "";
  const names = (taken.match(/\{(.*)\}/)?.[1] ?? "").split(",").map((n) => n.trim()).filter((n) => n && !n.startsWith("type "));
  return [...names.map((n) => `export const ${n} = ${n === "SOUND_MIME" ? '"sounds"' : "() => {}"};`), /^import \w/.test(taken) ? "export default () => null;" : ""].join("\n");
};
const data = (text) => ({ url: `data:text/javascript,${encodeURIComponent(text)}`, shortCircuit: true });
const hooks = registerHooks({
  resolve: (name, context, next) => {
    const from = context.parentURL;
    if (from === PAGE.href || from === STRIP.href) {
      if (name === "react/jsx-runtime") return data(JSX);
      if (/^lucide/.test(name) || existsSync(new URL(`${name}.tsx`, from))) return data(standIn(source("pages/Voicelines.tsx"), name));
    }
    return name.startsWith(".") && existsSync(new URL(`${name}.ts`, from)) ? next(`${name}.ts`, context) : next(name, context);
  },
  load: (url, context, next) => {
    if (url.endsWith(".json")) return { format: "json", source: readFileSync(new URL(url), "utf8"), shortCircuit: true };
    if (!/\/src\/.*\.tsx?$/.test(url)) return next(url, context);
    const { outputText } = ts.transpileModule(readFileSync(new URL(url), "utf8"), { fileName: url, compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } });
    return { format: "module", source: outputText, shortCircuit: true };
  },
});

const facets = { total: 0, heroes: [], categories: [], groups: [], perspectives: [], origins: [], max_duration: 0 };
const VOICES = { facets, all_heroes: [], others: [], scope: null, detected: [] };
let tell;
let refuse;
let id = 0;
const event = (kind, outcome) => tell({ id, kind, done: 0, total: 5, item: "", over: !!outcome, outcome });
const on = { addEventListener() {}, removeEventListener() {} };
globalThis.localStorage = { getItem: () => null, setItem() {} };
globalThis.Element = class {};
globalThis.Audio = class {
  addEventListener() {}
  removeEventListener() {}
  pause() {}
};
globalThis.window = Object.assign(new EventTarget(), {
  HTMLIFrameElement: class {},
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  __TAURI_INTERNALS__: {
    transformCallback: (f) => f,
    invoke: (name, args) => {
      if (name === "plugin:event|listen") {
        if (args.event === "job") tell = (payload) => args.handler({ payload });
        return Promise.resolve(1);
      }
      if (name === "voice_open") return Promise.resolve(VOICES);
      if (name === "voice_edits") return Promise.resolve([]);
      if (name.startsWith("undo_")) return Promise.resolve(null);
      if (name === "voice_search") return Promise.resolve({ rows: [], matches: 0, touched: { also: [] } });
      if (name === "voice_replace_spread") return event("voice_replace", (++id, undefined)), new Promise((_, fail) => (refuse = fail));
      // Cancel in the strip: the job tells its end, then the command answers.
      if (name === "cancel_job") return queueMicrotask(() => (event("voice_replace", "cancelled"), refuse({ message: "Cancelled.", job: args.id }))), Promise.resolve(true);
      return new Promise(() => {});
    },
  },
});
globalThis.document = { ...on, nodeType: 9, activeElement: null, body: null };
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
const React = (await import("react")).default;
const { createRoot } = (await import("react-dom/client")).default;
const { default: Voicelines } = await import(PAGE.href);
const { default: JobBar } = await import(STRIP.href);
const { LINGER } = await import("../src/lib/jobs.ts");
const { deleteText } = await import("../src/effect-edit/changes.ts");
hooks.deregister();

const act = (f) => React.act(async () => void (await f()));

test("the delete question names a copy nothing was changed in, and the panel says what is kept", () => {
  const here = { path: "a/walk_ring.vpcf_c", changes: 1, look: false, here: true };
  const copy = { path: "a/mid.vpcf_c", changes: 0, look: false };
  assert.equal(deleteText([here, copy]), "The effect is deleted, with 1 change. A copy that only this effect starts goes too: “mid”. Undo brings everything back.");
  assert.match(source("components/Safe.tsx"), /a mod name comes back only if you had packed or exported with it\. A pack or export you had started may already have written its file/);
});
const text = (x) => (Array.isArray(x) ? x.map(text).join("") : typeof x === "string" ? x : "");
const said = (words) => drawn.some((d) => text(d.props.children).includes(words));

const ENDS = [
  ["cancelled", "Replace voicelines cancelled.", "Replacing cancelled."],
  ["failed", "Replace voicelines failed: the file is torn", "the file is torn"],
];
for (const [n, [outcome, row, words]] of ENDS.entries())
  test(`a ${outcome} voice replace stays in the strip until the Voicelines page is shown`, async (t) => {
  const root = createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
  let strip;
  const Strip = () => {
    const from = drawn.length;
    JobBar();
    strip = drawn.slice(from);
    return null;
  };
  let turn = 0;
  const show = (active) => act(() => root.render([React.createElement(Strip, { key: "s", turn: turn++ }), React.createElement(Voicelines, { key: "p", active, epoch: 0 })]));
  t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 1_000_000 * (n + 1) });
  await show(true);
  // Two files dropped on a line with two takes.
  const line = { clips: ["vo/a.vsnd_c", "vo/b.vsnd_c"] };
  const target = Object.assign(new Element(), { closest: () => ({ getAttribute: () => JSON.stringify(line) }) });
  const drop = Object.defineProperty(new Event("drop", { cancelable: true }), "target", { value: target });
  drop.dataTransfer = { types: ["sounds"], getData: () => JSON.stringify(["C:/one.mp3", "C:/two.mp3"]) };
  await act(() => window.dispatchEvent(drop));
  await show(false);
  await act(() => t.mock.timers.tick(1000));
  const rows = () => {
    drawn = [];
    return strip.filter((d) => typeof d.props.children === "string").map((d) => d.props.children);
  };
  const cancel = strip.find((d) => d.type === "button" && d.props.children === "Cancel");
  assert.ok(cancel, "the job is in the strip");
  if (outcome === "cancelled") await act(() => cancel.props.onClick());
  else await act(() => (event("voice_replace", "failed"), refuse({ message: "the file is torn", job: id })));
  assert.deepEqual(rows(), [row]);
  await act(() => t.mock.timers.tick(LINGER[outcome] + 1000));
  assert.deepEqual(rows(), [row], "still there after its time");
  drawn = [];
  await show(true);
  assert.ok(said(words), "the page says it");
  await act(() => t.mock.timers.tick(LINGER[outcome]));
  assert.deepEqual(rows(), []);
  await act(() => root.unmount());
});
