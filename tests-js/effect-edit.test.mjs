import test from "node:test";
import assert from "node:assert/strict";
import { SYSTEM, at, onChild, onPart, refusalOf } from "../src/effect-edit/model.ts";

const list = { list: "m_Operators", name: "Operators", parts: [{ index: 2, class: "C_OP_Decay", name: "Decay", enabled: true }] };
const child = { index: 1, name: "particles/a.vpcf", enabled: true, delay: 0, end_cap: false };

test("a change names its part or child, so another one there now is not changed", () => {
  assert.deepEqual(onPart(list, list.parts[0]), { on: "part", list: "m_Operators", index: 2, class: "C_OP_Decay" });
  assert.deepEqual(onChild(child), { on: "child", index: 1, name: "particles/a.vpcf" });
});

test("a place is a target with the way to the setting", () => {
  assert.deepEqual(at(SYSTEM, "m_nMaxParticles"), { on: "system", path: ["m_nMaxParticles"] });
  assert.deepEqual(at(onChild(child)), { on: "child", index: 1, name: "particles/a.vpcf", path: [] });
  assert.deepEqual(at(onPart(list, list.parts[0]), "m_vecTexturesInput", 0, "m_hTexture").path, ["m_vecTexturesInput", 0, "m_hTexture"]);
  // The shared target stays as it is.
  assert.deepEqual(SYSTEM, { on: "system" });
});

test("every failed call gives a sentence", () => {
  const r = { said: "It was not changed. It is hidden.", detail: "x", reopen: true };
  assert.equal(refusalOf(r), r);
  assert.deepEqual(refusalOf("another mod is open"), { said: "another mod is open", detail: null, reopen: false });
  assert.equal(refusalOf(new Error("no backend")).said, "no backend");
});
