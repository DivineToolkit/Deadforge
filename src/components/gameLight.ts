import { CustomBlending, CustomToneMapping, DepthTexture, DoubleSide, Light, Material, Matrix4, Mesh, MeshBasicMaterial, OneFactor, OneMinusSrcAlphaFactor, ShaderChunk, SrcAlphaFactor, Vector2, Vector4, WebGLRenderTarget, type Camera, type MeshPhysicalMaterial, type MeshStandardMaterial, type Scene, type Texture, type WebGLRenderer } from "three";
import { CURVE } from "../effects/shaders.ts";

/** How strong the preview's lights are under the game's curve, so that a lit grey looks as a film curve showed it. */
export const LIGHT = 0.65;

// The game's curve, for each channel on its own: what glows keeps its hue. In the place kept free for a page's own curve.
ShaderChunk.tonemapping_pars_fragment = ShaderChunk.tonemapping_pars_fragment.replace(
  "vec3 CustomToneMapping( vec3 color ) { return color; }",
  `vec3 CustomToneMapping( vec3 color ) {
    vec3 x = clamp(toneMappingExposure * ${CURVE.frame} * color, 0.0, ${CURVE.white});
    return clamp(x * (${CURVE.a} * x + ${CURVE.cb}) / (x * (${CURVE.a} * x + ${CURVE.b}) + ${CURVE.df}) / ${CURVE.end}, 0.0, 1.0);
  }`);

/** Shows a scene through the game's curve. Call it once its lights are in place. */
export function gameLight(renderer: WebGLRenderer, scene: Scene, strength = 1) {
  renderer.toneMapping = CustomToneMapping;
  renderer.toneMappingExposure = 1;
  scene.environmentIntensity = LIGHT * strength;
  for (const o of scene.children) if (o instanceof Light) {
    o.intensity *= LIGHT * strength;
    // Without lights in the measuring picture three takes them as changed, and checks every material anew.
    o.layers.enable(DEPTH_LAYER);
    o.layers.enable(GLASS_LAYER);
  }
  measure(scene);
}

/** The layer of what is measured: characters that keep their rim light to their outer edges. */
export const DEPTH_LAYER = 5;
/** How far the nearest surface is, and the camera that saw it. Only there while a picture is drawn. */
export const depth = { dfDepth: { value: null as DepthTexture | null }, dfLens: { value: new Matrix4() } };
/** The layer of glass, measured for the places it covers. */
export const GLASS_LAYER = 6;
/** How far the nearest glass is, 1 where there is none. Only there while a picture is drawn. */
export const cover = { dfCover: { value: null as DepthTexture | null } };
/** The size of the picture being drawn. */
export const screen = { dfScreen: { value: new Vector2(1, 1) } };
/** What stands around, for what shines; `dfPlaced` is 0 while there is only the light. */
export const around = { dfPlace: { value: null as Texture | null }, dfPlaced: { value: 0 } };
/** The most pixels of the picture that glass shows: everything opaque is drawn once more for it. */
const GLASS_PIXELS = 1_400_000;

/** For a floor grid: blended, and yet among the solid things, for only those show through glass. */
export const GRID = {
  depthWrite: false, blending: CustomBlending,
  blendSrc: SrcAlphaFactor, blendDst: OneMinusSrcAlphaFactor, blendSrcAlpha: OneFactor, blendDstAlpha: OneMinusSrcAlphaFactor,
} as const;

/** The materials that cut out in their own way, by the material they stand in for. Their maker disposes of them. */
export const cuts = new WeakMap<Material, MeshBasicMaterial | MeshStandardMaterial>();

function measure(scene: Scene) {
  const targets: WebGLRenderTarget[] = [];
  let busy = false;
  const copy = new Vector4();
  const flat = new MeshBasicMaterial({ side: DoubleSide, colorWrite: false });
  const none = new MeshBasicMaterial({ visible: false });
  const plain = new WeakMap<Material, MeshBasicMaterial>();

  // What a material leaves of its surface: hair and fur are cut out of cards.
  function solid(mat: Material) {
    const { map, alphaTest, opacity, vertexColors } = mat as MeshBasicMaterial;
    if (!(alphaTest > 0)) return flat;
    const own = cuts.get(mat);
    if (own) return Object.assign(own, { map, alphaTest, opacity });
    if (!map) return flat;
    let cut = plain.get(mat);
    if (!cut) {
      const made = cut = new MeshBasicMaterial({ side: DoubleSide, colorWrite: false, vertexColors });
      plain.set(mat, made);
      mat.addEventListener("dispose", () => made.dispose());
    }
    return Object.assign(cut, { map, alphaTest, opacity });
  }
  scene.onBeforeRender = (renderer: WebGLRenderer, _: unknown, camera: Camera) => {
    if (busy) return;
    around.dfPlace.value = scene.userData.place ?? null;
    around.dfPlaced.value = scene.userData.place ? 1 : 0;
    const size = renderer.getDrawingBufferSize(screen.dfScreen.value);
    // On a camera that is not one of several, three takes only the size of that picture from here.
    const small = Math.min(1, Math.sqrt(GLASS_PIXELS / (size.x * size.y)));
    (camera as Camera & { viewport?: Vector4 }).viewport = copy.set(0, 0, Math.ceil(size.x * small), Math.ceil(size.y * small));
    const far = pass(0, DEPTH_LAYER, solid);
    const glass = pass(1, GLASS_LAYER, m => ((m as MeshPhysicalMaterial).transmission ? solid(m) : none));
    // Each pass ends a picture, which clears both.
    depth.dfDepth.value = far;
    cover.dfCover.value = glass;
    depth.dfLens.value.copy(camera.projectionMatrix);

    function pass(at: number, layer: number, as: (mat: Material) => Material) {
      const seen: [Mesh, Mesh["material"]][] = [];
      scene.traverseVisible(o => { if (o instanceof Mesh && o.layers.isEnabled(layer)) seen.push([o, o.material]); });
      if (!seen.length) return null;
      const target = targets[at] ??= new WebGLRenderTarget(size.x, size.y, { depthTexture: new DepthTexture(size.x, size.y) });
      target.setSize(size.x, size.y);
      const { mask } = camera.layers;
      const shown = renderer.getRenderTarget();
      busy = true;
      camera.layers.set(layer);
      for (const [mesh, own] of seen) mesh.material = Array.isArray(own) ? own.map(as) : as(own);
      renderer.setRenderTarget(target);
      renderer.render(scene, camera);
      renderer.setRenderTarget(shown);
      for (const [mesh, own] of seen) mesh.material = own;
      camera.layers.mask = mask;
      busy = false;
      return target.depthTexture;
    }
  };
  // The next picture may be another viewer's, and one that is closed is not to be held here.
  scene.onAfterRender = () => { depth.dfDepth.value = cover.dfCover.value = null; };
}
