import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import ts from "typescript";

// The number fields and the details of a replaced model, in React, without a window.
const FIELD = new URL("../src/effect-edit/Controls.tsx", import.meta.url);
const INPUT = new URL("../src/components/NumberInput.tsx", import.meta.url);
const BROWSER = new URL("../src/pages/Browser.tsx", import.meta.url);
const [TAKING, CAST, POINTS, LIST] = ["components/NumberField", "effects/CastField", "effects/EffectPoints", "effects/EffectList"].map((n) => new URL(`../src/${n}.tsx`, import.meta.url));
const OURS = [FIELD, INPUT, BROWSER, TAKING, CAST, POINTS, LIST].map((u) => u.href);
/** The parts that are drawn through; any other is left empty. */
const DRAWN = ["Num", "NumberInput", "Safe", "FileDetails", "ModelSwapCard", "NumberField", "PointFields", "Axis"];
let drawn = [];
let React;
/** Only the parts: there is nothing to put text into. A list is kept in one place, by its keys. */
const parts = (x) => (Array.isArray(x) ? x.map(parts) : typeof x === "object" ? x : null);
// Elements are noted and their children drawn without them.
const note = (type, props, key) => {
  if (typeof type === "function" && DRAWN.includes(type.name)) return React.createElement(type, { ...props, key });
  drawn.push({ type, props });
  const inside = [props.children].flat(1).map(parts);
  return React.createElement(React.Fragment, { key }, ...inside);
};
globalThis.page = { note };
const JSX = `const { note } = globalThis.page; export { note as jsx, note as jsxs }; export const Fragment = "all";`;
const standIn = (text, name) => {
  if (name.endsWith("/PaneGrip")) return "export const usePane = () => ({ pane: { className: '', style: {} }, grip: null });";
  if (name.endsWith("/Safe")) return "export default function Safe(props) { return props.children; }";
  const taken = text.split("\n").find((l) => l.startsWith("import ") && l.includes(`"${name}"`)) ?? "";
  const names = (taken.match(/\{(.*)\}/)?.[1] ?? "").split(",").map((n) => n.trim()).filter((n) => n && !n.startsWith("type ")).map((n) => n.split(" as ")[0]);
  return [...names.map((n) => `export const ${n} = () => null;`), /^import \w/.test(taken) ? "export default () => null;" : ""].join("\n");
};
const data = (text) => ({ url: `data:text/javascript,${encodeURIComponent(text)}`, shortCircuit: true });
const hooks = registerHooks({
  resolve: (name, context, next) => {
    const from = context.parentURL;
    if (OURS.includes(from)) {
      if (name === "react/jsx-runtime") return data(JSX);
      const real = /\/Number(Input|Field)$/.test(name);
      if (!real && (/^lucide/.test(name) || existsSync(new URL(`${name}.tsx`, from)))) return data(standIn(readFileSync(new URL(from), "utf8").replaceAll("\r", ""), name));
      if (real) return next(`${name}.tsx`, context);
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

const MODEL = "models/heroes_wip/kelvin/kelvin.vmdl_c";
const REPLIES = {
  list_dir: { folders: [], files: [{ path: MODEL, size: 236134, ext: "vmdl_c", origin: "mod" }] },
  search_vpk: { total_files: 1, matches: 0, exts: {}, rows: [], layers: { mod_path: "C:/m_dir.vpk", game_path: null, mod_files: 1, game_files: 0 } },
  edited_paths: [],
  texture_edits: [],
  model_edits: [{ target: MODEL, source: "C:/s_dir.vpk", model: MODEL, files: 2, bytes: 7270, missing: [] }],
};
const on = { addEventListener() {}, removeEventListener() {} };
globalThis.localStorage = { getItem: () => null, setItem() {} };
globalThis.window = Object.assign(new EventTarget(), {
  HTMLIFrameElement: class {},
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
  __TAURI_INTERNALS__: {
    transformCallback: (f) => f,
    invoke: (name) => (name === "plugin:event|listen" ? Promise.resolve(1) : name in REPLIES ? Promise.resolve(REPLIES[name]) : new Promise(() => {})),
  },
});
globalThis.document = { ...on, nodeType: 9, activeElement: null, body: null };
globalThis.IS_REACT_ACT_ENVIRONMENT = true;
React = (await import("react")).default;
const { createRoot } = (await import("react-dom/client")).default;
const { Num } = await import(FIELD.href);
const { default: NumberInput } = await import(INPUT.href);
const { default: Browser } = await import(BROWSER.href);
const { default: CastField } = await import(CAST.href);
const { default: EffectPoints } = await import(POINTS.href);
const { default: EffectList } = await import(LIST.href);
hooks.deregister();

const act = (f) => React.act(async () => void (await f()));
const root = () => createRoot({ ...on, nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "" });
const field = () => drawn.findLast((d) => d.type === "input" && d.props.role === "spinbutton").props;
const type = (text) => act(() => field().onChange({ target: { value: text } }));
const press = (key) => act(() => field().onKeyDown({ key, currentTarget: { value: String(field().value) }, preventDefault() {} }));
const leave = () => act(() => field().onBlur({}));

/** A setting of the editor that holds what is put into it. */
async function setting(start, more = {}) {
  const put = [];
  const Held = () => {
    const [value, setValue] = React.useState(start);
    return React.createElement(Num, { label: "n", value, set: (v) => (put.push(v), setValue(v)), ...more });
  };
  const at = root();
  await act(() => at.render(React.createElement(Held)));
  return { put, done: () => act(() => at.unmount()) };
}

test("a setting reads thousands as the app writes them, when Enter is pressed or it is left", async () => {
  const cases = [["1,000", 1000], ["12,000", 12000], ["1,234", 1234], ["1,234.5", 1234.5], ["1,234,567", 1234567], ["0,55", 0.55], ["0,123", 0.123]];
  for (const [text, value] of cases)
    for (const end of [() => press("Enter"), leave]) {
      const s = await setting(5);
      await type(text);
      assert.deepEqual(s.put, [], "nothing goes in while typing");
      assert.equal(field().value, text, "the text is not rewritten, so the cursor stays");
      await end();
      assert.deepEqual(s.put, [value], text);
      assert.equal(String(field().value), String(value));
      await s.done();
    }
});

test("a comma typed in the middle of a number stays where it was typed", async () => {
  const s = await setting(15);
  await type("1,5");
  assert.equal(field().value, "1,5");
  await type("1,25");
  assert.equal(field().value, "1,25");
  await press("Enter");
  assert.deepEqual(s.put, [1.25]);
  await s.done();
});

test("an arrow key steps the number and puts it into the effect", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const s = await setting(2);
  await press("ArrowUp");
  assert.equal(field().value, "3");
  assert.deepEqual(s.put, []);
  await act(() => t.mock.timers.tick(250));
  assert.deepEqual(s.put, [3]);
  await type("1,000");
  await press("ArrowDown");
  await act(() => t.mock.timers.tick(250));
  assert.deepEqual(s.put, [3, 999]);
  await s.done();
});

test("a field that takes its value at once keeps the typed text while the number is rounded", async () => {
  let set;
  let cast;
  const Cast = () => {
    const [value, setValue] = React.useState(5);
    cast = value;
    set = setValue;
    const onText = (text) => {
      const n = Math.round(Number(text));
      if (n >= 1 && n <= 9999) setValue(n);
    };
    return React.createElement(NumberInput, { value, onText });
  };
  const at = root();
  await act(() => at.render(React.createElement(Cast)));
  for (const text of ["1", "1,", "1,2", "1,23", "1,234"]) {
    await type(text);
    assert.equal(field().value, text);
  }
  assert.equal(cast, 1234);
  // Another value from outside, such as the button beside the field.
  await act(() => set(7));
  assert.equal(field().value, 7);
  await act(() => at.unmount());
});

test("the details of a replaced model say its new size", async () => {
  const at = root();
  const nothing = () => {};
  await act(() => at.render(React.createElement(Browser, { mod: "C:/m_dir.vpk", request: { n: 0 }, onChanged: nothing, onMoved: nothing })));
  await act(() => {});
  drawn = [];
  const tile = () => drawn.findLast((d) => d.props.onDoubleClick)?.props;
  if (!tile()) await act(() => window.dispatchEvent(new CustomEvent("df-edits", { detail: { external: false } })));
  await act(() => tile().onClick());
  await act(() => {});
  const head = drawn.findLast((d) => d.type === "span" && d.props.className === "muted" && "title" in d.props);
  assert.equal(head.props.children, "7.1 KB");
  await act(() => at.unmount());
});

/** What a field of the Effects page tells, with the page holding the value. */
async function told(start, draw) {
  const put = [];
  let set;
  const Held = () => {
    const [value, setValue] = React.useState(start);
    set = setValue;
    return draw(value, (v) => (put.push(v), setValue(v)));
  };
  const at = root();
  await act(() => at.render(React.createElement(Held)));
  return { put, outside: (v) => act(() => set(v)), done: () => act(() => at.unmount()) };
}
const cast = () => told(5, (value, set) => React.createElement(CastField, { value, disabled: false, set }));
const stand = { point: 0, at: [0, 0, 0], start: [0, 0, 0], classes: [], is_place: true, is_value: false, from: null, attach: null, hint: null };
const point = () => told({}, (hand, setHand) => React.createElement(EffectPoints, { info: { stand, points: [] }, hand, setHand }));

test("a cast, a seed and a control point count once the typed number is done", async () => {
  // The last field drawn is the z of the point.
  for (const [open, of] of [[cast, (n) => n], [point, (n) => ({ 0: [0, 0, n] })]])
    for (const end of [() => press("Enter"), leave]) {
      const f = await open();
      for (const text of ["1", "1,", "1,2", "1,23", "1,234"]) {
        await type(text);
        assert.equal(field().value, text);
      }
      assert.deepEqual(f.put, [], "nothing counts while typing");
      await end();
      assert.deepEqual([f.put, String(field().value)], [[of(1234)], "1234"]);
      await leave();
      assert.equal(f.put.length, 1, "and not once more");
      await press("ArrowUp");
      assert.deepEqual(f.put.at(-1), of(1235));
      await f.done();
    }
});

test("what is no cast is not taken, and neither is a text that Escape or another value ends", async () => {
  const f = await cast();
  for (const text of ["", " ", "abc"]) {
    await type(text);
    await leave();
    assert.deepEqual([f.put, String(field().value)], [[], "5"], text);
  }
  await type("7");
  await press("Escape");
  await leave();
  assert.deepEqual([f.put, String(field().value)], [[], "5"]);
  await type("7");
  await f.outside(9);
  assert.equal(String(field().value), "9");
  await leave();
  assert.deepEqual(f.put, []);
  await f.done();
});

test("a cast takes every number of the game, and the nearest one of any other", async () => {
  const f = await cast();
  for (const [text, takes] of [["10,000", 10000], ["4294967295", 4294967295], ["0", 1], ["4,294,967,296", 4294967295], ["-3", 1], ["1e99", 4294967295]]) {
    await type(text);
    await leave();
    assert.deepEqual([f.put.at(-1), String(field().value)], [takes, String(takes)], text);
  }
  await press("ArrowUp");
  assert.deepEqual([f.put.length, String(field().value)], [6, "4294967295"], "there is none after the last");
  await press("ArrowDown");
  assert.equal(f.put.at(-1), 4294967294);
  await f.done();
});

test("the list says how many tests of the developers it leaves out", async () => {
  globalThis.ResizeObserver = class { observe() {} disconnect() {} };
  const files = ["particles/a.vpcf_c", "particles/a_test.vpcf_c", "particles/b_test.vpcf_c"].map((path) => ({ path, mod: false }));
  const grades = { of: new Map(), step: 0, isRunning: false, fault: null, subscribe: () => () => {}, time: () => null };
  const at = root();
  drawn = [];
  await act(() => at.render(React.createElement(EffectList, { files, picked: null, onPick() {}, search: "", setSearch() {}, known: new Map(), indexFault: null, read: null, abilities: [], heroes: {}, grades, grade: null, library() {}, make() {} })));
  await act(() => drawn.findLast((d) => d.type === "button" && "aria-expanded" in d.props).props.onClick());
  const box = drawn.findLast((d) => d.type === "label" && /tests of the developers/.test(d.props.title ?? "")).props;
  assert.match(box.title, /^Also lists 2 tests/);
  assert.match([box.children].flat(2).join(""), /Show the developers' tests too \(2\)$/);
  await act(() => at.unmount());
});

test("the list marks what nothing in the game's files names, beside its grade", async () => {
  globalThis.ResizeObserver = class { observe() {} disconnect() {} };
  const files = ["particles/a.vpcf_c", "particles/b.vpcf_c"].map((path) => ({ path, mod: false }));
  const known = new Map(files.map(({ path }, i) => [path, { classes: [], plays: "alike", parents: [], homes: [], unnamed: !i }]));
  const grades = { of: new Map(files.map((f) => [f.path, "exact"])), step: 0, isRunning: false, fault: null, subscribe: () => () => {}, time: () => null };
  const at = root();
  drawn = [];
  await act(() => at.render(React.createElement(EffectList, { files, picked: null, onPick() {}, search: "", setSearch() {}, known, indexFault: null, read: null, abilities: [], heroes: {}, grades, grade: null, library() {}, make() {} })));
  await act(() => drawn.findLast((d) => d.type === "button" && "aria-expanded" in d.props).props.onClick());
  const text = (d) => [d.props.children].flat(9).join("");
  const tags = drawn.filter((d) => d.type === "span" && d.props.className === "tag");
  assert.deepEqual([...new Set(tags.map(text))], ["not named"]);
  assert.match(tags[0].props.title, /^Nothing in the game's files names it: .* does not prove/);
  const options = drawn.filter((d) => d.type === "option").map(text);
  assert.ok(options.includes("Exact (2)"), "the grades count it as before");
  assert.ok(options.includes("Not named by the game (1)"), options.join());
  assert.ok(drawn.some((d) => d.type === "span" && text(d) === "1 of them not named"));
  await act(() => at.unmount());
});

test("how many are not named is not said before the index knows them all", async () => {
  globalThis.ResizeObserver = class { observe() {} disconnect() {} };
  const files = ["particles/a.vpcf_c", "particles/b.vpcf_c"].map((path) => ({ path, mod: false }));
  const grades = { of: new Map(), step: 0, isRunning: false, fault: null, subscribe: () => () => {}, time: () => null };
  const index = (some, unnamed) => new Map(some.map(({ path }) => [path, { classes: [], plays: "alike", parents: [], homes: [], unnamed }]));
  const text = (d) => [d.props.children].flat(9).filter((c) => c !== false).join("");
  const said = async (known) => {
    const at = root();
    drawn = [];
    await act(() => at.render(React.createElement(EffectList, { files, picked: null, onPick() {}, search: "", setSearch() {}, known, indexFault: null, read: null, abilities: [], heroes: {}, grades, grade: null, library() {}, make() {} })));
    await act(() => drawn.findLast((d) => d.type === "button" && "aria-expanded" in d.props).props.onClick());
    const option = drawn.findLast((d) => d.type === "option" && d.props.value === "unnamed");
    const select = drawn.findLast((d) => d.type === "select" && d.props["aria-label"] === "Whether the game names it");
    await act(() => at.unmount());
    return [text(option), select.props.disabled];
  };
  for (const known of [null, new Map(), index(files.slice(1), false)]) assert.deepEqual(await said(known), ["Not named by the game", true]);
  assert.deepEqual(await said(index(files, true)), ["Not named by the game (2)", false]);
  assert.deepEqual(await said(index(files, false)), ["Not named by the game (0)", false], "a count of none is one too");
});

test("every count of the list is of what it shows, with a search too", async () => {
  globalThis.ResizeObserver = class { observe() {} disconnect() {} };
  const files = ["particles/a.vpcf_c", "particles/b.vpcf_c", "particles/b_two.vpcf_c", "particles/b_test.vpcf_c"].map((path) => ({ path, mod: false }));
  const known = new Map(files.map(({ path }) => [path, { classes: [], plays: "alike", parents: [], homes: [], unnamed: path !== "particles/b.vpcf_c" }]));
  const grades = { of: new Map(files.map((f) => [f.path, "exact"])), step: 0, isRunning: false, fault: null, subscribe: () => () => {}, time: () => null };
  const text = (d) => [d.props.children].flat(9).join("");
  const said = async (search) => {
    const at = root();
    drawn = [];
    await act(() => at.render(React.createElement(EffectList, { files, picked: null, onPick() {}, search, setSearch() {}, known, indexFault: null, read: null, abilities: [], heroes: {}, grades, grade: null, library() {}, make() {} })));
    const { onClick } = drawn.findLast((d) => d.type === "button" && "aria-expanded" in d.props).props;
    drawn = [];
    await act(() => onClick());
    const all = drawn.filter((d) => ["span", "option"].includes(d.type)).map(text).filter((s) => /effects?( found)?$|of them|^Exact|^Not named by/.test(s));
    await act(() => at.unmount());
    return [...new Set(all)];
  };
  assert.deepEqual(await said(""), ["Not named by the game (2)", "Exact (3)", "3 effects", "2 of them not named"], "without the test of the developers");
  assert.deepEqual(await said("b"), ["Not named by the game (2)", "Exact (3)", "3 effects found", "2 of them not named"]);
  assert.deepEqual(await said("b_test"), ["Not named by the game (1)", "Exact (1)", "1 effect found", "1 of them not named"]);
});
