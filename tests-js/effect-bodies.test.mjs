import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import ts from "typescript";
import React from "react";
import { createRoot } from "react-dom/client";

// React calls whatever an effect returns as its cleanup: anything but a function or nothing
// takes the whole window down at the next run.
const src = new URL("../src/", import.meta.url);
/** Calls whose answer is a cleanup. */
const CLEANUPS = ["onPending", "stillOf"];

const safe = (x) =>
  !x ||
  ts.isVoidExpression(x) ||
  ts.isArrowFunction(x) ||
  ts.isFunctionExpression(x) ||
  ts.isIdentifier(x) ||
  (ts.isCallExpression(x) && CLEANUPS.includes(x.expression.getText()));

/** The effects of a file that may hand React something else, as `line: code`. */
function unsafe(file, text) {
  const tree = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true);
  const found = [];
  const say = (n) => found.push(`${file}:${tree.getLineAndCharacterOfPosition(n.getStart()).line + 1}: ${n.getText().split("\n")[0]}`);
  const returns = (n) => {
    if (ts.isFunctionLike(n)) return;
    if (ts.isReturnStatement(n) && !safe(n.expression)) say(n);
    ts.forEachChild(n, returns);
  };
  const walk = (n) => {
    if (ts.isCallExpression(n) && /^(React\.)?use(Layout|Insertion)?Effect$/.test(n.expression.getText())) {
      const f = n.arguments[0];
      if (!ts.isArrowFunction(f) && !ts.isFunctionExpression(f)) say(n);
      else if (ts.isBlock(f.body)) ts.forEachChild(f.body, returns);
      // A name alone is a value, not a cleanup that was meant.
      else if (ts.isIdentifier(f.body) || !safe(f.body)) say(n);
    }
    ts.forEachChild(n, walk);
  };
  walk(tree);
  return found;
}

test("no effect can hand React something that is not a cleanup", () => {
  const files = readdirSync(src, { recursive: true }).map((f) => f.replaceAll("\\", "/")).filter((f) => /\.tsx?$/.test(f));
  assert.ok(files.includes("components/GameTest.tsx"));
  assert.deepEqual(files.flatMap((f) => unsafe(f, readFileSync(new URL(f, src), "utf8"))), []);
});

test("the check catches the forms that did or could blank the window", () => {
  const bad = (code) => unsafe("x.tsx", code).length;
  assert.equal(bad('useEffect(() => said.current?.scrollIntoView({ block: "nearest" }), [note]);'), 1);
  assert.equal(bad("useEffect(() => scene.current?.lit(light), [light]);"), 1);
  assert.equal(bad("useLayoutEffect(() => { if (x) return go(); return () => stop(); }, []);"), 1);
  assert.equal(bad("useEffect(async () => {}, []); useEffect(load, []);"), 1);
  assert.equal(bad("useEffect(() => void load(), []); useEffect(() => onPending(f), []); useEffect(() => () => leave(), []);"), 0);
});

/** Runs the effect twice, as a second note does, and returns what broke. */
async function twice(effect) {
  let broke = null;
  class Catch extends React.Component {
    state = { out: false };
    static getDerivedStateFromError = () => ({ out: true });
    componentDidCatch(e) {
      broke = e;
    }
    render = () => (this.state.out ? null : this.props.children);
  }
  const Note = ({ note }) => (React.useEffect(effect, [note]), null);
  globalThis.window ??= { HTMLIFrameElement: class {} };
  globalThis.document ??= { nodeType: 9, activeElement: null, body: null, addEventListener() {}, removeEventListener() {} };
  const root = createRoot({ nodeType: 1, tagName: "DIV", ownerDocument: document, textContent: "", addEventListener() {}, removeEventListener() {} });
  // `act` returns when the render and its effects have run, however busy the machine is.
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  const quiet = console.error;
  console.error = () => {};
  for (const note of [1, 2]) {
    await React.act(async () => root.render(React.createElement(Catch, null, React.createElement(Note, { note }))));
  }
  await React.act(async () => root.unmount());
  console.error = quiet;
  return broke;
}

test("a second note does not break the Test in game panel where scrolling answers with a promise", async () => {
  // The panel's own effect, taken from its source.
  const panel = readFileSync(new URL("components/GameTest.tsx", src), "utf8");
  const body = panel.match(/useEffect\((\(\) => [^\n]*scrollIntoView[^\n]*), \[note\]\);/)[1];
  const said = { current: { scrollIntoView: () => Promise.resolve() } };
  const run = (code) => new Function("said", `return ${code.replaceAll("?.scrollIntoView", ".scrollIntoView")}`)(said);
  assert.match((await twice(run('() => said.current.scrollIntoView({ block: "nearest" })')))?.message ?? "", /is not a function/);
  assert.equal(await twice(run(body)), null);
});
