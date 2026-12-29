import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import ts from "typescript";

// The pages whose jobs can fail, and the strip, in React, without a window: what they draw is noted, and the backend is made up.
const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8").replaceAll("\r", "");
const PAGE = new URL("../src/pages/Voicelines.tsx", import.meta.url);
const STRIP = new URL("../src/components/JobBar.tsx", import.meta.url);
const OTHERS = ["pages/Extractor", "pages/Browser", "pages/Library", "components/GameTest"].map((p) => new URL(`../src/${p}.tsx`, import.meta.url));
const OURS = [PAGE, STRIP, ...OTHERS].map((u) => u.href);
let drawn = [];
// A part that sits in a file with the page it is of is drawn too.
let React;
const note = (type, props, key) => (drawn.push({ type, props }), ["Safe", "Panel"].includes(type?.name) ? React.createElement(type, { ...props, key }) : null);
globalThis.page = { note };
const JSX = `const { note } = globalThis.page; export { note as jsx, note as jsxs }; export const Fragment = "all";`;
/** Empty stand-ins for what `text` takes from a module. */
const standIn = (text, name) => {
  if (name.endsWith("/Safe")) return "export default function Safe(props) { return props.children; }";
  if (name.endsWith("/ContextMenu")) return "export const openMenu = (_, items) => (globalThis.page.menu = items); export default () => null;";
  const taken = text.split("\n").find((l) => l.startsWith("import ") && l.includes(`"${name}"`)) ?? "";
  const names = (taken.match(/\{(.*)\}/)?.[1] ?? "").split(",").map((n) => n.trim()).filter((n) => n && !n.startsWith("type ")).map((n) => n.split(" as ")[0]);
  return [...names.map((n) => `export const ${n} = ${n === "SOUND_MIME" ? '"sounds"' : "() => {}"};`), /^import \w/.test(taken) ? "export default () => null;" : ""].join("\n");
};
const data = (text) => ({ url: `data:text/javascript,${encodeURIComponent(text)}`, shortCircuit: true });
const hooks = registerHooks({
  resolve: (name, context, next) => {
    const from = context.parentURL;
    if (OURS.includes(from)) {
      if (name === "react/jsx-runtime") return data(JSX);
      if (/^lucide/.test(name) || existsSync(new URL(`${name}.tsx`, from))) return data(standIn(readFileSync(new URL(from), "utf8").replaceAll("\r", ""), name));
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
const JOBS = { voice_replace_spread: "voice_replace", pack_vpk: "pack", extractor_export: "extract", extract_entries: "extract", library_export: "export", test_in_game: "test" };
const MODEL = "models/heroes_wip/kelvin/kelvin.vmdl_c";
const FILE = { path: "sounds/one.vsnd_c", size: 1, ext: "vsnd_c", origin: "mod" };
const LAYERS = { mod_path: "C:/m_dir.vpk", game_path: null, mod_files: 1, game_files: 0 };
const REPLIES = {
  "plugin:dialog|open": "C:/out",
  "plugin:dialog|save": "C:/out/x_dir.vpk",
  extractor_open: { path: "C:/g/pak01_dir.vpk" },
  extractor_models: [{ path: MODEL, size: 1 }],
  list_dir: { folders: [], files: [FILE] },
  search_vpk: { total_files: 1, matches: 0, exts: {}, rows: [], layers: LAYERS },
  edited_paths: [],
  model_edits: [],
  texture_edits: [],
  edit_state: { edits: 0, dirty: false, undo: null, redo: null, saved: false },
  pack_unplayed: 0,
  library_scan: { dir: "C:/g/addons", paks: [{ id: "pak01", name: "pak01_dir.vpk", enabled: true, bytes: 1, modified: 0, torn: null }] },
  game_addons: { dir: "C:/g/addons", vpk: "C:/m_dir.vpk", opened: null, free: "pak02_dir.vpk", game: false, paks: [], backups: {}, asides: [], for_saves: null },
};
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
      if (name in JOBS) return event(JOBS[name], (++id, undefined)), new Promise((_, fail) => (refuse = fail));
      if (name in REPLIES) return Promise.resolve(REPLIES[name]);
      // Cancel in the strip: the job tells its end, then the command answers.
      if (name === "cancel_job") return queueMicrotask(() => (event("voice_replace", "cancelled"), refuse({ message: "Cancelled.", job: args.id }))), Promise.resolve(true);
      return new Promise(() => {});
    },
  },
});
globalThis.document = { ...on, nodeType: 9, activeElement: null, body: null };
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
React = (await import("react")).default;
const { createRoot } = (await import("react-dom/client")).default;
const { default: Voicelines } = await import(PAGE.href);
const { default: JobBar } = await import(STRIP.href);
const [{ default: Extractor }, { default: Browser }, { default: Library }, { default: GameTest }] = await Promise.all(OTHERS.map((u) => import(u.href)));
const { OnPage } = await import("../src/lib/onPage.ts");
const { holding, released, reduce } = await import("../src/lib/jobs.ts");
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

const shown = () => drawn.filter((d) => d.type === "button" || d.type === "input");
const last = (test) => shown().findLast((d) => test(d.props))?.props;
const button = (words) => last((p) => text(p.children).includes(words));
/** Clicks, without waiting for the job the click starts. */
const click = (f) => act(() => void f());
const onPage = (active, part) => React.createElement(OnPage.Provider, { key: "p", value: active }, part);
const nothing = () => {};

/** Each page with a job of its own: how it is drawn, and what a creator clicks to start the job. */
const PAGES = [
  ["Save as VPK file", "pack", "Pack", (active) => React.createElement(Voicelines, { key: "p", active, epoch: 0 }), () => click(() => button("Save as VPK file").onClick())],
  [
    "the Extractor",
    "extract",
    "Extract",
    (active) => React.createElement(Extractor, { key: "p", active }),
    async () => {
      await act(() => last((p) => p.type === "checkbox" && p.onClick && !p.checked).onChange());
      await click(() => button("Extract 1").onClick());
    },
  ],
  [
    "the files page",
    "extract",
    "Extract",
    (active) => onPage(active, React.createElement(Browser, { mod: "C:/m_dir.vpk", request: { n: 0 }, onChanged: nothing, onMoved: nothing })),
    async () => {
      const row = drawn.findLast((d) => d.props.onContextMenu && text(d.props.title ?? "").includes("one.vsnd_c")) ?? drawn.findLast((d) => d.props.onContextMenu);
      await act(() => row.props.onContextMenu({ preventDefault: nothing, clientX: 0, clientY: 0 }));
      await click(() => globalThis.page.menu.find((x) => x.label?.startsWith("Extract…")).run());
    },
  ],
  [
    "the Mod Library",
    "export",
    "Export",
    (active) => React.createElement(Library, { key: "p", active, openVpk: nothing }),
    async () => {
      await act(() => drawn.findLast((d) => d.props.onMenu).props.onMenu({ preventDefault: nothing }));
      await click(() => globalThis.page.menu.find((x) => x.label?.startsWith("Export for Mod Manager")).run());
    },
  ],
  [
    "Test in game",
    "test",
    "Test in game",
    (active) => onPage(active, React.createElement(GameTest, {})),
    async () => {
      await act(() => last((p) => p.placeholder === "Name your mod").onChange({ target: { value: "mine" } }));
      await click(() => button("Pack and start").onClick());
    },
  ],
];

for (const [n, [where, kind, name, page, begin]] of PAGES.entries())
  test(`a job of ${where} that failed stays in the strip until its page is shown`, async (t) => {
    const root = createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
    let strip = [];
    const Strip = () => {
      const from = drawn.length;
      JobBar();
      strip = drawn.slice(from);
      return null;
    };
    let turn = 0;
    const show = (active) => act(() => root.render([React.createElement(Strip, { key: "s", turn: turn++ }), page(active)]));
    const rows = () => strip.map((d) => d.props.children).filter((c) => typeof c === "string" && c.includes(" failed"));
    t.mock.timers.enable({ apis: ["setTimeout", "Date"], now: 10_000_000 * (n + 1) });
    drawn = [];
    await show(true);
    await begin();
    await show(false);
    await act(() => (event(kind, "failed"), refuse({ message: "no room", job: id })));
    const row = `${name} failed: no room`;
    assert.deepEqual(rows(), [row]);
    await act(() => t.mock.timers.tick(LINGER.failed + 1000));
    assert.deepEqual(rows(), [row], "still there after its time");
    drawn = [];
    await show(true);
    assert.ok(said("no room"), "the page says it");
    assert.deepEqual(rows(), []);
    await act(() => root.unmount());
  });

test("a part that lets go of its row leaves the other rows of that kind held", () => {
  const ev = (id, outcome) => ({ id, kind: "export", done: 0, total: 5, item: "", over: true, outcome });
  let jobs = [ev(1, "failed"), ev(2, "failed")].reduce((j, e) => reduce(j, e, 0), []);
  jobs = holding(holding(jobs, "export", "failed", 1), "export", "failed", 2);
  const left = released(jobs, [{ kind: "export", id: 1 }], 50);
  assert.deepEqual(left.map((j) => [j.held, j.endedAt]), [[undefined, 50], ["failed", 0]]);
});

test("the tile of a replaced model says the size the details say", async () => {
  const root = createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
  REPLIES.model_edits = [{ target: FILE.path, source: "C:/s_dir.vpk", model: MODEL, files: 2, bytes: 7270, missing: [] }];
  const tile = () => text(drawn.findLast((d) => d.props.className === "fcard-sub")?.props.children).trim();
  drawn = [];
  await act(() => root.render(React.createElement(Browser, { mod: "C:/m_dir.vpk", request: { n: 0 }, onChanged: nothing, onMoved: nothing })));
  await act(() => {});
  assert.equal(tile(), "7.1 KB");
  // Back to the original model.
  REPLIES.model_edits = [];
  await act(() => window.dispatchEvent(new CustomEvent("df-edits", { detail: { external: false } })));
  assert.equal(tile(), "1 B");
  await act(() => root.unmount());
});
