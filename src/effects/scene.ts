// The viewport: draws frames of sprites, strips, models and cables in the game's space, in linear light, into a 16-bit float picture.
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import type { Camera } from "./api";
import type { Playable, Probe, RendererInfo, Vec3 } from "./info";
import { bounds, drawOrder, framing, SHEET_SLOTS, SPRITE, STRIP, type Batch, type Frame, type Motion, type PiecePacket, type TexturePacket } from "./packet.ts";
import { Finish } from "./finish.ts";
import { Floor, setLamps, shade } from "./floor.ts";
import { Cable, CABLES, Statues, TURNS, UNDER } from "./solids.ts";
import { beforeCurve, BLEND, lampUniforms, type LampUniforms, MAX_STEPS, MAX_TEXTURES, OUTPUT_VERTEX, OVER_FRAGMENT, ropeSteps, spriteFragment, splits, spriteVertex, stripVertex } from "./shaders.ts";

/** Metres in an inch: the page's space is in metres. */
const INCH = 0.0254;
/** The game's x, y, z (z up) to the page's y, z, x. */
const TO_PAGE = new THREE.Matrix4().set(0, INCH, 0, 0, 0, 0, INCH, 0, INCH, 0, 0, 0, 0, 0, 0, 1);
const toGame = (v: THREE.Vector3, scale = 1) => new THREE.Vector3(v.z, v.x, v.y).multiplyScalar(scale);

export const BACKDROPS = { dark: 0x0b0a10, grey: 0x6e6e74, light: 0xe6e6ea } as const;
export type Backdrop = keyof typeof BACKDROPS;
/** Of 255: less does not stand out from what is behind it. */
const TOLD = 24;
/** The pixels of a picture that an effect changes so much that it is seen. */
export function seenIn(empty: Uint8ClampedArray, full: Uint8ClampedArray): number {
  let n = 0;
  for (let i = 0; i < full.length; i += 4) if ([0, 1, 2].some((c) => Math.abs(full[i + c] - empty[i + c]) >= TOLD)) n++;
  return n;
}
/** Grey only for what gets lost before the dark: light effects look best there. */
export const clearer = (dark: number, grey: number): Backdrop => (grey > dark * 2 ? "grey" : "dark");

/** What lights a sprite that the map lights. The map's is measured from pictures of one place at night. */
export const LIGHTS = { map: [0.12, 0.28, 0.47], white: [1, 1, 1] } as const;
export type Light = keyof typeof LIGHTS;

/** A colour that is seen as `hex` when the picture is finished. */
function seenAs(hex: number): THREE.Color {
  const c = new THREE.Color(hex);
  return c.setRGB(beforeCurve(c.r), beforeCurve(c.g), beforeCurve(c.b));
}

/** Past its edge a picture begins again, or stays as the edge is: both ways, or only up and down. */
type Clamp = boolean | "v";

function graphicsTexture(t: TexturePacket, srgb: boolean, clamp: Clamp): THREE.DataTexture {
  const first = t.mips[0];
  const out = new THREE.DataTexture(first.data, first.width, first.height, THREE.RGBAFormat, t.half ? THREE.HalfFloatType : THREE.UnsignedByteType);
  out.mipmaps = t.mips as unknown as THREE.DataTexture["mipmaps"];
  out.generateMipmaps = false;
  out.colorSpace = srgb && !t.half ? THREE.SRGBColorSpace : THREE.NoColorSpace;
  out.minFilter = t.mips.length > 1 ? THREE.LinearMipmapLinearFilter : THREE.LinearFilter;
  out.magFilter = THREE.LinearFilter;
  out.wrapS = clamp === true ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
  out.wrapT = clamp ? THREE.ClampToEdgeWrapping : THREE.RepeatWrapping;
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

  picture(index: number, srgb: boolean, clamp: Clamp) {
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

/** What each kind of record gives the shader: name, numbers, place in floats; and the same in bytes, from which place. */
const INPUTS = {
  sprite: {
    layout: SPRITE,
    floats: [["aData", 4, 0], ["sequence", 2, 4], ["origin", 3, 9], ["angles", 3, 12], ["radius", 1, 15], ["normal", 3, 16]],
    bytes: [["color", 8]],
  },
  strip: {
    layout: STRIP,
    floats: [["aData", 4, 0], ["flow", 4, 4], ["p0", 4, 9], ["p1", 4, 13], ["p2", 4, 17], ["p3", 4, 21], ["rest", 4, 25], ["normal", 3, 31], ["normal1", 3, 34]],
    bytes: [["color", 8], ["color1", 29], ["lies", 30]],
  },
} as const;

/** Two corners for each step, and the triangles between them. */
function ladder(steps: number): [Float32Array, number[]] {
  const corners = Array.from({ length: steps + 1 }, (_, y) => [0, y, 1, y]).flat();
  const faces = Array.from({ length: steps }, (_, y) => [0, 2, 1, 1, 2, 3].map((v) => v + 2 * y)).flat();
  return [new Float32Array(corners), faces];
}

type Copies = Pick<THREE.WebGLRenderer, "getRenderTarget" | "copyFramebufferToTexture">;

type Bends = THREE.Mesh<THREE.InstancedBufferGeometry, THREE.RawShaderMaterial>;

type Draws = Pick<THREE.WebGLRenderer, "setRenderTarget" | "render" | "autoClear">;

/** What is drawn before all that is seen through, and hides it. */
const isSolid = (m: THREE.Material) => m.depthWrite && m.blending === THREE.NoBlending && !m.transparent;
/** Of the layer over the scene. Where something bends the scene, not all can lie over it. */
const liesOver = (m: THREE.Material, bent: boolean) => !isSolid(m) && !(bent && m.userData.inScene) && "part" in ((m as THREE.ShaderMaterial).uniforms ?? {});

/** The scene that some layers bend. As in the game, particles behind such a layer are drawn into the scene first; then all that
 * bend take one copy of it; all other particles make a layer of their own, which is laid over the scene at last. */
export class Behind {
  readonly pixel = { value: new THREE.Vector2() };
  readonly copy: { value: THREE.FramebufferTexture | null } = { value: null };
  readonly bending: { value: THREE.Texture | null } = { value: null };
  readonly part = { value: 0 };
  private taken = false;
  private area: THREE.WebGLRenderTarget | null = null;
  private over: THREE.WebGLRenderTarget | null = null;
  private layers = new Map<THREE.Object3D, { mesh: Bends; area: THREE.Material }>();
  private last = new THREE.Mesh(new THREE.BufferGeometry(), new THREE.RawShaderMaterial({
    glslVersion: THREE.GLSL3, uniforms: { map: { value: null } }, vertexShader: OUTPUT_VERTEX, fragmentShader: OVER_FRAGMENT, depthTest: false, depthWrite: false, transparent: true,
    blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
  }));

  constructor() {
    this.last.geometry.setAttribute("corner", new THREE.BufferAttribute(new Float32Array([0, 0, 2, 0, 0, 2]), 2)).setIndex([0, 1, 2]);
    this.last.frustumCulled = false;
  }

  /** What a material needs to know its part. */
  get parts() {
    return { bending: this.bending, pixel: this.pixel, part: this.part };
  }

  add(mesh: Bends, area: THREE.Material) {
    this.layers.set(mesh, { mesh, area });
  }

  remove(mesh: Bends) {
    this.layers.get(mesh)?.area.dispose();
    this.layers.delete(mesh);
  }

  draw(renderer: Draws, scene: THREE.Scene, camera: THREE.Camera, target: THREE.WebGLRenderTarget) {
    this.taken = false;
    const bent = [...this.layers.values()].some(({ mesh }) => mesh.geometry.instanceCount);
    // A maximum counts among the particles alone; for all others one picture gives the same.
    let largest = false;
    if (!bent) scene.traverseVisible((o) => {
      const { material: m, geometry: g } = o as Bends;
      largest ||= m?.blendEquation === THREE.MaxEquation && g.instanceCount > 0;
    });
    if (!bent && !largest) {
      renderer.setRenderTarget(target);
      renderer.render(scene, camera);
      return;
    }
    const { width, height } = target;
    const picture = (old: THREE.WebGLRenderTarget | null, format: THREE.PixelFormat) => {
      const t = old ?? new THREE.WebGLRenderTarget(width, height, { format, type: THREE.HalfFloatType, minFilter: THREE.NearestFilter, magFilter: THREE.NearestFilter });
      t.setSize(width, height);
      return t;
    };
    this.over = picture(this.over, THREE.RGBAFormat);
    const { background } = scene;
    const { autoClear } = renderer;
    const bends = (o: THREE.Mesh) => this.layers.has(o);
    const solid = (o: THREE.Mesh) => isSolid(o.material as THREE.Material);
    const over = (o: THREE.Mesh) => liesOver(o.material as THREE.Material, bent);
    const pass = (color: (o: THREE.Mesh) => boolean, depth: (o: THREE.Mesh) => boolean = () => false, area = false) => this.pass(renderer, scene, camera, { color, depth, area });
    try {
      if (bent) {
        this.area = picture(this.area, THREE.RedFormat);
        this.bending.value = this.area.texture;
        this.pixel.value.set(1 / width, 1 / height);
        scene.background = null;
        this.taken = true;
        renderer.setRenderTarget(this.area);
        pass(bends, solid, true);
        this.taken = false;
        scene.background = background;
        this.part.value = 1;
      }
      renderer.setRenderTarget(target);
      pass((o) => !bends(o) && (bent || !over(o)));
      scene.background = null;
      if (bent) {
        renderer.autoClear = false;
        pass(bends);
        renderer.autoClear = true;
        this.part.value = 2;
      }
      renderer.setRenderTarget(this.over);
      pass(over, solid);
      renderer.autoClear = false;
      renderer.setRenderTarget(target);
      this.last.material.uniforms.map.value = this.over.texture;
      renderer.render(this.last, camera);
    } finally {
      this.taken = false;
      this.part.value = 0;
      scene.background = background;
      renderer.autoClear = autoClear;
    }
  }

  /** Draws what `color` names, and what `depth` names for its depth alone. `area`: how near those are that bend. */
  private pass(renderer: Draws, scene: THREE.Scene, camera: THREE.Camera, { color, depth, area }: { color: (o: THREE.Mesh) => boolean; depth: (o: THREE.Mesh) => boolean; area: boolean }) {
    const all: THREE.Mesh[] = [];
    scene.traverseVisible((o) => "material" in o && all.push(o as THREE.Mesh));
    const back = all.map((o) => {
      const material = o.material as THREE.Material;
      const { colorWrite } = material;
      if (area && this.layers.has(o)) o.material = this.layers.get(o)!.area;
      else if (depth(o)) material.colorWrite = false;
      else if (!color(o)) o.visible = false;
      return () => {
        Object.assign(o, { material, visible: true });
        material.colorWrite = colorWrite;
      };
    });
    try {
      renderer.render(scene, camera);
    } finally {
      back.reverse().forEach((b) => b());
    }
  }

  /** Before the first layer that bends: the scene as it is. */
  take(renderer: Copies) {
    const target = renderer.getRenderTarget();
    if (this.taken || !target) return;
    this.taken = true;
    const { width, height } = target;
    const old = this.copy.value;
    if (old?.image.width !== width || old.image.height !== height) {
      old?.dispose();
      this.copy.value = Object.assign(new THREE.FramebufferTexture(width, height), { type: target.texture.type, minFilter: THREE.LinearFilter, magFilter: THREE.LinearFilter });
    }
    renderer.copyFramebufferToTexture(this.copy.value!);
  }

  dispose() {
    [this.copy.value, this.area, this.over].forEach((t) => t?.dispose());
    [this.copy.value, this.bending.value, this.area, this.over] = [null, null, null, null];
  }
}

/** One renderer of the effect: one draw call. */
export class Layer {
  readonly info: RendererInfo;
  readonly mesh: THREE.Mesh<THREE.InstancedBufferGeometry, THREE.RawShaderMaterial>;
  private room = 0;
  private records!: THREE.InstancedInterleavedBuffer;
  private bytes!: THREE.InstancedInterleavedBuffer;
  private readonly inputs: (typeof INPUTS)["sprite" | "strip"];
  private batch: Batch | null = null;
  private readonly behind: Behind;

  constructor(info: RendererInfo, uploads: Uploads, lamps: LampUniforms = lampUniforms(), behind = new Behind()) {
    this.info = info;
    this.behind = behind;
    this.inputs = info.strip ? INPUTS.strip : INPUTS.sprite;
    const uses = info.textures.slice(0, MAX_TEXTURES);
    const uniforms: Record<string, THREE.IUniform> = {
      ...(info.lit && lamps),
      clip: { value: new THREE.Matrix4() },
      eye: { value: new THREE.Vector3() },
      forward: { value: new THREE.Vector3() },
      up: { value: new THREE.Vector3() },
      sizes: { value: new THREE.Vector4() },
      center: { value: new THREE.Vector2() },
      depthBias: { value: 0 },
      ...(!info.strip && { pull: { value: info.pull } }),
      fadeDot: { value: new THREE.Vector2(...info.fade_dot) },
      orientation: { value: info.orientation },
      gammaColors: { value: info.gamma_colors },
      sheetFps: { value: info.animate_in_fps },
      sheetBlend: { value: info.blend_frames },
      sheetRate: { value: info.animation_rate },
      light: { value: new THREE.Vector3(...LIGHTS.map) },
      alphaWindow: { value: new THREE.Vector2(0, 1) },
      blendMode: { value: BLEND[info.blend] },
      softness: { value: 0 },
      hsv: { value: new THREE.Vector3() },
      steps: { value: 1 },
      limited: { value: info.strip?.limited ?? false },
      alongV: { value: info.strip?.along ?? false },
      vWorld: { value: new THREE.Vector2(0, 1) },
    };
    for (const u of ["selfIllum", "diffuse", "overbright", "addSelf", "desaturation"]) uniforms[u] = { value: 0 };
    uses.forEach((use, i) => {
      const map = use.texture == null ? null : uploads.picture(use.texture, info.blend !== "mod2x" && !info.as_stored, use.clamp || (info.strip?.clamp_v ? "v" : false));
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
    const bumps = info.relief && uploads.picture(info.relief.texture, false, uses[0]?.clamp ?? false);
    if (info.relief && bumps) {
      const sheet = uploads.sheet(info.relief.texture);
      Object.assign(uniforms, { relief: { value: bumps }, reliefStrength: { value: info.relief.strength }, reliefSheet: { value: sheet }, hasReliefSheet: { value: sheet != null } });
    }
    const moves = info.motion && uploads.picture(info.motion.texture, false, uses[0]?.clamp ?? false);
    if (info.motion && moves) {
      const sheet = uploads.sheet(info.motion.texture);
      Object.assign(uniforms, { motion: { value: moves }, motionReach: { value: new THREE.Vector2() }, motionSheet: { value: sheet }, hasMotionSheet: { value: sheet != null } });
    }
    if (info.outline) {
      const { color, alpha, start0, start1, end0, end1 } = info.outline;
      Object.assign(uniforms, { outline: { value: new THREE.Vector4(...color, alpha) }, band: { value: new THREE.Vector4(start0, start1, end0, end1) } });
    }
    if (info.soft_edges) uniforms.softEdge = { value: new THREE.Vector2(info.soft_edges.end, info.soft_edges.start) };
    if (splits(info)) Object.assign(uniforms, behind.parts);
    if (info.refract) Object.assign(uniforms, { behind: behind.copy, bending: behind.bending, pixel: behind.pixel, bends: { value: 0 } });
    const look = { ...info, textures: uses, relief: bumps && info.relief, motion: moves && info.motion };
    // A texture that did not arrive draws nothing for its entry.
    const drawn = { ...look, textures: uses.map((u, i) => ({ ...u, texture: uniforms[`map${i}`].value ? u.texture : null })) };
    const mod2x = info.blend === "mod2x";
    const lighten = info.blend === "lighten";
    const material = new THREE.RawShaderMaterial({
      glslVersion: THREE.GLSL3,
      uniforms,
      vertexShader: info.strip ? stripVertex(look) : spriteVertex(look),
      fragmentShader: spriteFragment(drawn, info.strip != null),
      transparent: true,
      side: THREE.DoubleSide,
      // Only models hide sprites.
      depthTest: info.depth_test,
      depthFunc: info.behind ? THREE.GreaterDepth : THREE.LessEqualDepth,
      depthWrite: false,
      blending: THREE.CustomBlending,
      blendEquation: lighten ? THREE.MaxEquation : THREE.AddEquation,
      blendEquationAlpha: THREE.AddEquation,
      blendSrc: mod2x ? THREE.DstColorFactor : THREE.OneFactor,
      blendDst: mod2x ? THREE.SrcColorFactor : THREE.OneMinusSrcAlphaFactor,
      // How much of the scene the layer over it hides.
      blendSrcAlpha: THREE.OneFactor,
      blendDstAlpha: THREE.OneMinusSrcAlphaFactor,
    });
    const geometry = new THREE.InstancedBufferGeometry();
    const [corners, faces] = ladder(info.strip?.along ? MAX_STEPS : 1);
    geometry.setAttribute("corner", new THREE.BufferAttribute(corners, 2));
    geometry.setIndex(faces);
    geometry.instanceCount = 0;
    this.mesh = new THREE.Mesh(geometry, material);
    this.mesh.frustumCulled = false;
    if (info.refract) this.mesh.onBeforeRender = (renderer) => {
      if (!geometry.instanceCount) return;
      behind.take(renderer);
      material.uniformsNeedUpdate = true;
    };
    if (info.refract) {
      const { vertexShader, side, depthTest, depthFunc } = material;
      // The nearest stays.
      const fragmentShader = spriteFragment({ ...drawn, refract: null }, info.strip != null, true);
      behind.add(this.mesh, new THREE.RawShaderMaterial({ glslVersion: THREE.GLSL3, uniforms, vertexShader, fragmentShader, side, depthTest, depthFunc, depthWrite: false, transparent: true, blending: THREE.CustomBlending, blendEquation: THREE.MaxEquation, blendSrc: THREE.OneFactor, blendDst: THREE.OneFactor }));
    }
    this.grow(64);
  }

  private grow(room: number) {
    this.room = room;
    const g = this.mesh.geometry;
    const { layout, floats, bytes } = this.inputs;
    const buffer = (all: Float32Array | Uint8Array, each: number) => new THREE.InstancedInterleavedBuffer(all, each).setUsage(THREE.DynamicDrawUsage) as THREE.InstancedInterleavedBuffer;
    this.records = buffer(new Float32Array(room * layout.floats), layout.floats);
    this.bytes = buffer(new Uint8Array(room * bytes.length * 4), bytes.length * 4);
    // Else the old buffers stay on the graphics card.
    g.dispose();
    for (const [name, size, at] of floats) g.setAttribute(name, new THREE.InterleavedBufferAttribute(this.records, size, at));
    bytes.forEach(([name], i) => g.setAttribute(name, new THREE.InterleavedBufferAttribute(this.bytes, 4, i * 4, true)));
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
    if (batch.strip) u.vWorld.value.set(batch.strip.add, batch.strip.times);
    // With a window the edge is half as wide.
    u.softness.value = p.alphaSoftness * (this.info.cut?.window ? 0.5 : 1);
    u.alphaWindow.value.set(p.alphaToZero, p.alphaToOne);
    u.hsv.value.set(p.hue, p.saturation, p.value);
    for (const k of ["selfIllum", "diffuse", "overbright", "addSelf", "desaturation", "depthBias"] as const) u[k].value = p[k];
    const reach = this.info.motion?.reach;
    if (reach) u.motionReach?.value.set(reach[0] * p.motionU, reach[1] * p.motionV);
    if (this.info.refract) u.bends.value = p.bends;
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

  /** Puts the records on the graphics card in the order for this camera; `focal` is how large it shows things. */
  place(clip: THREE.Matrix4, eye: THREE.Vector3, forward: THREE.Vector3, up: THREE.Vector3, focal = 1) {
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
    if (b.strip && this.info.strip?.along) {
      const all = bounds(b);
      const size = (all.radius * focal) / Math.max(eye.distanceTo(new THREE.Vector3(...all.center)), 1e-6);
      u.steps.value = ropeSteps(size, b.strip.particles, this.info.strip.step_scale, this.info.strip.steps);
      this.mesh.geometry.setDrawRange(0, u.steps.value * 6);
    }
    const order = drawOrder(b.floats, b.count, this.info, [eye.x, eye.y, eye.z]);
    const { layout, bytes: parts } = this.inputs;
    const [floats, bytes] = [this.records.array as Float32Array, this.bytes.array as Uint8Array];
    if (!order) floats.set(b.floats);
    for (let i = 0; i < b.count; i++) {
      const from = order ? order[i] : i;
      if (order) floats.set(b.floats.subarray(from * layout.floats, (from + 1) * layout.floats), i * layout.floats);
      for (let p = 0; p < parts.length; p++) {
        const at = (from * layout.floats + parts[p][1]) * 4;
        for (let k = 0; k < 4; k++) bytes[(i * parts.length + p) * 4 + k] = b.bytes[at + k];
      }
    }
    this.records.clearUpdateRanges();
    this.records.addUpdateRange(0, b.count * layout.floats);
    this.records.needsUpdate = true;
    this.bytes.clearUpdateRanges();
    this.bytes.addUpdateRange(0, b.count * parts.length * 4);
    this.bytes.needsUpdate = true;
    this.mesh.geometry.instanceCount = b.count;
  }

  dispose() {
    this.behind.remove(this.mesh);
    this.mesh.geometry.dispose();
    this.mesh.material.dispose();
  }
}

/** Puts the layers in order. What multiplies changes only the scene, and other particles lie over that, so it is under them all.
 * Where something bends the scene, others are behind it and in the scene too, and all keep their turns. */
export function putInOrder(layers: Pick<Layer, "info" | "mesh">[]) {
  const bent = layers.filter((l) => l.info.refract && l.mesh.geometry.instanceCount).map((l) => l.info.glow);
  for (const { info, mesh } of layers) mesh.renderOrder = splits(info) || info.refract || bent.includes(info.glow) ? TURNS + info.turn : UNDER;
}

/** The model as a shadow of itself: every surface lets nearly all through. */
export function faint(model: THREE.Object3D, lamps: LampUniforms = lampUniforms()): THREE.Object3D {
  model.traverse((o) => {
    if (!(o instanceof THREE.Mesh)) return;
    for (const m of [o.material].flat() as THREE.MeshStandardMaterial[]) {
      m.map?.dispose();
      m.dispose();
    }
    o.material = shade(lamps, INCH);
    o.frustumCulled = false;
  });
  return model;
}

/** Puts the bones of a model where they are after `seconds`; a model with other bones stays as it is. */
export function pose(model: THREE.Object3D, motion: Motion, seconds: number) {
  const { bones, moments, values } = motion;
  const at = (seconds / motion.seconds - Math.floor(seconds / motion.seconds)) * (moments - 1);
  const [now, next] = [Math.floor(at), Math.min(Math.floor(at) + 1, moments - 1)].map((m) => m * bones * 8);
  const part = at - Math.floor(at);
  const all = new Set<THREE.Skeleton>();
  model.traverse((o) => o instanceof THREE.SkinnedMesh && all.add(o.skeleton));
  const [turn, place] = [new THREE.Quaternion(), new THREE.Vector3()];
  for (const s of all) {
    if (s.bones.length !== bones) continue;
    s.bones.forEach((b, i) => {
      const [from, to] = [now + i * 8, next + i * 8];
      b.quaternion.fromArray(values, from).slerp(turn.fromArray(values, to), part);
      b.position.fromArray(values, from + 4).lerp(place.fromArray(values, to + 4), part);
      b.scale.setScalar(values[from + 7] + (values[to + 7] - values[from + 7]) * part);
    });
  }
}

/** How far a whole effect counts as being from `eye`. */
export const farOff = ([x, y, z, more]: ArrayLike<number> & Iterable<number>, eye: THREE.Vector3) => Math.max(eye.distanceTo(new THREE.Vector3(x, y, z)) + more, 0);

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
  /** Whom the effect plays on, faint and behind it. */
  private hero = new THREE.Group();
  private motion: Motion | null = null;
  private layers: Layer[] = [];
  private cables: Cable[] = [];
  /** The models of what is seen, and of what only glows. */
  private statues: Statues[] = [];
  private turns = new Map<number, number>();
  /** The lights of the frame, for all that they fall on. */
  private lamps = lampUniforms();
  private ground = new Floor(this.lamps);
  /** Before what is seen, and before what only glows. */
  private behind = [new Behind(), new Behind()];
  private uploads: Uploads | null = null;
  private frame: Frame | null = null;
  /** Renderers seen as a glow alone. */
  private glows = new Set<number>();
  private seen: (renderer: number) => boolean = () => true;
  private watch: ResizeObserver;
  private host: HTMLElement;

  constructor(host: HTMLElement) {
    this.host = host;
    this.renderer = new THREE.WebGLRenderer({ antialias: false, alpha: false, depth: false, powerPreference: "high-performance" });
    // A layer over the scene begins clear.
    this.renderer.setClearAlpha(0);
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    this.renderer.setOpaqueSort(() => 0);
    this.renderer.setTransparentSort((a, b) => a.renderOrder - b.renderOrder);
    this.renderer.info.autoReset = true;
    host.appendChild(this.renderer.domElement);
    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.screenSpacePanning = true;
    this.controls.addEventListener("change", () => (this.stale = true));
    const lines = this.grid.material as THREE.LineBasicMaterial;
    Object.assign(lines, { transparent: true, opacity: 0.5, depthWrite: false });
    this.scene.add(this.ground.group, this.grid, this.hero);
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

  /** A model that stands at the origin, or nobody. */
  stands(model: THREE.Object3D | null) {
    this.hero.traverse((o) => {
      if (!(o instanceof THREE.Mesh)) return;
      o.geometry.dispose();
      (o.material as THREE.Material).dispose();
      if (o instanceof THREE.SkinnedMesh) o.skeleton.dispose();
    });
    this.hero.clear();
    if (model) this.hero.add(faint(model, this.lamps));
    this.moves(this.motion);
  }

  /** How whoever stands there moves; null: not at all. */
  moves(motion: Motion | null) {
    this.motion = motion;
    if (motion) pose(this.hero, motion, this.frame?.time ?? 0);
    this.stale = true;
  }

  exposure(v: number) {
    this.finish.exposure = v;
    this.stale = true;
  }

  lit(by: Light) {
    this.light = by;
    this.layers.forEach((l) => l.lit(by));
    [...this.statues, ...this.cables, this.ground].forEach((s) => s.light(LIGHTS[by]));
    this.stale = true;
  }

  /** Stands where the whole effect is seen. */
  aim(probe: Probe | null) {
    this.stand([0, 0, 0], probe?.distance ?? 200);
  }

  /** Stands before what a frame shows. `room`: so many times as far away as it takes. */
  aimAt(frame: Frame, room = 1) {
    const f = framing(frame, (n) => this.layers.some((l) => l.info.index === n && l.info.strip?.limited), (n) => this.layers.find((l) => l.info.index === n)?.info.pull ?? 0);
    if (f) this.stand(f.center, f.distance * room);
    return !!f;
  }

  /** Width by height of the picture. */
  get aspect(): number {
    return this.camera.aspect;
  }

  /** Steps back until all within `distance` round the origin is seen, from the side it stands on; never nearer. */
  widen(distance: number) {
    const { target } = this.controls;
    const off = this.camera.position.clone().sub(target);
    const need = distance * INCH;
    if (off.length() - target.length() >= need) return;
    const to = off.setLength(Math.max(off.length(), need)).clone();
    this.stand([0, 0, 0], to.length() / INCH);
    this.camera.position.copy(to);
    this.controls.update();
    this.stale = true;
  }

  /** Stands where the other one does. */
  follow(other: EffectScene) {
    this.controls.target.copy(other.controls.target);
    this.camera.position.copy(other.camera.position);
    this.controls.update();
    // The floor and how far is seen go by the distance it stood at.
    if (this.square === other.square && this.camera.near === other.camera.near) return;
    this.grid.scale.copy(other.grid.scale);
    this.camera.near = other.camera.near;
    this.camera.far = other.camera.far;
    this.camera.updateProjectionMatrix();
    this.stale = true;
  }

  /** Goes so many times as near to what it looks at. */
  nearer(times: number) {
    this.camera.position.sub(this.controls.target).divideScalar(times).add(this.controls.target);
    this.controls.update();
  }

  /** The background a frame shows best on, as seen from here. */
  clearest(frame: Frame): Backdrop {
    const [was, shown] = [this.scene.background, this.frame];
    const seen = (b: Backdrop) => {
      this.scene.background = seenAs(BACKDROPS[b]);
      this.show(null);
      const empty = this.small();
      this.show(frame);
      return seenIn(empty, this.small());
    };
    const best = clearer(seen("dark"), seen("grey"));
    this.scene.background = was;
    this.show(shown);
    return best;
  }

  /** The picture in few pixels. */
  private small(): Uint8ClampedArray {
    this.stale = true;
    this.draw();
    const c = document.createElement("canvas");
    [c.width, c.height] = [160, 120];
    const g = c.getContext("2d", { willReadFrequently: true })!;
    g.drawImage(this.renderer.domElement, 0, 0, c.width, c.height);
    return g.getImageData(0, 0, c.width, c.height).data;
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

  load(info: Playable, textures: (TexturePacket | null)[], models: (PiecePacket[] | null)[] = []) {
    this.clear();
    const uploads = (this.uploads = new Uploads(textures));
    const picture = (texture: number, srgb: boolean) => uploads.picture(texture, srgb, false);
    if (info.models.length) this.statues = [this.scene, this.glow].map((scene, glow) => {
      const s = new Statues(models, info.surfaces, picture, { ...this.lamps, ...this.behind[glow].parts });
      scene.add(s.group);
      return s;
    });
    this.glows = new Set(info.renderers.filter((r) => r.glow).map((r) => r.index));
    this.cables = info.renderers.flatMap((r) => (r.draws === "cables" && r.surface != null ? [new Cable(r, info.surfaces[r.surface], picture, { ...this.lamps, ...this.behind[r.glow ? 1 : 0].parts })] : []));
    this.layers = info.renderers.filter((r) => r.draws === "sprites" || r.draws === "strips").map((r) => new Layer(r, uploads, this.lamps, this.behind[r.glow ? 1 : 0]));
    this.ground.load(info.decals, picture);
    this.cables.forEach((c) => (c.mesh.renderOrder = CABLES));
    putInOrder(this.layers);
    this.turns = new Map(info.renderers.map((r) => [r.index, r.turn]));
    [...this.cables, ...this.layers].forEach((l) => (l.info.glow ? this.glow : this.scene).add(l.mesh));
    this.lit(this.light);
    this.stale = true;
  }

  clear() {
    for (const l of [...this.layers, ...this.cables]) {
      l.mesh.removeFromParent();
      l.dispose();
    }
    for (const s of this.statues) {
      s.group.removeFromParent();
      s.dispose();
    }
    [this.layers, this.cables, this.statues] = [[], [], []];
    this.ground.clear();
    this.behind.forEach((b) => b.dispose());
    this.lamps.lampCount.value = 0;
    this.uploads?.dispose();
    this.uploads = null;
    this.frame = null;
    this.stale = true;
  }

  show(frame: Frame | null) {
    this.frame = frame;
    if (this.motion && this.hero.children.length) pose(this.hero, this.motion, frame?.time ?? 0);
    const own = <B extends { renderer: number }>(all: B[] | undefined, index: number) => (this.seen(index) && all?.find((b) => b.renderer === index)) || null;
    for (const l of this.layers) l.show(own(frame?.batches, l.info.index));
    for (const c of this.cables) c.show(own(frame?.cables, c.info.index));
    const all = <B extends { renderer: number }>(b: B[] | undefined) => (b ?? []).filter((b) => this.seen(b.renderer));
    setLamps(this.lamps, all(frame?.lights).flatMap((l) => l.lamps));
    this.ground.show(all(frame?.decals).flatMap((d) => d.marks));
    this.statues.forEach((s, glow) => s.show(all(frame?.models).filter((m) => this.glows.has(m.renderer) === !!glow).map((m) => ({ items: m.items, bones: m.bones, turn: this.turns.get(m.renderer) ?? 0 })), frame?.time));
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

  /** Puts what is drawn now into another picture. */
  paint(to: CanvasRenderingContext2D, x: number, y: number, w: number, h: number) {
    this.stale = true;
    this.draw();
    to.drawImage(this.renderer.domElement, x, y, w, h);
  }

  /** What is drawn now, as a picture for an `img`. */
  picture(): string {
    this.stale = true;
    this.draw();
    return this.renderer.domElement.toDataURL("image/webp", 0.85);
  }

  /** Where it is looked at from. */
  view(): Camera {
    this.camera.updateMatrixWorld();
    const up = Math.tan((this.camera.fov * Math.PI) / 360);
    return {
      eye: toGame(this.camera.position, 1 / INCH).toArray(),
      forward: toGame(this.camera.getWorldDirection(new THREE.Vector3())).toArray(),
      up: toGame(new THREE.Vector3(0, 1, 0).applyQuaternion(this.camera.quaternion)).toArray(),
      wide: [up * this.camera.aspect, up],
    };
  }

  draw() {
    if (!this.stale) return;
    this.stale = false;
    this.camera.updateMatrixWorld();
    const clip = new THREE.Matrix4().multiplyMatrices(this.camera.projectionMatrix, this.camera.matrixWorldInverse).multiply(TO_PAGE);
    const eye = toGame(this.camera.position, 1 / INCH);
    const forward = toGame(this.camera.getWorldDirection(new THREE.Vector3())).normalize();
    const up = toGame(new THREE.Vector3(0, 1, 0).applyQuaternion(this.camera.quaternion)).normalize();
    for (const s of [this.ground, ...this.cables]) s.place({ clip, eye });
    for (const s of this.statues) s.place({ clip, eye }, this.frame ? farOff(this.frame.sort, eye) : undefined);
    for (const l of this.layers) l.place(clip, eye, forward, up, this.camera.projectionMatrix.elements[5]);
    putInOrder(this.layers);
    for (const [i, scene, target] of [[0, this.scene, this.finish.frame], [1, this.glow, this.finish.glow]] as const) {
      this.behind[i].draw(this.renderer, scene, this.camera, target);
    }
    this.finish.show(this.renderer);
  }

  dispose() {
    this.clear();
    this.stands(null);
    this.ground.dispose();
    this.watch.disconnect();
    this.controls.dispose();
    this.grid.dispose();
    this.finish.dispose();
    this.renderer.dispose();
    // Browsers keep only so many pictures; a removed one still counts until it is collected.
    this.renderer.forceContextLoss();
    this.renderer.domElement.remove();
  }
}
