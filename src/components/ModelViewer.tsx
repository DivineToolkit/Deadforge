import { mainSpan } from "../lib/span";
import { characterShader } from "./characterShader";
import { gameLight, GRID } from "./gameLight";
import { reflectPlace } from "./place";
import { setDeadlockShader, SHADER_TIP, useDeadlockShader } from "./ShaderToggle";
import { forwardRef, useEffect, useImperativeHandle, useRef, useState, type ReactNode } from "react";
import * as THREE from "three";
import "../viewer/viewer.css";
import { Grid3x3, Lightbulb, RotateCcw } from "lucide-react";
import type { BoneConstraint } from "../types";
import { GLTFLoader, type GLTF } from "three/examples/jsm/loaders/GLTFLoader.js";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";


export type PlayState = { time: number; duration: number; playing: boolean };

export type PlayHow = {
  /** Start over at the end, whatever `setLoop` says; false holds the last frame. */
  loop?: boolean;
  /** Point the camera at the pose the clip stands in. */
  frame?: boolean;
};

/** Controls for the animation of the model on screen. */
export type ViewerHandle = {
  /** Play a skeleton-only .glb holding one animation on the loaded model. */
  playClip(glb: ArrayBuffer, how?: PlayHow): Promise<void>;
  setPlaying(on: boolean): void;
  setSpeed(x: number): void;
  setLoop(on: boolean): void;
  seek(seconds: number): void;
  /** Stop animating and return to the bind pose. */
  bindPose(): void;
};

type Callbacks = {
  state(s: PlayState): void;
  finished(): void;
};

type Viewer = ViewerHandle & {
  load(glb: ArrayBuffer): Promise<void>;
  setConstraints(list: BoneConstraint[]): void;
  setShader(on: boolean): void;
  setWireframe(on: boolean): void;
  resetView(): void;
  dispose(): void;
};

/** Free GPU memory held by an object tree (geometry, materials, textures). */
function disposeTree(root: THREE.Object3D) {
  root.traverse((o) => {
    const mesh = o as THREE.Mesh;
    if (!mesh.isMesh) return;
    mesh.geometry?.dispose();
    const mats = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
    for (const m of mats) {
      if (!m) continue;
      for (const v of Object.values(m)) {
        if (v instanceof THREE.Texture) v.dispose();
      }
      m.dispose();
    }
  });
}

/** The box of the one who stands there, without what lies apart from them: a dropped weapon counts for nothing. */
function bodyBox(obj: THREE.Object3D): THREE.Box3 | null {
  const points: THREE.Vector3[] = [];
  const meshes: THREE.Mesh[] = [];
  obj.traverse((o) => {
    if ((o as THREE.Mesh).isMesh && o.visible) meshes.push(o as THREE.Mesh);
  });
  const all = meshes.reduce((n, m) => n + m.geometry.attributes.position.count, 0);
  const step = Math.max(1, Math.floor(all / 6000));
  for (const m of meshes) for (let i = 0; i < m.geometry.attributes.position.count; i += step) points.push(m.getVertexPosition(i, new THREE.Vector3()).applyMatrix4(m.matrixWorld));
  let left = points;
  for (const axis of ["y", "x", "z"] as const) {
    if (!left.length) return null;
    const [lo, hi] = mainSpan(left.map((p) => p[axis]));
    left = left.filter((p) => p[axis] >= lo && p[axis] <= hi);
  }
  return new THREE.Box3().setFromPoints(left);
}

function createViewer(host: HTMLElement, cb: Callbacks, stage: boolean): Viewer {
  // Transparent canvas: the backdrop gradient is CSS (.mv-canvas), so it costs nothing to draw.
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, stencil: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.setClearColor(0x000000, 0);
  host.appendChild(renderer.domElement);

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(40, 1, 0.01, 1000);

  // Image-based lighting: metal and glossy parts need something to reflect, or they render black.
  // Baked once from a small procedural studio room.
  const pmrem = new THREE.PMREMGenerator(renderer);
  const envTex = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  pmrem.dispose();
  scene.environment = envTex;

  // A soft key, a cool fill from below and a purple rim to lift the silhouette off the backdrop.
  scene.add(new THREE.HemisphereLight(0xf2ecff, 0x1a1424, 0.35));
  const key = new THREE.DirectionalLight(0xfff4e8, 1.6);
  key.position.set(2.5, 4, 3);
  scene.add(key);
  const rim = new THREE.DirectionalLight(0xb27cff, 1.1);
  rim.position.set(-3, 2.5, -3.5);
  scene.add(rim);
  gameLight(renderer, scene);

  // Soft contact shadow: one blurred disc under the feet (no shadow maps to render).
  const shadowTex = (() => {
    const c = document.createElement("canvas");
    c.width = c.height = 128;
    const g = c.getContext("2d")!;
    const r = g.createRadialGradient(64, 64, 0, 64, 64, 64);
    r.addColorStop(0, "rgba(0,0,0,0.55)");
    r.addColorStop(0.5, "rgba(0,0,0,0.25)");
    r.addColorStop(1, "rgba(0,0,0,0)");
    g.fillStyle = r;
    g.fillRect(0, 0, 128, 128);
    return new THREE.CanvasTexture(c);
  })();
  const shadow = new THREE.Mesh(
    new THREE.PlaneGeometry(1, 1),
    new THREE.MeshBasicMaterial({ map: shadowTex, transparent: true, depthWrite: false, toneMapped: false }),
  );
  shadow.rotation.x = -Math.PI / 2;
  shadow.position.y = 0.001;
  shadow.renderOrder = -1;
  if (!stage) scene.add(shadow);

  const grid = new THREE.GridHelper(2, 20, 0x4a2f6e, 0x221c2e);
  Object.assign(grid.material, GRID, { opacity: 0.7 });
  if (!stage) scene.add(grid);

  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = false; // render-on-demand: no animation loop needed
  controls.screenSpacePanning = true;

  // Idle viewer costs no GPU: draw only when something changed.
  let raf = 0;
  // Nor does one on a hidden page, whatever moves: the observer below wakes it.
  let seen = true;
  const render = () => {
    raf = 0;
    if (!seen) return;
    const alive = shader?.tick(performance.now() / 1000);
    renderer.render(scene, camera);
    // While a clip plays, its own loop draws.
    if (alive && !playing) requestRender();
  };
  const requestRender = () => {
    if (!raf) raf = requestAnimationFrame(render);
  };
  controls.addEventListener("change", requestRender);
  const leavePlace = reflectPlace(renderer, scene, requestRender);

  const ro = new ResizeObserver(() => {
    const w = host.clientWidth;
    const h = host.clientHeight;
    seen = !!(w && h);
    if (!seen) return;
    renderer.setSize(w, h);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    requestRender();
    if (playing) startLoop();
  });
  ro.observe(host);

  const loader = new GLTFLoader();
  const parse = (glb: ArrayBuffer) =>
    new Promise<GLTF>((resolve, reject) => loader.parse(glb, "", resolve, reject));

  let model: THREE.Object3D | null = null;
  let wireframe = false;
  let useShader = false;
  let shader: ReturnType<typeof characterShader> | undefined;
  let loadToken = 0;
  let loading: Promise<unknown> = Promise.resolve();
  let disposed = false;
  const home = { pos: new THREE.Vector3(0, 1, 3), target: new THREE.Vector3(0, 0.5, 0) };

  // ---- animation ----------------------------------------------------------
  let mixer: THREE.AnimationMixer | null = null;
  let action: THREE.AnimationAction | null = null;
  let clipDuration = 0;
  let playing = false;
  let speed = 1;
  let loopOn = true;
  let playToken = 0;
  let animRaf = 0;
  let lastTs = 0;
  let lastReport = 0;

  // ---- bone constraints ----------------------------------------------------
  // Custom models skin to `*_fit` bones the clips never touch; the game makes each copy its
  // animated bone. Applied after every animation update, in the order given (parents first).
  let constraintList: BoneConstraint[] = [];
  let bound: { kind: string; slave: THREE.Object3D; target: THREE.Object3D; q: THREE.Quaternion; v: THREE.Vector3 }[] = [];
  const tq = new THREE.Quaternion();
  const pq = new THREE.Quaternion();
  const tp = new THREE.Vector3();

  function bindConstraints() {
    bound = [];
    if (!model) return;
    const byName = new Map<string, THREE.Object3D>();
    model.traverse((o) => {
      if (o.name && !byName.has(o.name)) byName.set(o.name, o);
    });
    const find = (n: string) => byName.get(n) ?? byName.get(THREE.PropertyBinding.sanitizeNodeName(n));
    for (const c of constraintList) {
      const slave = find(c.slave);
      const target = find(c.target);
      if (!slave || !target || !slave.parent) continue;
      bound.push({ kind: c.kind, slave, target, q: new THREE.Quaternion(...c.q_offset), v: new THREE.Vector3(...c.v_offset) });
    }
  }

  function applyConstraints() {
    for (const c of bound) {
      const parent = c.slave.parent!;
      if (c.kind !== "point") {
        c.target.getWorldQuaternion(tq).multiply(c.q);
        parent.getWorldQuaternion(pq);
        c.slave.quaternion.copy(pq.invert().multiply(tq));
      }
      if (c.kind !== "orient") {
        c.target.updateWorldMatrix(true, false);
        tp.copy(c.v).applyMatrix4(c.target.matrixWorld);
        parent.updateWorldMatrix(true, false);
        c.slave.position.copy(parent.worldToLocal(tp));
      }
      c.slave.updateMatrixWorld(true);
    }
  }

  // A single pose cannot go round: its time would be no number.
  const loops = () => (loopOn && clipDuration > 0 ? THREE.LoopRepeat : THREE.LoopOnce);

  function report(force = false) {
    const now = performance.now();
    if (!force && now - lastReport < 66) return; // ~15 updates a second is plenty for a slider
    lastReport = now;
    cb.state({ time: action?.time ?? 0, duration: clipDuration, playing });
  }

  function tick(ts: number) {
    animRaf = 0;
    if (!mixer || !playing || !seen) return;
    const dt = lastTs ? Math.min((ts - lastTs) / 1000, 0.1) : 0; // cap: tab was hidden
    lastTs = ts;
    mixer.update(dt);
    applyConstraints();
    shader?.tick(performance.now() / 1000);
    renderer.render(scene, camera);
    report();
    if (playing) animRaf = requestAnimationFrame(tick);
    else requestRender();
  }

  function startLoop() {
    if (animRaf) return;
    lastTs = 0;
    animRaf = requestAnimationFrame(tick);
  }

  function dropAnimation() {
    playToken++;
    playing = false;
    action = null;
    clipDuration = 0;
    if (mixer) {
      mixer.stopAllAction();
      if (model) mixer.uncacheRoot(model);
    }
    mixer = null;
  }

  // A mesh may be bound in another pose than the bones rest in, so `Skeleton.pose()` is no way back.
  const rest = new Map<THREE.Object3D, { position: THREE.Vector3; quaternion: THREE.Quaternion; scale: THREE.Vector3 }>();
  function resetSkeleton() {
    for (const [bone, r] of rest) {
      bone.position.copy(r.position);
      bone.quaternion.copy(r.quaternion);
      bone.scale.copy(r.scale);
    }
  }

  // ---- model --------------------------------------------------------------
  function applyWireframe() {
    model?.traverse((o) => {
      const mesh = o as THREE.Mesh;
      if (!mesh.isMesh) return;
      const mats = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
      for (const m of mats) (m as THREE.MeshStandardMaterial).wireframe = wireframe;
    });
  }

  function clearModel() {
    dropAnimation();
    if (!model) return;
    shader?.dispose();
    shader = undefined;
    scene.remove(model);
    disposeTree(model);
    model = null;
    rest.clear();
  }

  /** Stand the model on the grid, centred, and point the camera at it. */
  function frame(obj: THREE.Object3D) {
    obj.updateMatrixWorld(true);
    // Kept from the last pose otherwise.
    obj.traverse((o) => {
      if ((o as THREE.SkinnedMesh).isSkinnedMesh) (o as THREE.SkinnedMesh).boundingBox = null!;
    });
    const box = (stage && bodyBox(obj)) || new THREE.Box3().setFromObject(obj);
    if (box.isEmpty()) return;
    const size = box.getSize(new THREE.Vector3());
    const center = box.getCenter(new THREE.Vector3());
    obj.position.x -= center.x;
    obj.position.z -= center.z;
    obj.position.y -= box.min.y;

    const maxDim = Math.max(size.x, size.y, size.z) || 1;
    grid.scale.setScalar(Math.max(size.x, size.z, maxDim * 0.5) * 1.6);
    shadow.scale.set(Math.max(size.x, size.y * 0.35) * 1.5, Math.max(size.z, size.y * 0.35) * 1.5, 1);

    const fov = (camera.fov * Math.PI) / 180;
    // On a stage it fills the picture, seen from the front, with its feet near the lower edge.
    const tall = stage ? Math.max(size.y, size.x / camera.aspect) * 1.16 : maxDim * 1.5;
    const dist = tall / (2 * Math.tan(fov / 2));
    home.target.set(0, stage ? tall * 0.43 : size.y / 2, 0);
    home.pos.copy(home.target).add((stage ? new THREE.Vector3(0.25, 0.06, 1) : new THREE.Vector3(0.6, 0.3, 1)).normalize().multiplyScalar(dist));
    camera.near = dist / 200;
    camera.far = dist * 200;
    camera.updateProjectionMatrix();
    resetView();
  }

  function resetView() {
    camera.position.copy(home.pos);
    controls.target.copy(home.target);
    controls.update();
    requestRender();
  }

  return {
    load(glb) {
      const token = ++loadToken;
      const done = parse(glb).then((gltf) => {
        // A newer load started, or the viewer was closed while we parsed.
        if (disposed || token !== loadToken) {
          disposeTree(gltf.scene);
          return;
        }
        clearModel();
        model = gltf.scene;
        // Posed meshes move away from their bind-pose bounds; never cull them.
        model.traverse((o) => {
          if ((o as THREE.SkinnedMesh).isSkinnedMesh) o.frustumCulled = false;
          if (o !== model) rest.set(o, { position: o.position.clone(), quaternion: o.quaternion.clone(), scale: o.scale.clone() });
        });
        scene.add(model);
        shader = characterShader(gltf, requestRender);
        void shader.set(useShader);
        bindConstraints();
        applyWireframe();
        frame(model);
        report(true);
        requestRender();
      });
      loading = done.catch(() => {});
      return done;
    },

    async playClip(glb, how = {}) {
      await loading; // asked for while the model is still on its way
      if (disposed) return;
      if (!model) throw new Error("model is not loaded yet");
      const token = ++playToken;
      const gltf = await parse(glb); // clip files hold only bones: nothing to dispose
      if (token !== playToken || !model) return; // a newer clip was picked meanwhile
      const clip = gltf.animations[0];
      if (!clip) throw new Error("clip file holds no animation");

      if (!mixer) {
        mixer = new THREE.AnimationMixer(model);
        mixer.addEventListener("finished", () => {
          playing = false;
          report(true);
          cb.finished();
        });
      }
      if (action) {
        const old = action.getClip();
        action.stop();
        mixer.uncacheAction(old, model);
        mixer.uncacheClip(old);
      }
      mixer.timeScale = speed;
      if (how.loop !== undefined) loopOn = how.loop;
      action = mixer.clipAction(clip);
      clipDuration = clip.duration;
      action.setLoop(loops(), Infinity);
      action.clampWhenFinished = true;
      action.reset().play();
      if (how.frame) {
        action.time = loopOn ? 0 : clipDuration;
        mixer.update(0);
        applyConstraints();
        frame(model);
        action.reset().play();
      }
      playing = true;
      startLoop();
      report(true);
    },

    setPlaying(on) {
      if (!action || !mixer) return;
      if (on) {
        // A finished one-shot clip starts over; otherwise carry on from where it stopped.
        if (!loopOn && action.time >= clipDuration - 1e-4) action.reset();
        action.paused = false;
        action.play();
        playing = true;
        startLoop();
      } else {
        playing = false;
        requestRender();
      }
      report(true);
    },

    setSpeed(x) {
      speed = x;
      if (mixer) mixer.timeScale = x;
    },

    setLoop(on) {
      loopOn = on;
      action?.setLoop(loops(), Infinity);
    },

    seek(seconds) {
      if (!action || !mixer) return;
      action.paused = false;
      action.time = THREE.MathUtils.clamp(seconds, 0, clipDuration);
      mixer.update(0);
      applyConstraints();
      requestRender();
      report(true);
    },

    bindPose() {
      dropAnimation();
      resetSkeleton();
      report(true);
      requestRender();
    },

    setConstraints(list) {
      constraintList = list;
      bindConstraints();
    },

    setShader(on) {
      useShader = on;
      void shader?.set(on);
    },
    setWireframe(on) {
      wireframe = on;
      applyWireframe();
      requestRender();
    },
    resetView,

    dispose() {
      disposed = true;
      loadToken++;
      if (raf) cancelAnimationFrame(raf);
      if (animRaf) cancelAnimationFrame(animRaf);
      ro.disconnect();
      controls.dispose();
      clearModel();
      grid.geometry.dispose();
      (grid.material as THREE.Material).dispose();
      shadow.geometry.dispose();
      (shadow.material as THREE.Material).dispose();
      shadowTex.dispose();
      envTex.dispose();
      leavePlace();
      renderer.dispose();
      renderer.forceContextLoss();
      renderer.domElement.remove();
    },
  };
}

type Props = {
  glb: ArrayBuffer;
  constraints?: BoneConstraint[];
  onPlayState?: (s: PlayState) => void;
  /** A one-shot clip reached its end. */
  onFinished?: () => void;
  /** More controls for the bar below. */
  /** More buttons, before the ones every model view has. */
  bar?: ReactNode;
  /** And after them. */
  after?: ReactNode;
  /** The model alone, as part of a picture: no buttons, no grid, and the mouse goes through it. */
  stage?: boolean;
};

const ModelViewer = forwardRef<ViewerHandle, Props>(function ModelViewer(
  { glb, constraints, onPlayState, onFinished, bar, after, stage = false },
  ref,
) {
  const host = useRef<HTMLDivElement>(null);
  const viewer = useRef<Viewer | null>(null);
  const shader = useDeadlockShader();
  const [wire, setWire] = useState(false);
  const [error, setError] = useState("");

  // Callbacks live in refs so the long-lived viewer always calls the latest ones.
  const stateCb = useRef(onPlayState);
  const finishedCb = useRef(onFinished);
  stateCb.current = onPlayState;
  finishedCb.current = onFinished;

  // One viewer (one WebGL context) for the life of the component.
  useEffect(() => {
    const v = createViewer(host.current!, {
      state: (s) => stateCb.current?.(s),
      finished: () => finishedCb.current?.(),
    }, stage);
    viewer.current = v;
    return () => {
      v.dispose();
      viewer.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useImperativeHandle(
    ref,
    () => ({
      playClip: (g, how) => viewer.current?.playClip(g, how) ?? Promise.resolve(),
      setPlaying: (on) => viewer.current?.setPlaying(on),
      setSpeed: (x) => viewer.current?.setSpeed(x),
      setLoop: (on) => viewer.current?.setLoop(on),
      seek: (t) => viewer.current?.seek(t),
      bindPose: () => viewer.current?.bindPose(),
    }),
    [],
  );

  useEffect(() => {
    let live = true;
    setError("");
    viewer.current
      ?.load(glb)
      .catch((e) => live && setError(String(e)));
    return () => {
      live = false;
    };
  }, [glb]);

  useEffect(() => {
    viewer.current?.setConstraints(constraints ?? []);
  }, [constraints]);

  useEffect(() => {
    viewer.current?.setShader(shader);
  }, [shader]);

  useEffect(() => {
    viewer.current?.setWireframe(wire);
  }, [wire]);

  if (stage) return <div className="viewer-wrap stage"><div className="viewer" ref={host} /></div>;
  return (
    <div className="viewer-wrap">
      <div className="viewer" ref={host} />
      <div className="mv-tools">
        {bar}
        <button className="icon-btn" aria-pressed={shader} aria-label="Deadlock shader" title={SHADER_TIP} onClick={() => setDeadlockShader(!shader)}>
          <Lightbulb size={16} />
        </button>
        <button className="icon-btn" aria-pressed={wire} aria-label="Wireframe" title="Wireframe: show the triangles" onClick={() => setWire(!wire)}>
          <Grid3x3 size={16} />
        </button>
        <button className="icon-btn" aria-label="Reset view" title="Back to the first view" onClick={() => viewer.current?.resetView()}>
          <RotateCcw size={16} />
        </button>
        {after}
      </div>
      {error && <p className="vfx-err small">Could not show model: {error}</p>}
    </div>
  );
});

export default ModelViewer;
