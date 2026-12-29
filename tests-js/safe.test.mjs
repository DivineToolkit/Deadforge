import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { registerHooks } from "node:module";
import ts from "typescript";

const source = (p) => readFileSync(new URL("../src/" + p, import.meta.url), "utf8");
const hooks = registerHooks({
  load: (url, context, next) => {
    if (!url.endsWith("/components/Safe.tsx")) return next(url, context);
    const { outputText } = ts.transpileModule(readFileSync(new URL(url), "utf8"), { fileName: url, compilerOptions: { jsx: ts.JsxEmit.ReactJSX, module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 } });
    return { format: "module", source: outputText, shortCircuit: true };
  },
});
const { default: Safe } = await import("../src/components/Safe.tsx");
hooks.deregister();

const text = (x) => (Array.isArray(x) ? x.map(text).join(" ") : x?.props ? text(x.props.children) : typeof x === "string" ? x : "");
const button = (x) => (Array.isArray(x) ? x.map(button).find(Boolean) : x?.type === "button" ? x : x?.props ? button(x.props.children) : null);

function broken(props) {
  const part = new Safe({ children: "the part", ...props });
  part.setState = (s) => Object.assign(part.state, s);
  assert.equal(part.render(), "the part");
  part.state = Safe.getDerivedStateFromError(new TypeError("n is not a function"));
  return part;
}

test("a part that fails says so in plain words and can be opened again", () => {
  let reopened = 0;
  const part = broken({ onReopen: () => reopened++ });
  const said = text(part.render());
  assert.match(said, /This part stopped working\. Your saved changes are safe\. Reopen the page\./);
  assert.match(said, /not save are still held by the app: Save at the top keeps them\./);
  assert.match(said, /typed or set on this page without putting it into the mod is lost/);
  assert.match(said, /n is not a function/);
  button(part.render()).props.onClick();
  assert.deepEqual([part.render(), reopened], ["the part", 1]);
  assert.match(text(broken({ panel: true }).render()), /ticks in this panel start over/);
});

test("every page and the Test in game panel have their own boundary", () => {
  const app = source("App.tsx").replace(/\r\n/g, "\n");
  const boxes = app.split('<div className="page').slice(1);
  assert.ok(boxes.length >= 12);
  for (const box of boxes) assert.match(box, /^[^\n]*>\n +<Safe[ >]/, box.slice(0, 60));
  assert.match(source("components/GameTest.tsx"), /export default function GameTest\(props: Props\) \{\s+return \(\s+<Safe panel>\s+<Panel \{\.\.\.props\} \/>/);
});
