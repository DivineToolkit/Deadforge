import test from "node:test";
import assert from "node:assert/strict";
import { mainColors, parseHex, toHex, toPicked, tweaked } from "../src/vfx/color.ts";

test("a hue is turned and a picked colour keeps the brightness it goes on", () => {
  assert.deepEqual(tweaked([255, 0, 0], { hue: 120, sat: 1, val: 1 }), [0, 255, 0]);
  assert.deepEqual(toPicked([255, 255, 255], [0, 0, 255], true), [0, 0, 255]);
  assert.deepEqual(toPicked([100, 100, 100], [0, 0, 255], true), [0, 0, 100]);
});

test("a colour is written and read as text", () => {
  assert.equal(toHex([255, 128, 0]), "#ff8000");
  assert.deepEqual(parseHex("#FF8000"), [255, 128, 0]);
  assert.equal(parseHex("zz"), null);
});

test("the main colors are the most used of each hue, without black", () => {
  const [red, dark, blue, gray] = [[255, 0, 0], [250, 10, 0], [0, 0, 255], [200, 200, 200]];
  assert.deepEqual(mainColors([blue, red, dark, red, [0, 0, 0], [0, 0, 0], gray]), [red, blue, gray]);
  assert.deepEqual(mainColors([blue, red, red], 1), [red]);
  assert.deepEqual(mainColors([[0, 0, 0]]), []);
});
