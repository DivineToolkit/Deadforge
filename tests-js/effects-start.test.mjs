import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import ts from "typescript";

// The page itself in React, without a window: what it draws is noted instead, and the backend is a small made-up one.
const PAGE = new URL("../src/pages/Effects.tsx", import.meta.url);
const drawn = {};
let api, kept;
globalThis.page = {
  note: (type, props) => ((drawn[type?.name ?? type] = props), type === "button" && page.buttons.push(props), typeof props.children === "string" && page.words.push(props.children), null),
  toast: (text) => page.told.push(text),
  api: (name) => (...args) => api[name]?.(...args) ?? new Promise(() => {}),
  memory: () => kept,
  remember: (more) => (kept = JSON.parse(JSON.stringify({ ...kept, ...more }))),
};
const FAKES = {
  "react/jsx-runtime": `const { note } = globalThis.page; export { note as jsx, note as jsxs }; export const Fragment = "all";`,
  "../lib/toast": `export const { toast } = globalThis.page;`,
  "../lib/settings": `export const { memory, remember } = globalThis.page;`,
  "../lib/heroes": `const names = {}; export const useHeroNames = () => names; export const heroCode = (x) => x;`,
};
/** Empty stand-ins for what `source` takes from a module. */
const standIn = (source, name) => {
  const taken = source.split("\n").find((l) => l.startsWith("import ") && l.includes(`"${name}"`)) ?? "";
  const names = (taken.match(/\{(.*)\}/)?.[1] ?? "").split(",").map((n) => n.trim()).filter((n) => n && !n.startsWith("type "));
  const main = taken.match(/^import (\w+)/)?.[1];
  const of = (n) => (name.endsWith("/api") ? `globalThis.page.api("${n}")` : `{ ${n}: () => {} }.${n}`);
  return [...names.map((n) => `export const ${n} = ${of(n)};`), main ? `export default ${of(main)};` : ""].join("\n");
};
const hooks = registerHooks({
  resolve: (name, context, next) => {
    if (context.parentURL === PAGE.href) {
      const isDrawn = existsSync(new URL(`${name}.tsx`, PAGE)) || /css$|\/(api|stills|toast)$|^lucide/.test(name);
      const text = FAKES[name] ?? (isDrawn ? standIn(readFileSync(PAGE, "utf8").replaceAll("\r", ""), name) : null);
      if (text != null) return { url: `data:text/javascript,${encodeURIComponent(text)}`, shortCircuit: true };
    }
    return name.startsWith(".") && existsSync(new URL(`${name}.ts`, context.parentURL)) ? next(`${name}.ts`, context) : next(name, context);
  },
  load: (url, context, next) => {
    if (!/\/src\/.*\.tsx?$/.test(url)) return next(url, context);
    const { outputText } = ts.transpileModule(readFileSync(new URL(url), "utf8"), { compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } });
    return { format: "module", source: outputText, shortCircuit: true };
  },
});
const on = { addEventListener() {}, removeEventListener() {} };
globalThis.window = Object.assign(new EventTarget(), { HTMLIFrameElement: class {} });
globalThis.document = { ...on, nodeType: 9, activeElement: null, body: null };
const React = (await import("react")).default;
const { createRoot } = (await import("react-dom/client")).default;
const { default: Effects } = await import(PAGE.href);
hooks.deregister();

const node = (path, children = []) => ({ path, found: true, disabled: false, end_cap: false, draws: ["C_OP_RenderSprites"], children, uses: [], uses_fault: null });
const TREES = { trail: node("trail", [node("blob", [node("sound")])]), sound: node("sound"), other: node("other") };
const FILES = Object.keys({ ...TREES, blob: 0 });
const row = (path, children) => ({ path, classes: [], children, plays: "alike", look: { kinds: [] }, uses: [], alike: FILES.indexOf(path) });
const INDEX = { classes: [], uses: [], files: FILES.map((p) => row(p, { trail: [3], blob: [1] }[p] ?? [])) };
const settle = async () => {
  for (let i = 0; i < 30; i++) await new Promise((r) => setTimeout(r, 1));
};

/** Effects that were deleted or undone. */
const away = new Set();
const there = (path) => (away.has(path) ? Promise.reject(`io error: not in archive: ${path}`) : path);
const edit = async () => (window.dispatchEvent(new Event("df-edits")), await settle());

/** The page of an app that starts anew; `learn` lets the index of all effects come. */
async function start(memory) {
  for (const k of Object.keys(drawn)) delete drawn[k];
  kept = memory;
  away.clear();
  Object.assign(page, { told: [], words: [], buttons: [] });
  let learn;
  const index = new Promise((r) => (learn = () => r(INDEX)));
  const played = [];
  const none = Object.fromEntries("renderers lists points models textures children system unproven missing lowered shared".split(" ").map((k) => [k, []]));
  const info = (path, part) => (played.push([path, ...(part ?? [])].join(" ")), { ...none, table: {}, counts: {}, path, session: played.length, ...(part && { members: [] }) });
  api = {
    listEffects: async () => ({ game_files: FILES.filter((p) => !away.has(p)), mod_files: [], changed: [] }),
    listAbilities: async () => [{ code: "a", name: "A", heroes: [], effects: ["other"] }],
    readTree: async (path) => TREES[await there(path)] ?? Promise.reject(new Error("not there")),
    openEffect: async (path) => info(await there(path)),
    openTogether: async (path, _inexact, _by, _hero, part) => info(await there(path), part ?? []),
    closeEffect: async () => {},
    indexReads: async () => () => {},
    indexEffects: () => index,
  };
  const root = createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
  const show = async (epoch) => (root.render(React.createElement(Effects, { active: true, epoch })), await settle());
  await show(0);
  /** What is on the page now. */
  const now = async () => {
    for (const k of Object.keys(drawn)) delete drawn[k];
    page.words.length = 0;
    await show(0);
    return { isOpen: "EffectActions" in drawn, words: page.words.join(" ") };
  };
  return { now, played, show, learn: async () => (learn(), await settle()), end: async () => (root.unmount(), await settle()), seen: () => [drawn.EffectActions?.root.path, drawn.EffectActions?.node.path] };
}

for (const [what, happens] of [
  ["the last mod opens after it", (p) => p.show(1)],
  ["saved changes come back after it", async () => (window.dispatchEvent(new Event("df-edits")), await settle())],
  ["nothing else happens", () => {}],
])
  test(`an emitter from the last time is inside its effect once all effects are read, when ${what}`, async () => {
    const p = await start({ effect: "sound" });
    assert.deepEqual(p.seen(), ["sound", "sound"]);
    await happens(p);
    await p.learn();
    assert.deepEqual([p.seen(), p.played.at(-1)], [["trail", "sound"], "trail 0 0"]);
    assert.deepEqual(kept, { effect: "sound", within: "trail" });
    await p.end();
  });

test("the effect it was in is kept, so it opens there before all effects are read", async () => {
  const p = await start({ effect: "sound", within: "trail" });
  await p.show(1);
  assert.deepEqual([p.seen(), p.played[0]], [["trail", "sound"], "trail 0 0"]);
  const before = p.played.length;
  await p.learn();
  assert.equal(p.played.length, before, "and not once more");
  drawn.EffectList.onPick("other");
  await settle();
  assert.deepEqual(kept, { effect: "other" });
  await p.end();
});

test("an effect it is no longer in, or that is gone, does not keep it from opening", async () => {
  for (const within of ["other", "gone"]) {
    const p = await start({ effect: "sound", within });
    assert.deepEqual(p.seen(), ["sound", "sound"]);
    await p.show(1);
    await p.learn();
    assert.deepEqual(p.seen(), ["trail", "sound"]);
    await p.end();
  }
});

test("an undo that takes the open effect away closes it, in plain words", async () => {
  const p = await start({ effect: "other" });
  assert.equal((await p.now()).isOpen, true);
  away.add("other");
  await edit();
  const { isOpen, words } = await p.now();
  assert.deepEqual([isOpen, page.told.length], [false, 1]);
  assert.match(page.told[0], /has “other” now/);
  assert.match(words, /Pick an effect on the left/);
  assert.doesNotMatch(words + page.told, /io error/);
  // It can be opened again once a redo brings it back.
  away.clear();
  await edit();
  drawn.EffectList.onPick("other");
  await settle();
  assert.equal((await p.now()).isOpen, true);
  await p.end();
});

test("an effect that is gone when it is clicked says so in plain words", async () => {
  const p = await start({});
  away.add("sound").add("trail");
  drawn.EffectList.onPick("sound");
  await settle();
  const { isOpen, words } = await p.now();
  assert.equal(isOpen, false);
  assert.match(words, /Neither the game nor your mod has “sound” now/);
  assert.doesNotMatch(words, /io error/);
  // An undo brings it back while the page still says that.
  away.clear();
  await edit();
  assert.equal((await p.now()).isOpen, true);
  await p.end();
});

for (const [how, mode] of [["alone", { inside: false }], ["inside its effect", { inside: true }], ["with what it starts", { inside: false, together: true }]])
  test(`a system picked in the list of an effect, ${how}, is open again after a restart`, async () => {
    const first = await start({ effect: "trail" });
    drawn.EffectTree.open([0]);
    await settle();
    if (mode.inside || mode.together) {
      const { onClick } = page.buttons.findLast((b) => (mode.inside ? /starts it in the game/ : /everything it starts/).test(b.title ?? ""));
      onClick();
      await settle();
    }
    const [saw, played] = [first.seen(), first.played.at(-1)];
    assert.deepEqual(saw, ["trail", "blob"]);
    await first.end();
    for (const early of [true, false]) {
      const p = await start(kept);
      if (early) await p.show(1);
      await p.learn();
      assert.deepEqual([p.seen(), p.played.at(-1)], [saw, played]);
      // The effect itself, when it is what is picked.
      drawn.EffectList.onPick("trail");
      await settle();
      assert.deepEqual(p.seen(), ["trail", "trail"]);
      await p.end();
      kept = { effect: "trail", system: { place: [0], path: "blob", together: !!mode.together, inside: mode.inside } };
    }
  });

test("a system the effect does not start any more leaves the effect open", async () => {
  const p = await start({ effect: "trail", system: { place: [3], path: "gone", together: false, inside: false } });
  assert.deepEqual(p.seen(), ["trail", "trail"]);
  await p.end();
});
