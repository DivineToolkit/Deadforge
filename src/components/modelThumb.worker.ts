// Draws pictures of models on a thread of its own, so the app stays smooth meanwhile: one small
// renderer, used for one model at a time.
type Kit = { draw: (glb: ArrayBuffer, shader: boolean) => Promise<string> };
let kit: Promise<Kit> | null = null;

async function build(): Promise<Kit> {
  const THREE = await import("three");
  const { GLTFLoader } = await import("three/examples/jsm/loaders/GLTFLoader.js");
  const { characterShader } = await import("./characterShader");
  const { gameLight } = await import("./gameLight");
  const { asPicture } = await import("../lib/asPicture");
  const { RoomEnvironment } = await import("three/examples/jsm/environments/RoomEnvironment.js");
  const SIZE = 320;
  const canvas = new OffscreenCanvas(SIZE, SIZE);
  const r = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: true, stencil: true });
  r.setSize(SIZE, SIZE, false);
  r.outputColorSpace = THREE.SRGBColorSpace;
  r.setClearColor(0, 0);
  const scene = new THREE.Scene();
  const pm = new THREE.PMREMGenerator(r);
  scene.environment = pm.fromScene(new RoomEnvironment(), 0.04).texture;
  pm.dispose();
  scene.add(new THREE.HemisphereLight(0xf2ecff, 0x1a1424, 0.5));
  const key = new THREE.DirectionalLight(0xfff4e8, 1.8);
  key.position.set(2.5, 4, 3);
  scene.add(key);
  const rim = new THREE.DirectionalLight(0xb27cff, 1.4);
  rim.position.set(-3, 2.5, -3.5);
  scene.add(rim);
  gameLight(r, scene, 1.05);
  const cam = new THREE.PerspectiveCamera(30, 1, 0.01, 5000);
  const flat = new OffscreenCanvas(SIZE, SIZE);
  const paper = flat.getContext("2d")!;
  const seen = new Uint8Array(SIZE * SIZE * 4);
  const loader = new GLTFLoader();
  return {
    async draw(glb, shader) {
      const gltf = await loader.parseAsync(glb, "");
      const root = gltf.scene;
      const effect = characterShader(gltf, () => {});
      try {
        await effect.set(shader);
        scene.add(root);
        root.updateMatrixWorld(true);
        const box = new THREE.Box3().setFromObject(root);
        if (box.isEmpty()) return "";
        const c = box.getCenter(new THREE.Vector3());
        const size = box.getSize(new THREE.Vector3());
        // Three quarters from the front, close enough to fill the picture.
        const dir = new THREE.Vector3(0.55, 0.32, 1).normalize();
        const right = new THREE.Vector3(0, 1, 0).cross(dir).normalize();
        const up = dir.clone().cross(right);
        const tan = Math.tan((cam.fov * Math.PI) / 360);
        let dist = 0;
        const h = size.clone().multiplyScalar(0.5);
        for (let i = 0; i < 8; i++) {
          const p = new THREE.Vector3(i & 1 ? h.x : -h.x, i & 2 ? h.y : -h.y, i & 4 ? h.z : -h.z);
          dist = Math.max(dist, p.dot(dir) + Math.max(Math.abs(p.dot(right)), Math.abs(p.dot(up))) / tan);
        }
        dist *= 1.06;
        cam.position.copy(c).addScaledVector(dir, dist);
        cam.near = dist / 100;
        cam.far = dist * 10;
        cam.updateProjectionMatrix();
        cam.lookAt(c);
        r.render(scene, cam);
        const gl = r.getContext();
        gl.readPixels(0, 0, SIZE, SIZE, gl.RGBA, gl.UNSIGNED_BYTE, seen);
        paper.putImageData(new ImageData(asPicture(seen, SIZE), SIZE, SIZE), 0, 0);
        const blob = await flat.convertToBlob({ type: "image/webp", quality: 0.85 });
        return new FileReaderSync().readAsDataURL(blob);
      } finally {
        effect.dispose();
        scene.remove(root);
        root.traverse((o) => {
          const m = o as InstanceType<typeof THREE.Mesh>;
          if (!m.isMesh) return;
          m.geometry?.dispose();
          for (const mat of Array.isArray(m.material) ? m.material : [m.material]) {
            for (const v of Object.values(mat ?? {})) {
              if (!(v instanceof THREE.Texture)) continue;
              v.dispose();
              (v.image as ImageBitmap | undefined)?.close?.();
            }
            mat?.dispose();
          }
        });
        r.renderLists.dispose();
      }
    },
  };
}

// The worker's own names; the app is compiled with the page's, which lack them.
declare class FileReaderSync {
  readAsDataURL(b: Blob): string;
}
const self_ = self as unknown as { onmessage: (e: MessageEvent<{ id: number; glb: ArrayBuffer; shader: boolean }>) => void; postMessage: (m: unknown) => void };
let turn = Promise.resolve();
self_.onmessage = (e) => {
  const { id, glb, shader } = e.data;
  turn = turn.then(async () => {
    try {
      self_.postMessage({ id, url: await (await (kit ??= build())).draw(glb, shader) });
    } catch (err) {
      self_.postMessage({ id, error: String(err) });
    }
  });
};
export {};
