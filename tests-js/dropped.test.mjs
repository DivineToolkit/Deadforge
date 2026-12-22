import test from "node:test";
import assert from "node:assert/strict";
import { cardUndo, droppedHead, droppedText } from "../src/lib/dropped.ts";

test("every kind of removed change has a word a creator knows", () => {
  const said = (kind, path = "m/x.vtex_c") => droppedText({ kind, path });
  assert.equal(said("voice", "sounds/vo/a.vsnd_c"), "voiceline: a.vsnd_c");
  assert.equal(said("particle"), "recolor: x.vtex_c");
  assert.equal(said("model", "m/haze.vmdl_c"), "earlier model swap: haze.vmdl_c");
  assert.equal(said("texture"), "picture: x.vtex_c");
  assert.equal(said("material"), "transparency: x.vtex_c");
  assert.equal(said("graph"), "animation: x.vtex_c");
  assert.equal(said("clip", "m/c.vnmclip_c"), "animation clip: c.vnmclip_c");
  assert.equal(said("clip", "m/c.vmdl_c"), "camera fix: c.vmdl_c");
  assert.equal(said("physics", "m/c.vmdl_c"), "physics: c.vmdl_c");
});

test("the notice is there only when something went", () => {
  assert.equal(droppedHead([], "replace"), null);
  assert.match(droppedHead([{ kind: "model", path: "a" }], "replace"), /this change was made on.*Undo brings everything back/);
  assert.match(droppedHead([{ kind: "voice", path: "a" }, { kind: "model", path: "b" }], "revert"), /These changes were made/);
});

test("undo on the card takes back the step while the notice is open, the model later", () => {
  assert.equal(cardUndo(true), "step");
  assert.equal(cardUndo(false), "model");
});
