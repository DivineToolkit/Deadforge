import { CustomToneMapping, Light, ShaderChunk, type Scene, type WebGLRenderer } from "three";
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
  for (const o of scene.children) if (o instanceof Light) o.intensity *= LIGHT * strength;
}
