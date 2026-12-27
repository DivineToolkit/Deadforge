import test from "node:test";
import assert from "node:assert/strict";
import { homesFor, Opening, placeWithout, wayIn, without } from "../src/effects/opening.ts";

const node = (path, children = [], more = {}) => ({ path, found: true, disabled: false, end_cap: false, draws: ["C_OP_RenderSprites"], children, ...more });
const TREES = { kid: node("kid"), home: node("home", [node("kid")]), other: node("other"), starts: node("starts", [node("kid")], { draws: [] }) };
const read = async (path) => TREES[path] ?? Promise.reject(new Error("not there"));
const known = new Map(Object.entries({ kid: ["home"], home: [], other: [] }).map(([p, parents]) => [p, { classes: [], plays: "fully", parents }]));
const plain = (path) => ({ path, place: [], together: false });

/** The page without its picture: what is picked, and what plays. */
function page(index = null) {
  const o = new Opening();
  const p = { o, index, picked: null, played: [], wait: null };
  p.play = async (at, byHand) => {
    const isNewest = o.play(byHand);
    p.picked = at;
    await p.wait;
    if (isNewest()) p.played.push([at.picked ?? at.path, !!at.inside]);
  };
  p.open = async (path) => {
    const isNewest = o.find(path, !!p.index);
    const way = await wayIn(path, homesFor(path, p.index, new Set()), read, isNewest);
    if (way) await p.play(way.at, false);
  };
  p.edit = async () => {
    const again = o.edited(p.picked);
    if (again) await ("find" in again ? p.open(again.find) : p.play(again.play, false));
  };
  p.learn = async (isTouched = false, isTyping = false) => {
    p.index = known;
    const again = o.known(isTouched, (path) => !!p.picked?.inside !== homesFor(path, known, new Set()).length > 0, isTyping);
    if (again) await p.open(again);
  };
  return p;
}

test("an effect opens inside what starts it, one that only starts others with them", async () => {
  const yes = () => true;
  assert.deepEqual((await wayIn("kid", ["gone", "other", "home"], read, yes)).at, { path: "home", place: [0], together: false, inside: true, picked: "kid" });
  assert.deepEqual((await wayIn("kid", ["other"], read, yes)).at, plain("kid"));
  assert.equal((await wayIn("starts", [], read, yes)).at.together, true);
  assert.deepEqual(await wayIn("gone", [], read, yes), { at: plain("gone"), tree: undefined }, "opening it tells what is wrong");
  assert.equal(await wayIn("kid", ["home"], read, () => false), null);
});

test("the newest click wins", async () => {
  const p = page(known);
  await Promise.all([p.open("kid"), p.open("other")]);
  assert.deepEqual(p.played, [["other", false]]);
});

test("an edit while an effect opens leaves the way it plays", async () => {
  const p = page(known);
  await p.open("other");
  const click = p.open("kid");
  await Promise.all([click, p.edit()]);
  assert.deepEqual(p.played, [["other", false], ["kid", true]], "once, inside its effect, and not the old one again");
  await p.edit();
  assert.deepEqual(p.played.at(-1), ["kid", true]);
});

test("what opened before the index was read opens once more inside its effect", async () => {
  const p = page();
  await p.open("kid");
  assert.deepEqual(p.played, [["kid", false]]);
  await p.learn();
  await p.learn();
  assert.deepEqual(p.played, [["kid", false], ["kid", true]]);
});

test("the index changes nothing where it need not or may not", async () => {
  const ran = async (path, then, isTouched) => {
    const p = page();
    await p.open(path);
    await then?.(p);
    const before = p.played.length;
    await p.learn(isTouched);
    return p.played.length - before;
  };
  assert.equal(await ran("other"), 0, "nothing starts it");
  assert.equal(await ran("kid", null, true), 0, "changed by hand");
  assert.equal(await ran("kid", (p) => p.play({ ...plain("kid"), together: true })), 0, "chosen otherwise");
  assert.equal(await ran("kid", (p) => p.edit()), 1, "an edit is no choice of how it plays");
});

test("the index comes while the effect still opens", async () => {
  const p = page();
  const click = p.open("kid");
  await Promise.all([click, p.learn(true)]);
  assert.deepEqual(p.played, [["kid", true]]);
});

test("a slow delete or removal leaves a newer click alone", async () => {
  const p = page(known);
  await p.open("kid");
  const { o } = p;
  assert.deepEqual([o.isAt(p.picked, "home"), o.isAt(p.picked, "other")], [true, false]);
  const click = p.open("other");
  assert.equal(o.isAt(p.picked, "home"), false, "another is being opened");
  await click;
  assert.deepEqual([o.isAt(p.picked, "home"), o.isAt(null, "home")], [false, false]);
});

test("a value that is typed and not sent keeps the effect as it is until it is", async () => {
  for (const [then, left] of [[() => {}, [["kid", true]]], [(p) => p.edit(), [["kid", false], ["kid", true]]]]) {
    const p = page();
    await p.open("kid");
    await p.learn(false, true);
    assert.deepEqual(p.played, [["kid", false]], "still typed");
    // Taken back, or sent as an edit.
    await then(p);
    await p.learn();
    assert.deepEqual(p.played.slice(1), left);
  }
});

test("a sibling picked during a slow removal stays the one that is open", () => {
  assert.deepEqual([[2], [1], [0], [], [2, 1], [1, 3]].map((p) => placeWithout(p, [1])), [[1], [], [0], [], [1, 1], []]);
  assert.deepEqual([[0, 2], [1, 2], [0]].map((p) => placeWithout(p, [0, 1])), [[0, 1], [1, 2], [0]], "only of the same starter");
  const inside = { path: "home", place: [2], together: false, inside: true, picked: "kid" };
  assert.deepEqual(without(inside, [1]), { ...inside, place: [1] });
  assert.equal(without(inside, [3]), null);
  assert.deepEqual(without(inside, [2]), { path: "home", place: [], together: true, inside: true, picked: undefined }, "the rest of the effect is seen");
  assert.equal(without(plain("home"), [1]), null, "all of it plays already");
});
