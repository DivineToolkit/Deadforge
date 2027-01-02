import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import ts from "typescript";

// Parts of the app in React, without a window: what they draw is noted, and the backend is made up.
const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8").replaceAll("\r", "");
const BROWSER = new URL("../src/pages/Browser.tsx", import.meta.url);
let words = [];
globalThis.page = { note: (_type, props) => (typeof props.children === "string" && words.push(props.children), null) };
const JSX = `const { note } = globalThis.page; export { note as jsx, note as jsxs }; export const Fragment = "all";`;
/** Empty stand-ins for what `text` takes from a module. */
const standIn = (text, name) => {
  if (name.endsWith("/PaneGrip")) return "export const usePane = () => ({ pane: { className: '', style: {} }, grip: null });";
  const taken = text.split("\n").find((l) => l.startsWith("import ") && l.includes(`"${name}"`)) ?? "";
  const names = (taken.match(/\{(.*)\}/)?.[1] ?? "").split(",").map((n) => n.trim()).filter((n) => n && !n.startsWith("type "));
  return [...names.map((n) => `export const ${n} = () => {};`), /^import \w/.test(taken) ? "export default () => null;" : ""].join("\n");
};
const data = (text) => ({ url: `data:text/javascript,${encodeURIComponent(text)}`, shortCircuit: true });
const hooks = registerHooks({
  resolve: (name, context, next) => {
    if (context.parentURL === BROWSER.href) {
      if (name.endsWith(".css")) return data("");
      if (name === "react/jsx-runtime") return data(JSX);
      if (/^lucide/.test(name) || existsSync(new URL(`${name}.tsx`, BROWSER))) return data(standIn(source("pages/Browser.tsx"), name));
    }
    return name.startsWith(".") && existsSync(new URL(`${name}.ts`, context.parentURL)) ? next(`${name}.ts`, context) : next(name, context);
  },
  load: (url, context, next) => {
    if (url.endsWith(".json")) return { format: "json", source: readFileSync(new URL(url), "utf8"), shortCircuit: true };
    if (!/\/src\/.*\.tsx?$/.test(url)) return next(url, context);
    const { outputText } = ts.transpileModule(readFileSync(new URL(url), "utf8"), { fileName: url, compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } });
    return { format: "module", source: outputText, shortCircuit: true };
  },
});

let tell;
const asked = [];
const LAYERS = { mod_path: "C:/m_dir.vpk", game_path: null, mod_files: 1, game_files: 0 };
const REPLIES = {
  search_vpk: { total_files: 1, matches: 0, exts: {}, rows: [], layers: LAYERS },
  list_dir: { folders: [], files: [] },
};
const on = { addEventListener() {}, removeEventListener() {} };
globalThis.localStorage = { getItem: () => null, setItem() {} };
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
      asked.push(name);
      return name in REPLIES ? Promise.resolve(REPLIES[name]) : new Promise(() => {});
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
const { CallError, through } = await import("../src/lib/call.ts");
const { blamed, noted, reduce, sayFailed, stateText, unsaid, useJobs } = await import("../src/lib/jobs.ts");
const { default: Safe } = await import("../src/components/Safe.tsx");
const { default: Browser } = await import(BROWSER.href);
hooks.deregister();

const act = (f) => React.act(async () => void (await f()));
const mount = () => createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });

test("recolor forgets the end it noted when another effect takes the note off the page", () => {
  assert.match(source("pages/VfxRecolor.tsx"), /async function open\(path: string\) \{(?:(?!\n  \})[\s\S])*setSaveNote\(null\);\s+said\.forget\("recolor"\);/);
});

test("a Files page that is opened again shows the mod that is still open", async () => {
  words = [];
  const root = mount();
  await act(() => root.render(React.createElement(Browser, { mod: LAYERS.mod_path, request: { n: 0 }, onChanged() {}, onMoved() {} })));
  assert.ok(!words.includes("Open a mod to look at its files"), words.join(" | "));
  assert.ok(asked.includes("search_vpk") && asked.includes("list_dir"), asked.join(" "));
  assert.ok(!asked.includes("open_vpk"));
  await act(() => root.unmount());
  assert.match(source("App.tsx"), /<Browser\s+mod=\{opened\?\.path\}/);
});

const ev = (id, outcome, kind = "extract") => ({ id, kind, done: 0, total: 5, item: "", over: !!outcome, outcome });
const run = (events) => events.reduce((jobs, e) => reduce(jobs, e, 0), []);

test("a failed command keeps the number of its job", async () => {
  const fails = through(() => Promise.reject({ message: "no room", job: 7 }));
  const e = await fails("list_dir").catch((e) => e);
  assert.deepEqual([String(e), e.job], ["no room", 7]);
  assert.equal(new CallError("x").job, null);
});

test("an answer marks its own job, not another of the same kind", () => {
  const jobs = run([ev(1), ev(2)]);
  assert.deepEqual(unsaid(jobs, "extract", "failed", 1).map((j) => j.said), ["failed", undefined]);
  assert.deepEqual(blamed(jobs, "extract", "torn", 1).map((j) => j.reason), ["torn", undefined]);
  // Its events are still to come: the others are left alone.
  assert.deepEqual([unsaid(jobs, "extract", "failed", 3), blamed(jobs, "extract", "torn", 3)], [jobs, jobs]);
});

test("a refusal answered before its events does not hide the failure of the running job", async () => {
  let strip = [];
  const Strip = () => ((strip = useJobs().filter((j) => j.state !== "running").map(stateText)), null);
  const root = mount();
  await act(() => root.render(React.createElement(Strip)));
  await act(() => tell(ev(1)));
  await act(() => sayFailed("extract", new CallError("no room", null, 2), "Could not extract"));
  await act(() => tell(ev(2, "failed")));
  assert.deepEqual(strip, []);
  await act(() => tell(ev(1, "failed")));
  assert.deepEqual(strip, ["Extract failed."]);
  // A page's own note that comes first waits for its job too.
  await act(() => noted("extract", "cancelled", new CallError("Cancelled.", null, 3)));
  await act(() => tell(ev(3, "cancelled")));
  assert.deepEqual(strip, ["Extract failed."]);
  await act(() => root.unmount());
});

const text = (x) => (Array.isArray(x) ? x.map(text).join(" ") : x?.props ? text(x.props.children) : typeof x === "string" ? x : "");

test("a failing strip or dialog is one line with a way back", () => {
  const part = new Safe({ children: "the part", line: "The list stopped working.", instead: "told" });
  part.state = Safe.getDerivedStateFromError(new Error("no"));
  const drawn = part.render();
  assert.match(text(drawn), /^ ?The list stopped working\.\s+Reopen ?/);
  assert.match(text(drawn), /told/);
  assert.doesNotMatch(text(drawn), /Your saved changes are safe/);
});

test("every strip and dialog around the pages has a boundary of its own", () => {
  const app = source("App.tsx");
  for (const part of ["SideTools", "CacheStatus", "TopBar", "JobBar", "CacheAsk", "Tour", "Welcome", "ContextMenu", "AskBox"])
    assert.match(app, new RegExp(`<Safe [^>]*line=(?:(?!</Safe>)[\\s\\S])*<${part}\\b`), part);
  // What the lines claim: closing asks, and only saved changes come back.
  assert.match(app, /close Deadforge and choose Save when it asks: only saved changes come back/);
  // A question that cannot be shown is answered with nothing done.
  assert.match(app, /instead=\{<Unasked \/>\}/);
});

test("the greeting is a screen of its own in every theme", () => {
  const css = (f) => readFileSync(new URL(`../src/${f}`, import.meta.url), "utf8");
  assert.match(css("themes.css"), /\.shell:has\(> \.welcome\) > :is\(\.backdrop, \.sidebar, \.content, \.bar\) \{ display: none; \}/);
  // No theme lets the app shine through it.
  assert.doesNotMatch(css("gmod.css") + css("skins.css"), /\.welcome \{/);
});
