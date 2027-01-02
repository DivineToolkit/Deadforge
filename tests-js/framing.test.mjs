import assert from "node:assert/strict";
import test from "node:test";
import { FILL, frameOf, growth, hasGaps, moved, MOST, partOf, sameShape, wholeZoom, zoomed } from "../src/lib/framing.ts";

const WIDE = { width: 900, height: 500 };
const SQUARE = { width: 137, height: 137 };
const near = (a, b, d = 1e-6) => assert.ok(Math.abs(a - b) < d, `${a} is not ${b}`);

test("a picture fills its place from its middle, unstretched", () => {
  assert.deepEqual(partOf(WIDE, SQUARE, FILL), { x: 200, y: 0, width: 500, height: 500 });
  assert.equal(hasGaps(WIDE, SQUARE, FILL), false);
});

test("the whole picture leaves the rest of its place empty", () => {
  const whole = { ...FILL, zoom: wholeZoom(WIDE, SQUARE) };
  const p = partOf(WIDE, SQUARE, whole);
  near(p.width, 900);
  near(p.y, -200);
  assert.ok(hasGaps(WIDE, SQUARE, whole));
  assert.deepEqual(frameOf(WIDE, SQUARE, whole, [1, 2, 3], false).fill, [1, 2, 3]);
  assert.equal(frameOf(WIDE, SQUARE, FILL, [1, 2, 3], false).fill, null, "no color where nothing is empty");
});

test("stretching takes all of the picture", () => {
  assert.deepEqual(partOf(WIDE, SQUARE, { ...FILL, stretch: true }), { x: 0, y: 0, width: 900, height: 500 });
  assert.equal(hasGaps(WIDE, SQUARE, { ...FILL, stretch: true }), false);
});

test("dragging moves the picture with the mouse and stops at its edges", () => {
  assert.equal(partOf(WIDE, SQUARE, moved(WIDE, SQUARE, FILL, 0.1, 0)).x, 150);
  assert.equal(partOf(WIDE, SQUARE, moved(WIDE, SQUARE, FILL, 5, 3)).x, 0);
  const far = moved(WIDE, SQUARE, FILL, -5, 0);
  assert.equal(partOf(WIDE, SQUARE, far).x, 400);
  assert.equal(partOf(WIDE, SQUARE, moved(WIDE, SQUARE, far, 0.1, 0)).x, 350, "no dead way back from an edge");
});

test("zooming keeps the point under the mouse", () => {
  const f = zoomed(WIDE, SQUARE, FILL, 2, 0.25, 0.75);
  const [a, b] = [partOf(WIDE, SQUARE, FILL), partOf(WIDE, SQUARE, f)];
  near(a.x + 0.25 * a.width, b.x + 0.25 * b.width);
  near(a.y + 0.75 * a.height, b.y + 0.75 * b.height);
  assert.equal(zoomed(WIDE, SQUARE, FILL, 999).zoom, MOST);
});

test("a picture is sharpened only when it is made larger", () => {
  const small = { width: 64, height: 64 };
  near(growth(small, SQUARE, FILL), 137 / 64);
  assert.equal(frameOf(small, SQUARE, FILL, null, true).sharpen, true);
  assert.equal(frameOf(WIDE, SQUARE, FILL, null, true).sharpen, false);
  assert.ok(sameShape(small, SQUARE) && !sameShape(WIDE, SQUARE));
});
