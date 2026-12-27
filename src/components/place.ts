import { BackSide, BoxGeometry, CubeTexture, DataTexture, HalfFloatType, LinearFilter, Mesh, PMREMGenerator, Scene, ShaderMaterial, type WebGLRenderer } from "three";
import { call } from "../lib/call";

const SIDE = 256;

/** The six sides of the place as the game stores them; null where the game has none. */
let sides: Promise<Uint16Array<ArrayBuffer>[] | null> | undefined;

function load() {
  return (sides ??= call<ArrayBuffer>("preview_place").then((all) => {
    const each = SIDE * SIDE * 4;
    return all.byteLength === each * 12 ? Array.from({ length: 6 }, (_, i) => new Uint16Array(all, i * each * 2, each)) : null;
  }, () => null));
}

/** Lets what shines in `scene` reflect the place where the game tries out its heroes. Returns what lets go of it. */
export function reflectPlace(renderer: WebGLRenderer, scene: Scene, changed: () => void): () => void {
  let gone = false;
  let free = () => {};
  void load().then((six) => {
    if (gone || !six) return;
    const cube = new CubeTexture(six.map((s) => new DataTexture(s, SIDE, SIDE)) as never);
    Object.assign(cube, { type: HalfFloatType, magFilter: LinearFilter, minFilter: LinearFilter, generateMipmaps: false, needsUpdate: true });
    for (const s of cube.image as unknown as DataTexture[]) s.type = HalfFloatType;
    // Up is z in the game.
    const wall = new ShaderMaterial({
      side: BackSide, depthWrite: false, toneMapped: false, uniforms: { cube: { value: cube } },
      vertexShader: "varying vec3 way; void main() { way = position; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }",
      fragmentShader: "uniform samplerCube cube; varying vec3 way; void main() { gl_FragColor = vec4(textureCube(cube, way.zxy).rgb, 1.0); }",
    });
    const around = new Scene();
    const box = new BoxGeometry(10, 10, 10);
    around.add(new Mesh(box, wall));
    const maker = new PMREMGenerator(renderer);
    const baked = maker.fromScene(around);
    [maker, wall, box, cube].forEach((x) => x.dispose());
    free = () => baked.dispose();
    scene.userData.place = baked.texture;
    changed();
  });
  return () => {
    gone = true;
    free();
  };
}
