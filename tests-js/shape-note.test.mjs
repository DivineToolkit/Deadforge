import test from "node:test";
import assert from "node:assert/strict";
import { shapeNote } from "../src/lib/shapeNote.ts";

test("a picture of another shape is told as padded or as stretched", () => {
  const x = { width: 28, height: 38, png_width: 56, png_height: 56, transparent: 0.3 };
  assert.equal(shapeNote({ ...x, fitted: true }), " Your picture is 56×56; it was padded to 28×38 with clear space around it. Crop it to that shape to fill it.");
  assert.equal(shapeNote(x), " Your picture is 56×56; it was stretched to 28×38. Crop it to that shape to keep its proportions.");
  assert.equal(shapeNote({ ...x, png_height: 76 }), "");
});
