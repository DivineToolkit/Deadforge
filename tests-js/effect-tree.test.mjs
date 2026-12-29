import test from "node:test";
import assert from "node:assert/strict";
import { ALL_SHOWN, allShown, isShown, placeKey, toggled } from "../src/effects/shown.ts";
import { isKind, leftOut, namesClass, placeIn, readIndex, rowsOf, takenAt, waysUp, wayTo } from "../src/effects/tree.ts";

const node = (path, children = [], more = {}) => ({ path, found: true, disabled: false, end_cap: false, delay: 0, counts: {}, draws: [], plays: "fully", children, ...more });
const root = node("a", [node("b", [node("c"), node("d", [node("g", [], { end_cap: true })], { end_cap: true })]), node("e", [node("f")], { disabled: true })]);

test("every system has its way down", () => {
  assert.deepEqual(rowsOf(root).map((r) => [r.node.path, placeKey(r.place)]), [["a", ""], ["b", "0"], ["c", "0/0"], ["d", "0/1"], ["g", "0/1/0"], ["e", "1"], ["f", "1/0"]]);
  assert.deepEqual(wayTo(root, [0, 1]).map((n) => n.path), ["a", "b", "d"]);
  assert.deepEqual(wayTo(root, [7]).map((n) => n.path), ["a"], "the file changed and lost a child");
  assert.deepEqual([[], [0, 0], [0, 1], [1, 0]].map((p) => leftOut(root, p)), [null, null, null, "turned off in the file"]);
  assert.match(leftOut(root, [0, 1, 0]), /never starts it/);
});

test("hiding and soloing count for everything below", () => {
  assert.ok(isShown(ALL_SHOWN, "") && allShown(ALL_SHOWN));
  const hidden = toggled(ALL_SHOWN, "hidden", "0");
  assert.deepEqual(["", "0", "0/1", "01", "1"].map((k) => isShown(hidden, k)), [true, false, false, true, true]);
  const solo = toggled(ALL_SHOWN, "solo", "0/1");
  assert.deepEqual(["", "0", "0/1", "0/1/3", "0/10"].map((k) => isShown(solo, k)), [false, false, true, true, false]);
  assert.equal(isShown(toggled(solo, "hidden", "0/1/3"), "0/1/3"), false, "hidden wins");
  assert.equal(isShown(toggled(ALL_SHOWN, "hidden", ""), "1/2"), false);
  assert.ok(allShown(toggled(hidden, "hidden", "0")));
});

test("the index says who starts an effect and what it is made of", () => {
  const known = readIndex({
    classes: ["C_OP_RenderSprites", "C_OP_PositionLock", "C_OP_RenderRopes"],
    uses: ["a.vtex", "b.vtex"],
    files: [
      { path: "p", classes: [], children: [1, 1, 2], plays: "partly", look: { kinds: [] }, uses: [], alike: 0, named: true, homes: [], unnamed: false },
      { path: "x", classes: [0, 1], children: [], plays: "fully", look: { kinds: ["sprites"], uses: [] }, uses: [1], alike: 1, named: false, homes: [0], unnamed: true },
      { path: "y", classes: [0, 2], children: [2], plays: "partly", look: { kinds: ["ropes"] }, uses: [], alike: 1, named: false, homes: [0], unnamed: false },
    ],
  });
  assert.deepEqual(known.get("x"), { classes: ["C_OP_RenderSprites", "C_OP_PositionLock"], plays: "fully", parents: ["p"], look: { kinds: ["sprites"], uses: ["b.vtex"] }, alike: "x", named: false, homes: ["p"], unnamed: true, shows: "x" });
  assert.equal(known.get("p").shows, "x");
  assert.deepEqual([known.get("y").parents, known.get("y").alike], [["p"], "x"], "not itself");
  const kinds = (p) => ["sprites", "ropes", "trails", "models", "starts"].filter((k) => isKind(known.get(p).classes, k));
  assert.deepEqual([kinds("p"), kinds("x"), kinds("y")], [["starts"], ["sprites"], ["ropes"]]);
});

test("a class is found by its full name or its short one", () => {
  const own = ["C_OP_PositionLock"];
  assert.deepEqual(["c_op_positionlock", "c_op_position", "positionlock", "position", "lock"].map((w) => namesClass(w, own)), [true, true, true, false, false]);
});

test("a taken emitter knows all that starts it", () => {
  assert.deepEqual(takenAt(root, [0, 0]), { path: "c", ways: [["b", "a"]] });
  assert.deepEqual(takenAt(root, []), { path: "a", ways: [] });
});

test("one from the library knows every way up", () => {
  const all = { kid: ["mid", "side"], twin: ["far"], mid: ["top", "loop"], side: ["cast"], loop: ["mid"], cast: ["set"], top: [], set: [], far: [] };
  const known = new Map(Object.entries(all).map(([p, parents]) => [p, { classes: [], plays: "fully", parents, named: p === "cast" }]));
  const ways = waysUp(["kid", "twin"], known);
  assert.deepEqual(ways, [["side", "cast"], ["mid", "top"], ["mid", "loop"], ["side", "cast", "set"], ["far"]], "what a script names first");
  assert.deepEqual([waysUp(["top"], known), waysUp(["kid"], null)], [[], []]);
  known.set("spark", { classes: [], plays: "fully", parents: Array.from({ length: 500 }, (_, i) => `e${i}`) });
  assert.equal(waysUp(["spark"], known).length, 40);
});

test("an effect is found below another", () => {
  assert.deepEqual(["c", "a", "f", "d", "x"].map((p) => placeIn(root, p)), [[0, 0], null, null, null, null], "not itself, nor what is off or waits for the end");
});
