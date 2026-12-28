import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import ts from "typescript";

// The number fields and the details of a replaced model, in React, without a window.
const FIELD = new URL("../src/effect-edit/Controls.tsx", import.meta.url);
const INPUT = new URL("../src/components/NumberInput.tsx", import.meta.url);
const BROWSER = new URL("../src/pages/Browser.tsx", import.meta.url);
const OURS = [FIELD, INPUT, BROWSER].map((u) => u.href);
/** The parts that are drawn through; any other is left empty. */
const DRAWN = ["Num", "NumberInput", "Safe", "FileDetails", "ModelSwapCard"];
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
      const real = name.endsWith("/NumberInput");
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
