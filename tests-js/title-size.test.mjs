import test from "node:test";
import assert from "node:assert/strict";
import { sizedTitle } from "../src/lib/titleSize.ts";

const PATH = '<path d="M0 0L400 0L400 100Z" fill="#FFFFFF"/>';
const svg = `<svg width="400" height="100" viewBox="0 0 400 100" fill="none" xmlns="http://www.w3.org/2000/svg">\n${PATH}\n</svg>\n`;

test("a title at its own size is left as it was drawn", () => {
  assert.equal(sizedTitle(svg, 100, 100), svg);
  assert.equal(sizedTitle("", 50, 100), "");
});

test("a smaller title keeps its picture and stands in the middle of it", () => {
  const small = sizedTitle(svg, 50, 100);
  assert.match(small, /^<svg width="400" height="100" viewBox="0 0 400 100"/);
  assert.ok(small.includes('<g transform="translate(100 25) scale(0.5 0.5)">') && small.includes(PATH));
  assert.equal(small.match(/<svg/g).length, 1);
});

test("taller letters make the picture taller, not wider", () => {
  const tall = sizedTitle(svg, 100, 150);
  assert.match(tall, /^<svg width="400" height="150" viewBox="0 0 400 150"/);
  assert.ok(tall.includes("translate(0 0) scale(1 1.5)"));
  assert.ok(sizedTitle(svg, 50, 200).includes("translate(100 50) scale(0.5 1)"));
});
