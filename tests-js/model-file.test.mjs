// A model file (`DF_GLB`, or the one the Rust tests write) opens in the page's loader, whole.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";

const file = process.env.DF_GLB ?? new URL("../target/test-artifacts/viewer/model.glb", import.meta.url);
if (!existsSync(file)) {
  console.log("model file: none written yet, skipped");
  process.exit(0);
}

// The loader asks the browser for pictures: keep their size, read from the PNG.
globalThis.self = globalThis;
globalThis.createImageBitmap = async (blob) => {
  const b = Buffer.from(await blob.arrayBuffer());
  assert.equal(b.toString("latin1", 1, 4), "PNG");
  return { width: b.readUInt32BE(16), height: b.readUInt32BE(20), close() {} };
};

const bytes = readFileSync(file);
const loaded = await new GLTFLoader().parseAsync(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length), "");
const json = loaded.parser.json;
const meshes = [];
loaded.scene.updateMatrixWorld(true);
loaded.scene.traverse((o) => o.isMesh && meshes.push(o));
assert.equal(meshes.length, json.meshes.length);
for (const m of meshes) {
  const at = m.geometry.attributes.position;
  assert.ok(at.count > 0 && m.geometry.index.count % 3 === 0, m.name);
  if (m.isSkinnedMesh) {
    // At rest the bones leave every vertex where the file has it.
    m.skeleton.update();
    const p = m.position.clone();
    for (let i = 0; i < at.count; i += Math.ceil(at.count / 50)) {
      const still = p.clone().fromBufferAttribute(at, i);
      const moved = m.applyBoneTransform(i, still.clone());
      assert.ok(still.distanceTo(moved) < 0.05, `${m.name}: vertex ${i} moved ${still.distanceTo(moved)}`);
    }
  }
}
const pictures = meshes.flatMap((m) => ["map", "normalMap", "metalnessMap"].map((k) => m.material[k])).filter(Boolean);
if (json.images?.length) assert.ok(pictures.length && pictures.every((t) => t.image.width > 0 && t.image.height > 0));
console.log(`model file: ${meshes.length} meshes, ${meshes.filter((m) => m.isSkinnedMesh).length} on bones, ${json.images?.length ?? 0} pictures ok`);
