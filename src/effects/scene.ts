// The viewport: draws frames of sprite records in the game's space, in linear light, into a 16-bit float picture.
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import type { Playable, Probe, RendererInfo, Vec3 } from "./info";
import { COLOR_AT, drawOrder, framing, RECORD_BYTES, RECORD_FLOATS, SHEET_SLOTS, type Batch, type Frame, type TexturePacket } from "./packet.ts";
import { Finish } from "./finish.ts";
import { beforeCurve, BLEND, MAX_TEXTURES, spriteFragment, spriteVertex } from "./shaders.ts";

/** Metres in an inch: the page's space is in metres. */
const INCH = 0.0254;
/** The game's x, y, z (z up) to the page's y, z, x. */
const TO_PAGE = new THREE.Matrix4().set(0, INCH, 0, 0, 0, 0, INCH, 0, INCH, 0, 0, 0, 0, 0, 0, 1);
const toGame = (v: THREE.Vector3, scale = 1) => new THREE.Vector3(v.z, v.x, v.y).multiplyScalar(scale);

export const BACKDROPS = { dark: 0x0b0a10, grey: 0x6e6e74, light: 0xe6e6ea } as const;
export type Backdrop = keyof typeof BACKDROPS;

/** What lights a sprite that the map lights. The map's is measured from pictures of one place at night. */
export const LIGHTS = { map: [0.12, 0.28, 0.47], white: [1, 1, 1] } as const;
export type Light = keyof typeof LIGHTS;

/** A colour that is seen as `hex` when the picture is finished. */
function seenAs(hex: number): THREE.Color {
  const c = new THREE.Color(hex);
  return c.setRGB(beforeCurve(c.r), beforeCurve(c.g), beforeCurve(c.b));
}

function graphicsTexture(t: TexturePacket, srgb: boolean, clamp: boolean): THREE.DataTexture {
  const first = t.mips[0];
  const out = new THREE.DataTexture(first.data, first.width, first.height, THREE.RGBAFormat, t.half ? THREE.HalfFloatType : THREE.UnsignedByteType);
  out.mipmaps = t.mips as unknown as THREE.DataTexture["mipmaps"];
  out.generateMipmaps = false;
  out.colorSpace = srgb && !t.half ? THREE.SRGBColorSpace : THREE.NoColorSpace;
  out.minFilter = t.mips.length > 1 ? THREE.LinearMipmapLinearFilter : THREE.LinearFilter;
  out.magFilter = THREE.LinearFilter;
  out.wrapS = out.wrapT = clamp ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  out.needsUpdate = true;
  return out;
}

function sheetTexture(t: TexturePacket): THREE.DataTexture | null {
  if (!t.sheet) return null;
  const out = new THREE.DataTexture(t.sheet.data, SHEET_SLOTS, t.sheet.sequences * 4, THREE.RGBAFormat, THREE.FloatType);
  out.needsUpdate = true;
  return out;
}

/** Every texture of an effect once, however many renderers draw with it. */
export class Uploads {
  readonly all = new Map<string, THREE.DataTexture>();
  private packets: (TexturePacket | null)[];

  constructor(packets: (TexturePacket | null)[]) {
    this.packets = packets;
  }

  private once(key: string, make: () => THREE.DataTexture | null) {
    const t = this.all.get(key) ?? make();
    if (t) this.all.set(key, t);
    return t;
  }

  picture(index: number, srgb: boolean, clamp: boolean) {
    const t = this.packets[index];
    // A half float holds linear light either way.
    return t ? this.once(`${index} ${srgb && !t.half} ${clamp}`, () => graphicsTexture(t, srgb, clamp)) : null;
  }

  sheet(index: number) {
    const t = this.packets[index];
    return t ? this.once(`${index} sheet`, () => sheetTexture(t)) : null;
  }

  dispose() {
    this.all.forEach((t) => t.dispose());
    this.all.clear();
  }
}

const CORNERS = new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]);

/** One renderer of the effect: one draw call. */
export class SpriteLayer {
  readonly info: RendererInfo;
  readonly mesh: THREE.Mesh<THREE.InstancedBufferGeometry, THREE.RawShaderMaterial>;
  private room = 0;
  private records!: THREE.InstancedInterleavedBuffer;
  private colors!: THREE.InstancedBufferAttribute;
  private batch: Batch | null = null;

  constructor(info: RendererInfo, uploads: Uploads) {
    this.info = info;
    const uses = info.textures.slice(0, MAX_TEXTURES);
    const uniforms: Record<string, THREE.IUniform> = {
      clip: { value: new THREE.Matrix4() },
      eye: { value: new THREE.Vector3() },
      forward: { value: new THREE.Vector3() },
      up: { value: new THREE.Vector3() },
      sizes: { value: new THREE.Vector4() },
      center: { value: new THREE.Vector2() },
      fadeDot: { value: new THREE.Vector2(...info.fade_dot) },
      orientation: { value: info.orientation },
      gammaColors: { value: info.gamma_colors },
      sheetFps: { value: info.animate_in_fps },
      sheetBlend: { value: info.blend_frames },
      sheetRate: { value: info.animation_rate },
      light: { value: new THREE.Vector3(...LIGHTS.map) },
      alphaWindow: { value: new THREE.Vector2(0, 1) },
      blendMode: { value: BLEND[info.blend] },
    };
    for (const u of ["selfIllum", "diffuse", "overbright", "addSelf", "desaturation"]) uniforms[u] = { value: 0 };
    uses.forEach((use, i) => {
      const map = use.texture == null ? null : uploads.picture(use.texture, info.blend !== "mod2x", use.clamp);
      const sheet = use.texture == null ? null : uploads.sheet(use.texture);
      uniforms[`map${i}`] = { value: map };
      uniforms[`sheet${i}`] = { value: sheet };
      uniforms[`hasSheet${i}`] = { value: sheet != null };
      uniforms[`place${i}`] = { value: new THREE.Vector4(1, 1, 0, 0) };
      uniforms[`turn${i}`] = { value: 0 };
      uniforms[`scatter${i}`] = { value: use.scatter };
      uniforms[`amount${i}`] = { value: 1 };
      uniforms[`zoom${i}`] = { value: 0 };
      uniforms[`distort${i}`] = { value: 0 };
    });
    // A texture that did not arrive draws nothing for its entry.
    const drawn = { ...info, textures: uses.map((u, i) => ({ ...u, texture: uniforms[`map${i}`].value ? u.texture : null })) };
    const mod2x = info.blend === "mod2x";
    const lighten = info.blend === "lighten";
    const material = new THREE.RawShaderMaterial({
      glslVersion: THREE.GLSL3,
      uniforms,
      vertexShader: spriteVertex(uses.length),
      fragmentShader: spriteFragment(drawn),
      transparent: true,
      side: THREE.DoubleSide,
      // Nothing solid stands in this scene.
      depthTest: false,
      depthWrite: false,
      blending: THREE.CustomBlending,
      blendEquation: lighten ? THREE.MaxEquation : THREE.AddEquation,
      blendSrc: mod2x ? THREE.DstColorFactor : THREE.OneFactor,
      blendDst: mod2x ? THREE.SrcColorFactor : THREE.OneMinusSrcAlphaFactor,
      // The picture's own alpha is not used.
      blendSrcAlpha: THREE.OneFactor,
      blendDstAlpha: THREE.OneFactor,
    });
    const geometry = new THREE.InstancedBufferGeometry();
    geometry.setAttribute("corner", new THREE.BufferAttribute(CORNERS, 2));
    geometry.setIndex([0, 2, 1, 1, 2, 3]);
    geometry.instanceCount = 0;
    this.mesh = new THREE.Mesh(geometry, material);
    this.mesh.frustumCulled = false;
    this.grow(64);
  }

  private grow(room: number) {
    this.room = room;
    const g = this.mesh.geometry;
    this.records = new THREE.InstancedInterleavedBuffer(new Float32Array(room * RECORD_FLOATS), RECORD_FLOATS).setUsage(THREE.DynamicDrawUsage) as THREE.InstancedInterleavedBuffer;
    this.colors = new THREE.InstancedBufferAttribute(new Uint8Array(room * 4), 4, true).setUsage(THREE.DynamicDrawUsage) as THREE.InstancedBufferAttribute;
    // The record's layout, in floats.
    const parts: [string, number, number][] = [["aRandom", 1, 0], ["age", 1, 2], ["sequence", 2, 4], ["origin", 3, 9], ["angles", 2, 12], ["radius", 1, 15], ["normal", 3, 16]];
    // Else the old buffers stay on the graphics card.
    g.dispose();
    for (const [name, size, at] of parts) g.setAttribute(name, new THREE.InterleavedBufferAttribute(this.records, size, at));
    g.setAttribute("color", this.colors);
  }

  show(batch: Batch | null) {
    this.batch = batch;
    if (!batch) {
      this.mesh.geometry.instanceCount = 0;
      return;
    }
    const u = this.mesh.material.uniforms;
    const p = batch.params;
    u.sizes.value.set(p.minSize, p.maxSize, p.startFade, p.endFade);
    u.center.value.set(p.centerX, p.centerY);
    u.alphaWindow.value.set(p.alphaToZero, p.alphaToOne);
    for (const k of ["selfIllum", "diffuse", "overbright", "addSelf", "desaturation"] as const) u[k].value = p[k];
    for (let i = 0; i < Math.min(MAX_TEXTURES, this.info.textures.length); i++) {
      const [amount, su, sv, ou, ov, turn, zoom, distort] = batch.textures.subarray(i * 8, i * 8 + 8);
      u[`amount${i}`].value = amount;
      u[`place${i}`].value.set(su || 1, sv || 1, ou, ov);
      u[`turn${i}`].value = turn;
      u[`zoom${i}`].value = zoom;
      u[`distort${i}`].value = distort;
    }
  }

  lit(by: Light) {
    this.mesh.material.uniforms.light.value.set(...LIGHTS[by]);
  }

  /** Puts the records on the graphics card in the order for this camera. */
  place(clip: THREE.Matrix4, eye: THREE.Vector3, forward: THREE.Vector3, up: THREE.Vector3) {
    const b = this.batch;
    if (!b?.count) {
      this.mesh.geometry.instanceCount = 0;
      return;
    }
    if (b.count > this.room) this.grow(Math.max(b.count, this.room * 2));
    const u = this.mesh.material.uniforms;
    u.clip.value.copy(clip);
    u.eye.value.copy(eye);
    u.forward.value.copy(forward);
    u.up.value.copy(up);
    const order = drawOrder(b.floats, b.count, this.info, [eye.x, eye.y, eye.z]);
    const [floats, colors] = [this.records.array as Float32Array, this.colors.array as Uint8Array];
    if (!order) floats.set(b.floats);
    for (let i = 0; i < b.count; i++) {
      const from = order ? order[i] : i;
      if (order) floats.set(b.floats.subarray(from * RECORD_FLOATS, (from + 1) * RECORD_FLOATS), i * RECORD_FLOATS);
      const at = from * RECORD_BYTES + COLOR_AT;
      for (let k = 0; k < 4; k++) colors[i * 4 + k] = b.bytes[at + k];
    }
    this.records.clearUpdateRanges();
    this.records.addUpdateRange(0, b.count * RECORD_FLOATS);
    this.records.needsUpdate = true;
    this.colors.clearUpdateRanges();
    this.colors.addUpdateRange(0, b.count * 4);
    this.colors.needsUpdate = true;
    this.mesh.geometry.instanceCount = b.count;
  }

  dispose() {
    this.mesh.geometry.dispose();
    this.mesh.material.dispose();
  }
}

export class EffectScene {
  /** Something other than a new frame changed the picture. */
  stale = true;
  private renderer: THREE.WebGLRenderer;
  private finish = new Finish();
  private scene = new THREE.Scene();
  /** What the game draws into the glow alone. */
  private glow = new THREE.Scene();
  private light: Light = "map";
  private camera = new THREE.PerspectiveCamera(50, 1, 0.01, 2000);
  private controls: OrbitControls;
  private grid = new THREE.GridHelper(20, 20);
  private layers: SpriteLayer[] = [];
  private uploads: Uploads | null = null;
  private frame: Frame | null = null;
  private seen: (renderer: number) => boolean = () => true;
  private watch: ResizeObserver;
  private host: HTMLElement;

  constructor(host: HTMLElement) {
    this.host = host;
    this.renderer = new THREE.WebGLRenderer({ antialias: false, alpha: false, depth: false, powerPreference: "high-performance" });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    this.renderer.sortObjects = false;
    this.renderer.info.autoReset = true;
    host.appendChild(this.renderer.domElement);
    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.screenSpacePanning = true;
    this.controls.addEventListener("change", () => (this.stale = true));
    const lines = this.grid.material as THREE.LineBasicMaterial;
    Object.assign(lines, { transparent: true, opacity: 0.5, depthWrite: false, depthTest: false });
    this.scene.add(this.grid);
    this.backdrop("dark");
    this.watch = new ResizeObserver(() => this.resize());
    this.watch.observe(host);
    this.resize();
  }

  private resize() {
    const [w, h] = [this.host.clientWidth, this.host.clientHeight];
    if (!w || !h) return;
    this.renderer.setSize(w, h);
    const size = this.renderer.getDrawingBufferSize(new THREE.Vector2());
    this.finish.setSize(size.x, size.y);
    this.camera.aspect = w / h;
    this.camera.updateProjectionMatrix();
    this.stale = true;
  }

  backdrop(b: Backdrop) {
    this.scene.background = seenAs(BACKDROPS[b]);
    const lines = this.grid.material as THREE.LineBasicMaterial;
    lines.vertexColors = false;
    lines.color.copy(seenAs(b === "dark" ? 0x5a4b78 : b === "grey" ? 0x46464c : 0x9a9aa6));
    lines.needsUpdate = true;
    this.stale = true;
  }

  floor(on: boolean) {
    this.grid.visible = on;
    this.stale = true;
  }

  exposure(v: number) {
    this.finish.exposure = v;
    this.stale = true;
  }

  lit(by: Light) {
    this.light = by;
    this.layers.forEach((l) => l.lit(by));
    this.stale = true;
  }

  /** Stands where the whole effect is seen. */
  aim(probe: Probe | null) {
    this.stand([0, 0, 0], probe?.distance ?? 200);
  }

  /** Stands before what a frame shows. */
  aimAt(frame: Frame) {
    const f = framing(frame);
    if (f) this.stand(f.center, f.distance);
  }

  private stand(center: Vec3, distance: number) {
    const d = distance * INCH;
    this.controls.target.set(...center).applyMatrix4(TO_PAGE);
    this.camera.position.set(d * 0.35, d * 0.3, d * 0.88).add(this.controls.target);
    // Squares of a hand's width up to several metres.
    const square = 10 ** Math.round(Math.log10(d / 8));
    this.grid.scale.setScalar(square);
    this.camera.near = d / 200;
    this.camera.far = d * 200;
    this.camera.updateProjectionMatrix();
    this.controls.update();
    this.stale = true;
  }

  /** Metres between two lines of the floor. */
  get square() {
    return this.grid.scale.x;
  }

  load(info: Playable, textures: (TexturePacket | null)[]) {
    this.clear();
    const uploads = (this.uploads = new Uploads(textures));
    this.layers = info.renderers.map((r) => new SpriteLayer(r, uploads));
    this.layers.forEach((l) => (l.info.glow ? this.glow : this.scene).add(l.mesh));
    this.lit(this.light);
    this.stale = true;
  }

  clear() {
    for (const l of this.layers) {
      l.mesh.removeFromParent();
      l.dispose();
    }
    this.layers = [];
    this.uploads?.dispose();
    this.uploads = null;
    this.frame = null;
    this.stale = true;
  }

  show(frame: Frame | null) {
    this.frame = frame;
    for (const l of this.layers) l.show((this.seen(l.info.index) && frame?.batches.find((b) => b.renderer === l.info.index)) || null);
    this.stale = true;
  }

  /** Draws only the renderers `seen` names; the effect plays on as before. */
  only(seen: (renderer: number) => boolean) {
    this.seen = seen;
    this.show(this.frame);
  }

  /** Where a place of the game is on the picture, in pixels; null behind the camera. */
  project(at: Vec3): [number, number] | null {
    const v = new THREE.Vector3(...at).applyMatrix4(TO_PAGE).project(this.camera);
    return v.z > 1 ? null : [((v.x + 1) / 2) * this.host.clientWidth, ((1 - v.y) / 2) * this.host.clientHeight];
  }

  /** The place of the game below a pixel, as far from the camera as `from` is. */
  unproject(x: number, y: number, from: Vec3): Vec3 {
    const depth = new THREE.Vector3(...from).applyMatrix4(TO_PAGE).project(this.camera).z;
    const v = new THREE.Vector3((x / this.host.clientWidth) * 2 - 1, 1 - (y / this.host.clientHeight) * 2, depth).unproject(this.camera);
    return toGame(v, 1 / INCH).toArray() as Vec3;
  }

  /** What is drawn now, as a picture for an `img`. */
  picture(): string {
    this.stale = true;
    this.draw();
    return this.renderer.domElement.toDataURL("image/webp", 0.85);
  }

  draw() {
    if (!this.stale) return;
    this.stale = false;
    this.camera.updateMatrixWorld();
    const clip = new THREE.Matrix4().multiplyMatrices(this.camera.projectionMatrix, this.camera.matrixWorldInverse).multiply(TO_PAGE);
    const eye = toGame(this.camera.position, 1 / INCH);
    const forward = toGame(this.camera.getWorldDirection(new THREE.Vector3())).normalize();
    const up = toGame(new THREE.Vector3(0, 1, 0).applyQuaternion(this.camera.quaternion)).normalize();
    for (const l of this.layers) l.place(clip, eye, forward, up);
    this.renderer.setRenderTarget(this.finish.frame);
    this.renderer.render(this.scene, this.camera);
    this.renderer.setRenderTarget(this.finish.glow);
    this.renderer.render(this.glow, this.camera);
    this.finish.show(this.renderer);
  }

  dispose() {
    this.clear();
    this.watch.disconnect();
    this.controls.dispose();
    this.grid.dispose();
    this.finish.dispose();
    this.renderer.dispose();
    this.renderer.domElement.remove();
  }
}
