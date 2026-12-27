// What the game does with the finished picture: a wide glow round what is bright, then a fixed tone curve.
import * as THREE from "three";
import { BLOOM_BLUR, BLOOM_JOIN, BLOOM_SOURCE, BLOOM_WEIGHTS, OUTPUT_FRAGMENT, OUTPUT_VERTEX } from "./shaders.ts";

const target = (depthBuffer = false) => new THREE.WebGLRenderTarget(1, 1, { type: THREE.HalfFloatType, depthBuffer, stencilBuffer: depthBuffer, generateMipmaps: false });
type Level = { ready: THREE.WebGLRenderTarget; half: THREE.WebGLRenderTarget };

export class Finish {
  /** The frame in linear light. */
  readonly frame = target(true);
  /** What is only seen as glow, a quarter as wide. */
  readonly glow = target(true);
  /** Each half as wide as the one before; the first is a quarter of the frame. */
  private levels: Level[] = BLOOM_WEIGHTS.map(() => ({ ready: target(), half: target() }));
  private mesh: THREE.Mesh<THREE.BufferGeometry, THREE.RawShaderMaterial>;
  private camera = new THREE.Camera();
  private source = this.pass(BLOOM_SOURCE, { map: null, glow: null, texel: new THREE.Vector2() });
  private blur = this.pass(BLOOM_BLUR, { map: null, along: new THREE.Vector2() });
  private join = this.pass(BLOOM_JOIN, { own: null, wider: null, weights: new THREE.Vector2() });
  private last = this.pass(OUTPUT_FRAGMENT, { map: null, bloom: null, exposure: 1 });

  constructor() {
    const whole = new THREE.BufferGeometry();
    whole.setAttribute("corner", new THREE.BufferAttribute(new Float32Array([0, 0, 1, 0, 0, 1, 1, 1]), 2));
    whole.setIndex([0, 1, 2, 2, 1, 3]);
    this.mesh = new THREE.Mesh(whole, this.last);
    this.mesh.frustumCulled = false;
  }

  private pass(fragmentShader: string, values: Record<string, unknown>) {
    const uniforms = Object.fromEntries(Object.entries(values).map(([k, value]) => [k, { value }]));
    return new THREE.RawShaderMaterial({ glslVersion: THREE.GLSL3, uniforms, vertexShader: OUTPUT_VERTEX, fragmentShader, depthTest: false, depthWrite: false });
  }

  setSize(width: number, height: number) {
    const part = (n: number, by: number) => Math.max(1, Math.round(n / by));
    this.frame.setSize(width, height);
    this.glow.setSize(part(width, 4), part(height, 4));
    this.levels.forEach((l, i) => [l.ready, l.half].forEach((t) => t.setSize(part(width, 4 << i), part(height, 4 << i))));
  }

  set exposure(v: number) {
    this.last.uniforms.exposure.value = v;
  }

  private draw(renderer: Pick<THREE.WebGLRenderer, "render" | "setRenderTarget">, material: THREE.RawShaderMaterial, to: THREE.WebGLRenderTarget | null, values: Record<string, unknown>) {
    for (const k in values) material.uniforms[k].value = values[k];
    this.mesh.material = material;
    renderer.setRenderTarget(to);
    renderer.render(this.mesh, this.camera);
  }

  /** Puts `frame` and `glow` on the screen. */
  show(renderer: Pick<THREE.WebGLRenderer, "render" | "setRenderTarget">) {
    const texel = (t: THREE.WebGLRenderTarget) => new THREE.Vector2(1 / t.width, 1 / t.height);
    this.levels.forEach(({ ready, half }, i) => {
      const from = i ? this.levels[i - 1].ready : ready;
      if (!i) this.draw(renderer, this.source, ready, { map: this.frame.texture, glow: this.glow.texture, texel: texel(this.frame) });
      const { x, y } = texel(ready);
      this.draw(renderer, this.blur, half, { map: from.texture, along: new THREE.Vector2(x, 0) });
      this.draw(renderer, this.blur, ready, { map: half.texture, along: new THREE.Vector2(0, y) });
    });
    let [wider, share] = [this.levels[this.levels.length - 1].ready, BLOOM_WEIGHTS[BLOOM_WEIGHTS.length - 1]];
    for (let i = this.levels.length - 2; i >= 0; i--) {
      const { ready, half } = this.levels[i];
      this.draw(renderer, this.join, half, { own: ready.texture, wider: wider.texture, weights: new THREE.Vector2(BLOOM_WEIGHTS[i], share) });
      [wider, share] = [half, 1];
    }
    this.draw(renderer, this.last, null, { map: this.frame.texture, bloom: wider.texture });
  }

  dispose() {
    [this.source, this.blur, this.join, this.last].forEach((m) => m.dispose());
    [this.frame, this.glow, ...this.levels.flatMap((l) => [l.ready, l.half])].forEach((t) => t.dispose());
    this.mesh.geometry.dispose();
  }
}
