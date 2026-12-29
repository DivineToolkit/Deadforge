// The page of glass.test.mjs: a pane of glass whose mask leaves the left half solid, drawn by all that draws models.
import { createElement } from "react";
import { createRoot } from "react-dom/client";
import { drawModel } from "../src/components/modelThumb";
import ModelViewer from "../src/components/ModelViewer";
import PhysicsViewer, { type PhysInfo } from "../src/components/PhysicsViewer";

const plain = HTMLCanvasElement.prototype.getContext as (kind: string, how?: object) => unknown;
// So that a picture can still be read once it is drawn.
HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement, kind: string, how?: object) {
  return plain.call(this, kind, { ...how, preserveDrawingBuffer: true });
} as never;

async function picture(left: string, right: string) {
  const c = document.createElement("canvas");
  c.width = c.height = 64;
  const g = c.getContext("2d")!;
  g.fillStyle = left;
  g.fillRect(0, 0, 32, 64);
  g.fillStyle = right;
  g.fillRect(32, 0, 32, 64);
  return new Uint8Array(await (await new Promise<Blob>((ok) => c.toBlob((b) => ok(b!)))).arrayBuffer());
}

async function pane(): Promise<ArrayBuffer> {
  const parts: Uint8Array[] = [
    new Uint8Array(new Float32Array([-1, 0, 0, 1, 0, 0, 1, 2, 0, -1, 2, 0]).buffer),
    new Uint8Array(new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1]).buffer),
    new Uint8Array(new Float32Array([0, 1, 1, 1, 1, 0, 0, 0]).buffer),
    new Uint8Array(new Uint16Array([0, 1, 2, 0, 2, 3]).buffer),
    await picture("#000", "#fff"),
  ];
  let at = 0;
  const views = parts.map((p) => {
    const view = { buffer: 0, byteOffset: at, byteLength: p.length };
    at += Math.ceil(p.length / 4) * 4;
    return view;
  });
  const json = {
    asset: { version: "2.0" }, scene: 0, scenes: [{ nodes: [0] }], nodes: [{ mesh: 0 }],
    meshes: [{ primitives: [{ attributes: { POSITION: 0, NORMAL: 1, TEXCOORD_0: 2 }, indices: 3, material: 0 }] }],
    accessors: [
      { bufferView: 0, componentType: 5126, count: 4, type: "VEC3", min: [-1, 0, 0], max: [1, 2, 0] },
      { bufferView: 1, componentType: 5126, count: 4, type: "VEC3" },
      { bufferView: 2, componentType: 5126, count: 4, type: "VEC2" },
      { bufferView: 3, componentType: 5123, count: 6, type: "SCALAR" },
    ],
    bufferViews: views, buffers: [{ byteLength: at }],
    images: [{ bufferView: 4, mimeType: "image/png" }], textures: [{ source: 0 }],
    materials: [{
      pbrMetallicRoughness: { baseColorFactor: [1, 1, 1, 1], metallicFactor: 0, roughnessFactor: 0.5 },
      extensions: { KHR_materials_transmission: { transmissionFactor: 0.9 } }, extras: { source2: { textures: { g_tGlass: 0 } } },
    }],
    extensionsUsed: ["KHR_materials_transmission"],
  };
  const text = new TextEncoder().encode(JSON.stringify(json));
  const long = Math.ceil(text.length / 4) * 4;
  const out = new Uint8Array(28 + long + at);
  out.fill(32, 20, 20 + long).set(text, 20);
  const head = new DataView(out.buffer);
  [0x46546c67, 2, out.length, long, 0x4e4f534a].forEach((n, i) => head.setUint32(i * 4, n, true));
  head.setUint32(20 + long, at, true);
  head.setUint32(24 + long, 0x004e4942, true);
  parts.forEach((p, i) => out.set(p, 28 + long + views[i].byteOffset));
  return out.buffer;
}

const wait = (ms: number) => new Promise((ok) => setTimeout(ok, ms));
const send = (name: string, body: BodyInit) => fetch("/" + name, { method: "POST", body });

/** The middle of each half of what is drawn: its alpha, and its light on black. */
function halves(from: CanvasImageSource & { width: number; height: number }) {
  const c = document.createElement("canvas");
  c.width = from.width;
  c.height = from.height;
  const g = c.getContext("2d")!;
  g.drawImage(from, 0, 0);
  const { data } = g.getImageData(0, 0, c.width, c.height);
  g.globalCompositeOperation = "destination-over";
  g.fillRect(0, 0, c.width, c.height);
  const lit = g.getImageData(0, 0, c.width, c.height).data;
  let left = c.width, right = 0, top = c.height, bottom = 0;
  // The pane is the only thing that is solid.
  for (let y = 0; y < c.height; y++) for (let x = 0; x < c.width; x++) if (data[(y * c.width + x) * 4 + 3] > 250) {
    left = Math.min(left, x); right = Math.max(right, x); top = Math.min(top, y); bottom = Math.max(bottom, y);
  }
  const mid = (top + bottom) >> 1, wide = right - left;
  const at = (x: number) => {
    const i = (mid * c.width + Math.round(x)) * 4;
    return { alpha: data[i + 3], light: Math.max(lit[i], lit[i + 1], lit[i + 2]) };
  };
  return { wide, solid: at(left + wide * 0.5), clear: at(right + wide * 0.5) };
}

/** Until it no longer changes, for what loads comes in later. */
async function settled(host: HTMLElement) {
  let last = "", same = 0;
  for (let i = 0; i < 80 && same < 4; i++) {
    await wait(250);
    const now = host.querySelector("canvas")?.toDataURL() ?? "";
    same = now && now === last ? same + 1 : 0;
    last = now;
  }
  return halves(host.querySelector("canvas")!);
}

function host(what: ReturnType<typeof createElement>) {
  const el = document.body.appendChild(document.createElement("div"));
  createRoot(el).render(what);
  return el;
}

const info = {
  path: "", nodes: [], rods: [], strays: [], extra_iterations: 0, reverse_offsets: [], twists: [], bases: [], groups: [], colliders: [],
  gravity_scale: 1, settings: { groups: {}, colliders: {}, added: [], added_body: [], loose: 0 }, edited: false, skipped: 0,
} satisfies PhysInfo;

async function main() {
  const glb = await pane();
  const img = new Image();
  img.src = await drawModel(glb.slice(0));
  await img.decode();
  const thumb = halves(img);
  const viewer = await settled(host(createElement(ModelViewer, { glb: glb.slice(0) })));
  const physics = await settled(host(createElement(PhysicsViewer, {
    glb, info, clip: null, constraints: [], playing: false, speed: 1, wind: 0, windAngle: 0, inPlace: true, settings: info.settings,
    showPoints: false, showColliders: false, focus: null,
  })));
  await send("done", JSON.stringify({ thumb, viewer, physics }));
}
main().catch((e) => send("done", JSON.stringify({ failed: String(e?.stack ?? e) })));
