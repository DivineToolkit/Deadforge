import { extract, Sim, num, F } from "../src/vfx/sim.ts";
import { hsvToRgb, rgbToHsv, tweaked, toPicked, toHex, parseHex } from "../src/vfx/color.ts";
import assert from "node:assert";
const root = {
  m_nMaxParticles: 300, m_flConstantRadius: 4,
  m_Emitters: [{ _class: "C_OP_ContinuousEmitter", m_flEmitRate: { m_nType: "PF_TYPE_LITERAL", m_flLiteralValue: 100 } }],
  m_Initializers: [
    { _class: "C_INIT_RandomLifeTime", m_fLifetimeMin: 1, m_fLifetimeMax: 2 },
    { _class: "C_INIT_RandomColor", m_ColorMin: [255, 0, 0, 255], m_ColorMax: [255, 100, 0, 255] },
    { _class: "C_INIT_CreateWithinSphere", m_fRadiusMin: 0, m_fRadiusMax: 10, m_fSpeedMin: 50, m_fSpeedMax: 100 },
  ],
  m_Operators: [{ _class: "C_OP_BasicMovement", m_Gravity: [0, 0, -100], m_fDrag: 0 }, { _class: "C_OP_FadeOutSimple", m_flFadeOutTime: 0.5 }],
  m_Renderers: [{ _class: "C_OP_RenderSprites", m_hTexture: "materials/particle/x.vtex", m_nOutputBlendMode: "PARTICLE_OUTPUT_BLEND_MODE_ADD" }],
};
const c = extract(root);
assert.equal(c.emitRate, 100); assert.deepEqual(c.life, [1, 2]); assert.equal(c.additive, true);
assert.equal(c.texture, "materials/particle/x.vtex"); assert.deepEqual(c.movement.gravity, [0, 0, -100]);
assert.equal(num({ m_flLiteralValue: 7 }, 1), 7);
const s = new Sim(c);
for (let i = 0; i < 120; i++) s.step(1 / 60); // 2 s
assert.ok(s.parts.length > 50 && s.parts.length <= 300, "count " + s.parts.length);
const p = s.parts[0]; const l = s.look(p);
assert.ok(l.a >= 0 && l.a <= 1 && l.r > 0);
// all particles alive have age < life
assert.ok(s.parts.every((q) => q.age < q.f[F.LIFE]));
// burst effect
const b = new Sim(extract({ m_Emitters: [{ _class: "C_OP_InstantaneousEmitter", m_nParticlesToEmit: 25 }] }));
b.step(1 / 60); assert.equal(b.parts.length, 25);
// empty data still shows something
const e = new Sim(extract({})); for (let i = 0; i < 60; i++) e.step(1 / 60); assert.ok(e.parts.length > 0);
// finite emitter restarts after its cycle
const f = new Sim(extract({ m_Emitters: [{ _class: "C_OP_ContinuousEmitter", m_flEmitRate: 50, m_flEmissionDuration: 1 }], m_Initializers: [{ _class: "C_INIT_RandomLifeTime", m_fLifetimeMin: 0.5, m_fLifetimeMax: 0.5 }] }));
let restarted = false; let last = 0;
for (let i = 0; i < 600; i++) { f.step(1 / 60); if (f.t < last) restarted = true; last = f.t; }
assert.ok(restarted, "finite effect loops");
// colors
assert.deepEqual(tweaked([255, 0, 0], { hue: 120, sat: 1, val: 1 }), [0, 255, 0]);
assert.deepEqual(toPicked([255, 255, 255], [0, 0, 255], true), [0, 0, 255]);
assert.deepEqual(toPicked([100, 100, 100], [0, 0, 255], true).map((x) => x), [0, 0, 100].map((x)=>x));
assert.equal(toHex([255, 128, 0]), "#ff8000"); assert.deepEqual(parseHex("#FF8000"), [255, 128, 0]); assert.equal(parseHex("zz"), null);
console.log("sim ok", s.parts.length, c.found.join(", "));
