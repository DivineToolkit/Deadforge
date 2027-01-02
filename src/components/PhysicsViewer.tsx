// Live physics preview: the model plays one of its own game animations, and its cloth / hair /
// jiggle points are simulated on top the way the game's cloth solver does it (verlet points,
// distance rods, pull back to the animated pose, gravity, collision with the body's capsules).
//
// This replays a single clip. Runtime graph blending and world interactions can still differ.
import { characterShader } from "./characterShader";
import { gameLight, GRID } from "./gameLight";
import { reflectPlace } from "./place";
import { useDeadlockShader } from "./ShaderToggle";
import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import * as THREE from "three";
import { GLTFLoader, type GLTF } from "three/examples/jsm/loaders/GLTFLoader.js";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import { solveTwist, type Joint } from "./clothRig";
import { DT, INCH, stepCloth, type Particle, type Rod, type Collider, type Stray } from "./clothSim";
import type { BoneConstraint } from "../types";
import { compiled, linkOf, modelOf, type JointSetting, type Model } from "../lib/joints";
import { limitBase, limitSwing, type BaseLimits, type SwingLimits } from "./jiggleLimits";

export type PhysNode = {
  name: string;
  pinned: boolean;
  /** Pinned, but turns toward the bone below it (the top of a chain). */
  turns?: boolean;
  parent: number;
  pos: [number, number, number];
  rot: [number, number, number, number];
  inv_mass: number;
  gravity: number;
  damping: number;
  anim_force: number;
  anim_vertex: number;
  radius: number;
  friction: number;
  mask: number;
};
export type PhysGroup = { id: string; label: string; kind: "bones" | "cloth"; anchor: string; nodes: number[] };
export type PhysCollider = { id: string; kind: "capsule" | "sphere"; node: number; spheres: [number, number, number, number][]; mask: number };
export type GroupSetting = { on: boolean; stiffness: number; gravity: number; radius: number; weight: number; friction: number };
/** Bones given physics they did not have: two or more are a chain, one is a jiggle bone. */
export type AddChain = { collision?: boolean; bones: string[]; stiff_top: number; stiff_tip: number; gravity: number; radius: number; radius_tip?: number | null; bend: number; /** A link to the third bone above, against twisting. */ torsion?: number; friction: number; spring: number; damping: number; angle: number; spring2?: number | null; damping2?: number | null; sag?: number; bounce?: number; bounce_damping?: number; bounce_max?: number };
export type PhysSettings = { /** Older saves: multipliers for a whole part. */ groups: Record<string, GroupSetting>; /** By bone name: what was set for that joint alone. */ joints: Record<string, JointSetting>; /** Settings of the whole cloth, by the names in `PhysInfo.params`. */ model: Record<string, number>; colliders: Record<string, number>; added: AddChain[]; added_body: string[]; /** How loose to make the hair and skirts the model already has (0 = as they are). */ loose: number };
export type PhysInfo = {
  path: string;
  nodes: PhysNode[];
  rods: [number, number, number, number, number, number][];
  strays: [number, number, number][];
  extra_iterations: number;
  reverse_offsets: [number, number, [number, number, number]][];
  twists: [number, number, number, number][];
  bases: [number, number, number, number, number, [number, number, number, number]][];
  groups: PhysGroup[];
  /** Angles in radians, lengths in inches; the arm goes along the bone's X. */
  jiggles?: { node: number; spring: number; damping: number; spring2: number; damping2: number; angle: number; len: number; sag: number; bounce: number; bounce_damping: number; base_limits: BaseLimits; swing_limits: SwingLimits | null }[];
  colliders: PhysCollider[];
  gravity_scale: number;
  /** The settings of the whole cloth this file has. */
  params?: Record<string, number>;
  settings: PhysSettings;
  edited: boolean;
  skipped: number;
};

export type PhysicsViewerHandle = { reset(): void; resetView(): void };

/** A jiggle bone's springy arm, and the bounce of the bone itself (`bx` = how far it is from where the animation has it). */
type Jig = { k: number; c: number; k2: number; c2: number; limit: number; len: number; sag: number; b: number; bc: number; base: BaseLimits; swing: SwingLimits | null; x: THREE.Vector3; v: THREE.Vector3; goal: THREE.Vector3; forward: THREE.Vector3; side: THREE.Vector3; up: THREE.Vector3; bx: THREE.Vector3; bv: THREE.Vector3; at: THREE.Vector3; init: boolean };

export type PhysicsClip = { glb: ArrayBuffer; additive: boolean; looping: boolean; motion?: [number, number, number, number][] };
type Props = {
  glb: ArrayBuffer;
  info: PhysInfo;
  /** A bones-only glb holding one game animation; null = stand in the bind pose. */
  clip: PhysicsClip | null;
  constraints: BoneConstraint[];
  playing: boolean;
  speed: number;
  wind: number;
  windAngle: number;
  /** Keep the model on the spot when the animation walks it away. */
  inPlace: boolean;
  settings: PhysSettings;
  /** All joints, those of the picked parts, or none. */
  joints: "all" | "picked" | "none";
  showColliders: boolean;
  /** The picked parts, or a collider. */
  picked: ReadonlySet<string>;
  /** Joints picked in the table, by their number. */
  hot?: ReadonlySet<number>;
  /** A part of the model was clicked; `more`: with Ctrl, to add it to the picked ones. */
  onPick?: (group: string, more: boolean) => void;
  onTime?: (t: number, duration: number) => void;
};


/** Source (inches, Z up) to glTF (meters, Y up): (x, y, z) -> (y, z, x). */
const srcToGl = (p: ArrayLike<number>, out = new THREE.Vector3()) => out.set(p[1] * INCH, p[2] * INCH, p[0] * INCH);

const PhysicsViewer = forwardRef<PhysicsViewerHandle, Props>(function PhysicsViewer(props, ref) {
  const shaderEnabled = useDeadlockShader();
  const host = useRef<HTMLDivElement>(null);
  const api = useRef<ReturnType<typeof createSim> | null>(null);
  const live = useRef(props);
  live.current = props;

  useEffect(() => {
    const sim = createSim(host.current!, () => live.current);
    api.current = sim;
    return () => sim.dispose();
  }, []);
  useEffect(() => {
    api.current?.setShader(shaderEnabled);
  }, [shaderEnabled]);
  useEffect(() => {
    api.current?.load(props.glb, props.info);
  }, [props.glb, props.info]);
  useEffect(() => {
    api.current?.setClip(props.clip);
  }, [props.clip]);
  useEffect(() => {
    api.current?.setConstraints(props.constraints);
  }, [props.constraints]);
  useEffect(() => {
    api.current?.refresh();
  }, [props.settings, props.picked, props.hot, props.joints, props.showColliders]);
  useImperativeHandle(ref, () => ({ reset: () => api.current?.resetSim(), resetView: () => api.current?.resetView() }), []);
  return <div className="pv-canvas" ref={host} />;
});
export default PhysicsViewer;

/** Where a point sits relative to the animated body bone that carries it. */
type Anchor = { bone: THREE.Bone | null; local: THREE.Vector3; restQinv: THREE.Quaternion };

type SimNode = Particle & Joint & {
  i: number;
  rest: THREE.Vector3;
  anchor: Anchor;
  group: string | null;
};

function createSim(hostEl: HTMLElement, props: () => Props) {
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, stencil: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.setClearColor(0x000000, 0);
  hostEl.appendChild(renderer.domElement);
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(40, 1, 0.01, 200);
  const pmrem = new THREE.PMREMGenerator(renderer);
  scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  pmrem.dispose();
  scene.add(new THREE.HemisphereLight(0xf2ecff, 0x1a1424, 0.35));
  const key = new THREE.DirectionalLight(0xfff4e8, 1.5);
  key.position.set(2.5, 4, 3);
  scene.add(key);
  const rim = new THREE.DirectionalLight(0xb27cff, 1.0);
  rim.position.set(-3, 2.5, -3.5);
  scene.add(rim);
  gameLight(renderer, scene, 0.95);
  const leavePlace = reflectPlace(renderer, scene, () => {});
  const grid = new THREE.GridHelper(6, 30, 0x4a2f6e, 0x221c2e);
  Object.assign(grid.material, GRID, { opacity: 0.6 });
  scene.add(grid);
  const controls = new OrbitControls(camera, renderer.domElement);
  controls.screenSpacePanning = true;
  const home = { pos: new THREE.Vector3(1.6, 1.6, 3.2), target: new THREE.Vector3(0, 1, 0) };

  // A click, not a drag, picks the part whose point is nearest to it.
  const canvas = renderer.domElement;
  let down: [number, number] | null = null;
  const NEAR = 32;
  canvas.addEventListener("pointerdown", (e) => (down = e.button === 0 ? [e.clientX, e.clientY] : null));
  canvas.addEventListener("pointerup", (e) => {
    const from = down;
    down = null;
    if (!from || Math.hypot(e.clientX - from[0], e.clientY - from[1]) > 4) return;
    const r = canvas.getBoundingClientRect();
    const at = new THREE.Vector3();
    let best: { group: string; far: number } | null = null;
    for (const n of nodes) {
      if (!n.group) continue;
      at.copy(n.x).project(camera);
      if (at.z > 1) continue;
      const far = Math.hypot(((at.x + 1) / 2) * r.width + r.left - e.clientX, ((1 - at.y) / 2) * r.height + r.top - e.clientY);
      if (far <= NEAR && (!best || far < best.far)) best = { group: n.group, far };
    }
    if (best) props().onPick?.(best.group, e.ctrlKey || e.metaKey);
  });

  // The model and the overlay share one space: the scene's (the model sits at the origin).
  const overlay = new THREE.Group();
  scene.add(overlay);

  const ro = new ResizeObserver(() => {
    const w = hostEl.clientWidth;
    const h = hostEl.clientHeight;
    if (!w || !h) return;
    renderer.setSize(w, h);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
  });
  ro.observe(hostEl);

  let shader: ReturnType<typeof characterShader> | undefined;
  let useShader = false;
  let model: THREE.Object3D | null = null;
  let info: PhysInfo | null = null;
  let nodes: SimNode[] = [];
  /** `k`: which link of the file it is. */
  let rods: (Rod & { a: SimNode; b: SimNode; k: number })[] = [];
  let twists: PhysInfo["twists"] = [];
  let reverse = new Map<number, { target: SimNode; offset: THREE.Vector3 }>();
  let oriented = new Set<number>();
  /** A round joint with a dark edge, to be seen on any model. */
  const dot = (() => {
    const c = document.createElement("canvas");
    c.width = c.height = 32;
    const g = c.getContext("2d")!;
    for (const [r, color] of [[15, "rgba(8,6,14,.85)"], [10.5, "#fff"]] as const) {
      g.beginPath();
      g.arc(16, 16, r, 0, 7);
      g.fillStyle = color;
      g.fill();
    }
    const t = new THREE.CanvasTexture(c);
    t.colorSpace = THREE.SRGBColorSpace;
    return t;
  })();
  let strays: Stray[] = [];
  /** What the shown model was made with, joint by joint. */
  let values: (Model & { added: AddChain[] }) | null = null;
  let colliders: (Collider & { id: string; anchors: Anchor[] })[] = [];
  let groupOf = new Map<number, string>();
  // Bones the simulation drives, parents first.
  let driven: {
    bone: THREE.Bone;
    node: SimNode;
    restQ: THREE.Quaternion;
    restScale: THREE.Vector3;
    aim: SimNode | null;
    restAim: THREE.Vector3 | null;
    base: number[] | null;
    adjust: THREE.Quaternion | null;
    /** No bone below: keeps its angle to the bone above. */
    follow: THREE.Quaternion | null;
  }[] = [];
  // Animated bones the simulation only turns: the top of a chain (toward the bone below it)
  // and jiggle bones (toward their springy arm). `saved` is the animation's own rotation.
  let turners: {
    bone: THREE.Bone;
    node: SimNode;
    aim: SimNode | null;
    jig: Jig | null;
    saved: THREE.Quaternion | null;
    savedPos?: THREE.Vector3 | null;
  }[] = [];
  let clipLoading = false;
  const bindPose = new Map<THREE.Bone, { position: THREE.Vector3; quaternion: THREE.Quaternion; scale: THREE.Vector3 }>();
  let lastGlb: ArrayBuffer | null = null;
  let pointsObj: THREE.Points | null = null;
  let rodsObj: THREE.LineSegments | null = null;
  let colliderObj: THREE.Group | null = null;
  let disposed = false;
  let raf = 0;
  let last = 0;

  // ---- animation ----
  let mixer: THREE.AnimationMixer | null = null;
  let action: THREE.AnimationAction | null = null;
  let pendingClip: PhysicsClip | null = null;
  let clipToken = 0;
  let lastTime = 0;
  let rootBone: THREE.Bone | null = null;
  const rootRest = new THREE.Vector3();
  const rootStart = new THREE.Vector3();
  let elapsed = 0;
  let loadToken = 0;
  let constraintList: BoneConstraint[] = [];
  let bound: { kind: string; slave: THREE.Object3D; target: THREE.Object3D; q: THREE.Quaternion; v: THREE.Vector3 }[] = [];

  const loader = new GLTFLoader();
  const parse = (b: ArrayBuffer) => new Promise<GLTF>((res, rej) => loader.parse(b.slice(0), "", res, rej));

  function clearOverlay(group: THREE.Group) {
    group.traverse(o => {
      if (o instanceof THREE.Line || o instanceof THREE.Points || o instanceof THREE.Mesh) {
        o.geometry.dispose();
        o.material.dispose();
      }
    });
    group.clear();
  }

  function clear() {
    stopClip();
    if (model) {
      shader?.dispose();
      shader = undefined;
      display.remove(model);
      model.traverse((o) => {
        const m = o as THREE.Mesh;
        if (m.isMesh) {
          m.geometry.dispose();
          (Array.isArray(m.material) ? m.material : [m.material]).forEach((x) => x.dispose());
        }
      });
    }
    model = null;
    clearOverlay(overlay);
    pointsObj = rodsObj = null;
    colliderObj = null;
    nodes = [];
    rods = [];
    colliders = [];
    driven = [];
    turners = [];
    bound = [];
    rootBone = null;
    bindPose.clear();
  }

  // A mesh may be bound in another pose than the bones rest in, so `Skeleton.pose()` is no way back.
  function toBindPose() {
    for (const [bone, bind] of bindPose) {
      bone.position.copy(bind.position);
      bone.quaternion.copy(bind.quaternion);
      bone.scale.copy(bind.scale);
    }
  }

  function load(glb: ArrayBuffer, inf: PhysInfo) {
    const token = ++loadToken;
    if (model && lastGlb === glb && !clipLoading) {
      // A settings edit changes only the solver. Preserve the clip time and camera.
      unturn();
      for (const d of driven) d.bone.matrixAutoUpdate = true;
      toBindPose();
      model.position.set(0, 0, 0);
      model.rotation.y = 0;
      model.updateMatrixWorld(true);
      info = inf;
      build(inf);
      if (action && mixer) {
        const time = action.time;
        mixer.stopAllAction();
        action.play();
        action.time = time;
        mixer.update(0);
      }
      resetSim();
      return;
    }
    parse(glb).then((gltf) => {
      if (disposed || token !== loadToken) return;
      clear();
      info = inf;
      model = gltf.scene;
      model.traverse((o) => {
        if (o instanceof THREE.Bone) bindPose.set(o, {
          position: o.position.clone(), quaternion: o.quaternion.clone(), scale: o.scale.clone(),
        });
        if ((o as THREE.SkinnedMesh).isSkinnedMesh) o.frustumCulled = false;
      });
      display.add(model);
      shader = characterShader(gltf, () => {});
      void shader.set(useShader);
      model.updateMatrixWorld(true);
      build(inf);
      bindConstraints();
      // Physics added to the same model: keep the view where it is.
      if (lastGlb !== glb) frame();
      lastGlb = glb;
      if (pendingClip) setClip(pendingClip);
      else resetSim();
    });
  }

  // ---- bone constraints (custom models skin to `*_fit` copies of the animated bones) ----
  function setConstraints(list: BoneConstraint[]) {
    constraintList = list ?? [];
    bindConstraints();
  }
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
  const cq = new THREE.Quaternion();
  const cp = new THREE.Quaternion();
  const cv = new THREE.Vector3();
  function applyConstraints() {
    for (const c of bound) {
      const parent = c.slave.parent!;
      if (c.kind !== "point") {
        c.target.getWorldQuaternion(cq).multiply(c.q);
        parent.getWorldQuaternion(cp);
        c.slave.quaternion.copy(cp.invert().multiply(cq));
      }
      if (c.kind !== "orient") {
        c.target.updateWorldMatrix(true, false);
        cv.copy(c.v).applyMatrix4(c.target.matrixWorld);
        parent.updateWorldMatrix(true, false);
        c.slave.position.copy(parent.worldToLocal(cv));
      }
      c.slave.updateMatrixWorld(true);
    }
  }

  function stopClip() {
    clipToken++;
    clipLoading = false;
    if (mixer) {
      mixer.stopAllAction();
      if (model) mixer.uncacheRoot(model);
    }
    mixer = null;
    action = null;
  }

  function setClip(data: PhysicsClip | null) {
    pendingClip = data;
    const glb = data?.glb;
    if (!model) return;
    stopClip();
    for (const t of turners) t.saved = t.savedPos = null;
    toBindPose();
    model.position.set(0, 0, 0);
    model.rotation.y = 0;
    if (rootBone) rootBone.position.copy(rootRest);
    resetSim();
    if (!glb) return;
    unturn();
    const token = clipToken;
    clipLoading = true;
    parse(glb).then((g) => {
      if (token !== clipToken || !model) return;
      clipLoading = false;
      const clip = g.animations[0];
      if (!clip) return;
      // Sample all local animation tracks before writing simulated world matrices.
      mixer = new THREE.AnimationMixer(model);
      action = mixer.clipAction(clip);
      // A single pose cannot go round: its time would be no number.
      action.setLoop(clip.duration > 0 ? THREE.LoopRepeat : THREE.LoopOnce, Infinity);
      action.clampWhenFinished = true;
      action.play();
      lastTime = 0;
      mixer.update(0);
      if (rootBone) rootStart.copy(rootBone.position);
      settleClip(clip.duration, data?.looping ?? false);
    });
  }

  // Sample the detached movement channel for the entire rig, including separate cloth roots.
  function afterAnim() {
    if (!model) return;
    const motion = pendingClip?.motion;
    if (action && motion?.length && action.getClip().duration > 0) {
      const frame = Math.min(1, action.time / action.getClip().duration) * (motion.length - 1);
      const i = Math.floor(frame);
      const a = motion[i], b = motion[i + 1] ?? a;
      const t = frame - i;
      srcToGl(a, model.position).lerp(srcToGl(b, tmpV), t);
      model.rotation.y = a[3] + t * Math.atan2(Math.sin(b[3] - a[3]), Math.cos(b[3] - a[3]));
    } else if (action && rootBone && props().inPlace) {
      // Bone-local translations are in Source space, before the glTF axis conversion.
      rootBone.position.x = rootStart.x;
      rootBone.position.y = rootStart.y;
    }
    for (const d of driven) d.bone.updateMatrix();
    applyConstraints();
    model.updateMatrixWorld(true);
  }

  function build(inf: PhysInfo) {
    groupOf = new Map();
    for (const g of inf.groups) for (const i of g.nodes) groupOf.set(i, g.id);
    const bones = new Map<string, THREE.Bone>();
    model!.traverse((o) => {
      if ((o as THREE.Bone).isBone) bones.set(o.name, o as THREE.Bone);
    });
    const byName = (n: string) => bones.get(n) ?? bones.get(THREE.PropertyBinding.sanitizeNodeName(n));
    rootBone = byName("root_motion") ?? [...bones.values()].find(b => !(b.parent as THREE.Bone | null)?.isBone) ?? null;
    if (rootBone) rootRest.copy(rootBone.position);
    // Ignore detached assemblies with a different rest pose when aligning the FE skeleton.
    const offsets: THREE.Vector3[] = [];
    for (const n of inf.nodes) {
      const bone = byName(n.name);
      if (bone) offsets.push(bone.getWorldPosition(new THREE.Vector3()).sub(srcToGl(n.pos)));
    }
    const off = new THREE.Vector3();
    for (const axis of ["x", "y", "z"] as const) {
      const sorted = offsets.map(v => v[axis]).sort((a, b) => a - b);
      off[axis] = sorted[Math.floor(sorted.length / 2)] ?? 0;
    }
    const place = (p: ArrayLike<number>) => srcToGl(p).add(off);

    nodes = inf.nodes.map((n, i) => {
      const rest = place(n.pos);
      const restQ = byName(n.name)?.getWorldQuaternion(new THREE.Quaternion())
        ?? new THREE.Quaternion(0.5, 0.5, 0.5, -0.5).multiply(new THREE.Quaternion(...n.rot));
      return {
        i,
        rest,
        restQ, rotation: restQ.clone(),
        x: rest.clone(),
        prev: rest.clone(),
        target: rest.clone(),
        anchor: { bone: null, local: rest.clone(), restQinv: new THREE.Quaternion() },
        pinned: n.pinned,
        locked: false,
        inv: n.inv_mass,
        grav: n.gravity * INCH,
        vtx: n.anim_vertex,
        force: n.anim_force,
        friction: n.friction,
        damp: n.damping,
        radius: n.radius * INCH,
        mask: n.mask,
        group: groupOf.get(i) ?? null,
      };
    });
    twists = inf.twists.filter(([a, b]) => nodes[a] && nodes[b]);
    oriented = new Set(twists.map(([i]) => i));
    reverse = new Map();
    for (const [i, j, offset] of inf.reverse_offsets) {
      if (!nodes[i] || !nodes[j]) continue;
      reverse.set(i, { target: nodes[j], offset: new THREE.Vector3(...offset).multiplyScalar(INCH) });
    }
    rods = inf.rods.map(([a, b, min, max, relax, weight], k) => ({ a: nodes[a], b: nodes[b], min: min * INCH, max: max * INCH, relax, weight, k })).filter((r) => r.a && r.b);

    // Bones driven by the simulation (hair, skirt, earrings and the cloth points' own bones).
    const childOf = new Map<number, number>();
    inf.nodes.forEach((n, i) => {
      if (n.parent >= 0 && !childOf.has(n.parent)) childOf.set(n.parent, i);
    });
    const baseOf = new Map<number, { axes: number[]; adjust: THREE.Quaternion }>();
    for (const [node, x0, x1, y0, y1, adjust] of inf.bases) {
      const axes = [x0, x1, y0, y1];
      if (axes.every(i => nodes[i])) baseOf.set(node, { axes, adjust: new THREE.Quaternion(...adjust).normalize() });
    }
    const list: typeof driven = [];
    for (const s of nodes) {
      // Proxy bones are often detached roots in the render skeleton. Even a
      // pinned proxy needs its animated FE parent transform written to the skin.
      if (s.pinned && !reverse.has(s.i) && !inf.nodes[s.i].name.startsWith("$cloth")) continue;
      const bone = byName(inf.nodes[s.i].name);
      if (!bone) continue;
      const restQ = new THREE.Quaternion();
      const restScale = new THREE.Vector3();
      bone.matrixWorld.decompose(new THREE.Vector3(), restQ, restScale);
      const c = childOf.get(s.i);
      const aim = c !== undefined ? nodes[c] : null;
      const frame = baseOf.get(s.i);
      const base = frame?.axes ?? null;
      let follow: THREE.Quaternion | null = null;
      if (!aim && !base && bone.parent) follow = bone.parent.getWorldQuaternion(new THREE.Quaternion()).invert().multiply(restQ);
      list.push({ bone, node: s, restQ, restScale, aim, restAim: aim ? aim.rest.clone().sub(s.rest).normalize() : null, base, adjust: frame?.adjust ?? null, follow });
    }
    const depth = (o: THREE.Object3D) => {
      let d = 0;
      for (let p = o.parent; p; p = p.parent) d++;
      return d;
    };
    list.sort((a, b) => depth(a.bone) - depth(b.bone));
    for (const d of list) d.bone.matrixAutoUpdate = false;
    driven = list;
    const drivenSet = new Set(list.map((d) => d.bone));
    for (const d of list) if (d.follow && !drivenSet.has(d.bone.parent as THREE.Bone)) d.follow = null;
    turners = [];
    const jig = new Map((inf.jiggles ?? []).map((j) => [j.node, j]));
    for (const s of nodes) {
      const bone = byName(inf.nodes[s.i].name);
      if (!bone) continue;
      const j = jig.get(s.i);
      if (j) {
        const v = () => new THREE.Vector3();
        const base = j.base_limits.map(([lo, hi]) => [lo * INCH, hi * INCH]) as BaseLimits;
        turners.push({ bone, node: s, aim: null, jig: {
          k: j.spring, c: j.damping, k2: j.spring2, c2: j.damping2, limit: j.angle, len: j.len * INCH, sag: j.sag * INCH,
          b: j.bounce, bc: j.bounce_damping, base, swing: j.swing_limits,
          x: v(), v: v(), goal: v(), forward: v(), side: v(), up: v(), bx: v(), bv: v(), at: v(), init: false,
        }, saved: null });
        continue;
      }
      const c = childOf.get(s.i);
      if (!inf.nodes[s.i].turns || reverse.has(s.i)) continue;
      if (!oriented.has(s.i) && (c === undefined || inf.nodes[c].pinned || byName(inf.nodes[c].name)?.parent !== bone)) continue;
      turners.push({ bone, node: s, aim: c === undefined ? null : nodes[c], jig: null, saved: null });
    }

    // Proxy points inherit animation from their FE skeleton parent.
    const bodyBones = [...bones.values()].filter((b) => !drivenSet.has(b));
    const bonePos = new Map(bodyBones.map((b) => [b, b.getWorldPosition(new THREE.Vector3())]));
    const anchorBone = (i: number): THREE.Bone | null => {
      let n = i;
      for (let k = 0; k < inf.nodes.length && inf.nodes[n]; k++) {
        const b = byName(inf.nodes[n].name);
        if (b && !drivenSet.has(b) && !inf.nodes[n].name.startsWith("$cloth")) return b;
        const p = inf.nodes[n].parent;
        if (p === n) break;
        n = p;
      }
      let best: THREE.Bone | null = null;
      let bd = Infinity;
      for (const [b, p] of bonePos) {
        const d = p.distanceToSquared(nodes[i].rest);
        if (d < bd) {
          bd = d;
          best = b;
        }
      }
      return best;
    };
    const anchorFor = (bone: THREE.Bone | null, p: THREE.Vector3): Anchor => {
      if (!bone) return { bone: null, local: p.clone(), restQinv: new THREE.Quaternion() };
      const inv = bone.matrixWorld.clone().invert();
      return { bone, local: p.clone().applyMatrix4(inv), restQinv: bone.getWorldQuaternion(new THREE.Quaternion()).invert() };
    };
    for (const n of nodes) {
      const raw = inf.nodes[n.i];
      const bone = raw.name.startsWith("$cloth") ? anchorBone(n.i) : byName(raw.name) ?? anchorBone(n.i);
      n.anchor = anchorFor(bone, n.rest);
    }

    colliders = inf.colliders.filter(c => nodes[c.node] && c.spheres.length).map((c) => {
      const n = inf.nodes[c.node];
      const q = new THREE.Quaternion(n.rot[0], n.rot[1], n.rot[2], n.rot[3]);
      const bone = anchorBone(c.node);
      const anchors = c.spheres.map(([x, y, z]) => {
        const p = new THREE.Vector3(x, y, z).applyQuaternion(q).add(new THREE.Vector3(...n.pos));
        return anchorFor(bone, place([p.x, p.y, p.z]));
      });
      return { id: c.id, anchors, scale: 1, radii: c.spheres.map((s) => s[3] * INCH), mask: c.mask, centers: anchors.map((a) => a.local.clone()) };
    });
    updateTargets();
    buildOverlay();
  }

  const at = (a: Anchor, out: THREE.Vector3) => (a.bone ? out.copy(a.local).applyMatrix4(a.bone.matrixWorld) : out.copy(a.local));
  function updateTargets() {
    for (const n of nodes) at(n.anchor, n.target);
    for (const c of colliders) c.anchors.forEach((a, k) => at(a, c.centers[k]));
  }

  const xAxis = new THREE.Vector3(), yAxis = new THREE.Vector3(), zAxis = new THREE.Vector3();
  function solveBase([x0, x1, y0, y1]: number[], adjust: THREE.Quaternion, out: THREE.Quaternion) {
    yAxis.subVectors(nodes[y1].x, nodes[y0].x).normalize();
    zAxis.subVectors(nodes[x1].x, nodes[x0].x).cross(yAxis).normalize();
    if (zAxis.lengthSq() < 1e-8) return;
    xAxis.crossVectors(yAxis, zAxis);
    out.setFromRotationMatrix(m4.makeBasis(xAxis, yAxis, zAxis)).multiply(adjust);
  }

  function buildOverlay() {
    clearOverlay(overlay);
    const pos = new Float32Array(nodes.length * 3);
    const col = new Float32Array(nodes.length * 4);
    const g = new THREE.BufferGeometry();
    g.setAttribute("position", new THREE.BufferAttribute(pos, 3));
    g.setAttribute("color", new THREE.BufferAttribute(col, 4));
    pointsObj = new THREE.Points(g, new THREE.PointsMaterial({ size: 9 * renderer.getPixelRatio(), sizeAttenuation: false, map: dot, vertexColors: true, depthTest: false, transparent: true }));
    pointsObj.renderOrder = 10;
    pointsObj.frustumCulled = false;
    overlay.add(pointsObj);
    const rg = new THREE.BufferGeometry();
    rg.setAttribute("position", new THREE.BufferAttribute(new Float32Array(rods.length * 6), 3));
    rodsObj = new THREE.LineSegments(rg, new THREE.LineBasicMaterial({ color: 0xc9a2ff, transparent: true, opacity: 0.55, depthTest: false }));
    rodsObj.renderOrder = 9;
    rodsObj.frustumCulled = false;
    overlay.add(rodsObj);
    colliderObj = new THREE.Group();
    overlay.add(colliderObj);
    refresh();
  }

  /** Colors, visibility and collider shapes after a settings / focus change. */
  function refresh() {
    if (!info || !pointsObj) return;
    const st = props();
    const s = st.settings;
    const m = (values = values?.info === info && values.added === s.added ? values : { ...modelOf(info, s.added), added: s.added });
    for (const n of nodes) {
      const c = compiled(m, s.joints, n.i);
      n.locked = c.locked || reverse.has(n.i);
      n.force = c.force;
      n.vtx = c.vtx;
      n.grav = c.gravity * INCH;
      n.inv = c.inv;
      n.friction = Math.min(1, Math.max(0, c.friction));
      n.radius = Math.max(0, c.radius) * INCH;
    }
    for (const r of rods) r.relax = linkOf(m, s.joints, r.k);
    for (const cl of colliders) cl.scale = s.colliders[cl.id] ?? 1;
    strays = info.strays.filter(([i]) => nodes[i]).map(([i, dist, relax]) => ({ node: nodes[i], limit: Math.max(0, s.joints[info!.nodes[i].name]?.stray ?? dist) * INCH, relax }));
    const col = pointsObj.geometry.getAttribute("color") as THREE.BufferAttribute;
    const c = new THREE.Color();
    // A root is shown with the chain that hangs from it.
    const roots = new Set(nodes.filter((n) => n.group && st.picked.has(n.group)).map((n) => info!.nodes[n.i].parent));
    for (const n of nodes) {
      const mine = !!n.group && st.picked.has(n.group);
      if (st.hot?.has(n.i)) c.set(0xffffff);
      else if (n.pinned) c.set(0x8a80a8);
      else if (n.locked) c.set(0x777777);
      else if (mine) c.set(0xffd166);
      else c.set(info.nodes[n.i].name.startsWith("$") ? 0x7ad7ff : 0xff7ad9);
      const seen = st.joints === "all" || (st.joints === "picked" && (mine || (n.pinned && roots.has(n.i))));
      col.setXYZW(n.i, c.r, c.g, c.b, seen ? 1 : 0);
    }
    col.needsUpdate = true;
    pointsObj.visible = rodsObj!.visible = st.joints === "all" || (st.joints === "picked" && st.picked.size > 0);
    // Colliders: wire spheres (a capsule is two spheres and the line joining them).
    clearOverlay(colliderObj!);
    {
      for (const cl of colliders) {
        if (!st.showColliders && !st.picked.has(cl.id)) continue;
        const m = s.colliders[cl.id] ?? 1;
        const hot = st.picked.has(cl.id);
        const mat = new THREE.MeshBasicMaterial({ color: hot ? 0xffd166 : 0x66e3a4, wireframe: true, transparent: true, opacity: hot ? 0.8 : 0.35, depthTest: false });
        cl.radii.forEach((r, k) => {
          const sp = new THREE.Mesh(new THREE.SphereGeometry(Math.max(r * m, 0.002), 12, 8), mat);
          sp.userData = { cl, k };
          colliderObj!.add(sp);
        });
        if (cl.radii.length === 2) {
          const lg = new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(), new THREE.Vector3()]);
          const line = new THREE.Line(lg, new THREE.LineBasicMaterial({ color: hot ? 0xffd166 : 0x66e3a4, depthTest: false }));
          line.userData = { cl, line: true };
          colliderObj!.add(line);
        }
      }
    }
    updateOverlay();
  }

  // ---- solver ----
  const tmpV = new THREE.Vector3();
  // Preview-only acceleration in m/s^2. Keep gusts coherent across connected points.
  const breeze = new THREE.Vector3();
  let windTime = 0;
  // ---- write the result to the skeleton and overlay ----
  const m4 = new THREE.Matrix4();
  const pm = new THREE.Matrix4();
  const q = new THREE.Quaternion();
  const dq = new THREE.Quaternion();
  const aq = new THREE.Quaternion();
  const dir = new THREE.Vector3();
  const ra = new THREE.Vector3();
  /** Give turned bones back their animated rotation (before the animation moves on). */
  function unturn() {
    for (const t of turners) {
      if (t.saved) t.bone.quaternion.copy(t.saved);
      if (t.savedPos) t.bone.position.copy(t.savedPos);
      t.savedPos = null;
      t.saved = null;
    }
  }
  /** Where each jiggle bone's arm wants to be, from the animated pose. */
  function jiggleGoals() {
    for (const { bone, jig } of turners) {
      if (!jig) continue;
      const e = bone.matrixWorld.elements;
      const at = ra.setFromMatrixPosition(bone.matrixWorld);
      jig.side.set(e[4], e[5], e[6]).normalize();
      jig.up.set(e[8], e[9], e[10]).normalize();
      jig.forward.set(e[0], e[1], e[2]).normalize();
      jig.goal.copy(at).addScaledVector(jig.forward, jig.len);
      if (!jig.init || at.distanceToSquared(jig.at) > 4) {
        jig.x.copy(jig.goal);
        jig.v.set(0, 0, 0);
        jig.bx.set(0, 0, 0);
        jig.bv.set(0, 0, 0);
        jig.at.copy(at);
        jig.init = true;
      } else if (jig.b > 0) {
        // The body moved: the bone stays behind and its spring pulls it along.
        jig.bx.sub(tmpV.copy(at).sub(jig.at));
      }
      jig.at.copy(at);
    }
  }
  function stepJiggles(dt: number) {
    for (const { bone, jig } of turners) {
      if (!jig) continue;
      if (jig.b > 0) {
        jig.bv.addScaledVector(jig.bx, -jig.b * dt).multiplyScalar(1 / (1 + jig.bc * dt));
        jig.bx.addScaledVector(jig.bv, dt);
        limitBase(jig.bx, jig.bv, jig.forward, jig.base[0]);
        limitBase(jig.bx, jig.bv, jig.side, jig.base[1]);
        limitBase(jig.bx, jig.bv, jig.up, jig.base[2]);
      }
      ra.setFromMatrixPosition(bone.matrixWorld);
      // A spring of its own for each way it can lean, and its weight pulling down.
      dir.copy(jig.goal).sub(jig.x);
      for (const [axis, k, c] of [[jig.side, jig.k, jig.c], [jig.up, jig.k2, jig.c2]] as const) {
        const v0 = jig.v.dot(axis);
        jig.v.addScaledVector(axis, (v0 + dir.dot(axis) * k * dt) / (1 + c * dt) - v0);
      }
      jig.v.addScaledVector(breeze, dt);
      jig.v.y -= jig.sag * dt;
      jig.x.addScaledVector(jig.v, dt);
      // Fixed arm length, and no further than the limit from the animated direction.
      dir.copy(jig.forward);
      tmpV.copy(jig.x).sub(ra).normalize();
      if (!tmpV.lengthSq()) tmpV.copy(dir);
      if (jig.swing) {
        limitSwing(tmpV, jig.v, dir, jig.side, jig.swing[0]);
        limitSwing(tmpV, jig.v, dir, jig.up, jig.swing[1]);
      }
      const a = dir.angleTo(tmpV);
      if (a > jig.limit) {
        dq.setFromUnitVectors(dir, tmpV);
        tmpV.copy(dir).applyQuaternion(q.identity().slerp(dq, jig.limit / a));
        jig.v.multiplyScalar(0.5);
      }
      // The fixed-length arm cannot accumulate velocity along its own axis.
      jig.v.addScaledVector(tmpV, -jig.v.dot(tmpV));
      jig.x.copy(ra).addScaledVector(tmpV, jig.len);
    }
  }
  function pose() {
    // Capture the animated frame before applying any simulated parent transforms.
    for (const n of nodes) {
      n.rotation.copy(n.restQ);
      if (n.anchor.bone) {
        aq.setFromRotationMatrix(m4.extractRotation(n.anchor.bone.matrixWorld)).multiply(n.anchor.restQinv);
        n.rotation.premultiply(aq);
      }
    }
    for (const d of driven) {
      if (d.base && d.adjust) solveBase(d.base, d.adjust, d.node.rotation);
    }
    for (const [i, j, twist, swing] of twists) {
      if (!nodes[i].locked) solveTwist(nodes[i], nodes[j], twist, swing);
    }
    for (const [i, { target, offset }] of reverse) {
      nodes[i].x.copy(target.x).sub(tmpV.copy(offset).applyQuaternion(nodes[i].rotation));
    }
    for (const t of turners) {
      if (!t.jig && oriented.has(t.node.i)) {
        t.saved = t.bone.quaternion.clone();
        t.bone.parent!.getWorldQuaternion(aq);
        t.bone.quaternion.copy(aq.invert().multiply(t.node.rotation));
        t.bone.updateMatrixWorld(true);
        continue;
      }
      if (t.jig) {
        dir.copy(t.jig.x).sub(ra.setFromMatrixPosition(t.bone.matrixWorld)).normalize();
        ra.subVectors(t.jig.goal, ra).normalize();
      } else if (t.aim) {
        dir.copy(t.aim.x).sub(t.node.x).normalize();
        ra.copy(t.aim.target).sub(t.node.target).normalize();
      } else continue;
      if (!(dir.lengthSq() > 0.5 && ra.lengthSq() > 0.5)) continue;
      t.saved = t.bone.quaternion.clone();
      t.bone.getWorldQuaternion(q).premultiply(dq.setFromUnitVectors(ra, dir));
      t.bone.parent!.getWorldQuaternion(aq);
      t.bone.quaternion.copy(aq.invert().multiply(q));
      if (t.jig && t.jig.b > 0) {
        t.savedPos = t.bone.position.clone();
        t.bone.parent!.worldToLocal(t.bone.getWorldPosition(tmpV).add(t.jig.bx));
        t.bone.position.copy(tmpV);
      }
      t.bone.updateMatrixWorld(true);
    }
    for (const d of driven) {
      q.copy(d.node.rotation);
      if (!d.base && !oriented.has(d.node.i) && !d.node.locked && !d.node.pinned) {
        if (d.aim && d.restAim) {
          dir.subVectors(d.aim.x, d.node.x).normalize();
          ra.copy(d.restAim).applyQuaternion(aq.copy(q).multiply(dq.copy(d.restQ).invert()));
          if (dir.lengthSq() && ra.lengthSq()) q.premultiply(dq.setFromUnitVectors(ra, dir));
        } else if (d.follow) {
          q.setFromRotationMatrix(m4.extractRotation(d.bone.parent!.matrixWorld)).multiply(d.follow);
        }
      }
      m4.compose(d.node.x, q, d.restScale);
      const parent = d.bone.parent!;
      pm.copy(parent.matrixWorld).invert();
      d.bone.matrix.copy(pm.multiply(m4));
      d.bone.matrixWorld.copy(m4);
      for (const ch of d.bone.children) ch.updateMatrixWorld(true);
    }
    updateOverlay();
  }

  function updateOverlay() {
    if (pointsObj && pointsObj.visible) {
      const pa = pointsObj.geometry.getAttribute("position") as THREE.BufferAttribute;
      for (const n of nodes) pa.setXYZ(n.i, n.x.x, n.x.y, n.x.z);
      pa.needsUpdate = true;
      const rp = rodsObj!.geometry.getAttribute("position") as THREE.BufferAttribute;
      const { joints, picked } = props();
      rods.forEach((r, k) => {
        // A link that is not shown has no length.
        const b = joints === "all" || (r.b.group && picked.has(r.b.group)) || (r.a.group && picked.has(r.a.group)) ? r.b : r.a;
        rp.setXYZ(k * 2, r.a.x.x, r.a.x.y, r.a.x.z);
        rp.setXYZ(k * 2 + 1, b.x.x, b.x.y, b.x.z);
      });
      rp.needsUpdate = true;
    }
    if (colliderObj) {
      for (const o of colliderObj.children) {
        const { cl, k, line } = o.userData as { cl: (typeof colliders)[number]; k: number; line?: boolean };
        if (line) {
          const p = (o as THREE.Line).geometry.getAttribute("position") as THREE.BufferAttribute;
          p.setXYZ(0, cl.centers[0].x, cl.centers[0].y, cl.centers[0].z);
          p.setXYZ(1, cl.centers[1].x, cl.centers[1].y, cl.centers[1].z);
          p.needsUpdate = true;
        } else o.position.copy(cl.centers[k]);
      }
    }
  }

  // Cancel travel only for display. Inertia still sees the same world-space trajectory.
  const display = new THREE.Group();
  scene.add(display);
  display.add(overlay);
  // At a cycle boundary, express the old particles in the next cycle's frame.
  // Translating both Verlet positions preserves velocity and avoids a snap on each stride.
  function wrapMotion(motion: NonNullable<PhysicsClip["motion"]>) {
    const start = motion[0], end = motion[motion.length - 1];
    const rotation = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 1, 0), start[3] - end[3]);
    const shift = srcToGl(start).sub(srcToGl(end).applyQuaternion(rotation));
    const move = (v: THREE.Vector3) => v.applyQuaternion(rotation).add(shift);
    for (const n of nodes) {
      move(n.x);
      move(n.prev);
    }
    for (const { jig } of turners) if (jig?.init) {
      move(jig.at);
      move(jig.x);
      for (const v of [jig.v, jig.bx, jig.bv]) v.applyQuaternion(rotation);
    }
  }

  let framedMotion: PhysicsClip["motion"];
  function frameTravel(motion: PhysicsClip["motion"]) {
    if (motion === framedMotion) return;
    framedMotion = motion;
    if (!motion?.length) return resetView();
    const bounds = new THREE.Box3();
    for (const sample of motion) bounds.expandByPoint(srcToGl(sample, tmpV));
    const size = bounds.getSize(new THREE.Vector3());
    bounds.getCenter(controls.target).add(home.target);
    // Look across the path so forward travel remains visible at both endpoints.
    const height = home.pos.distanceTo(home.target) / 2.12;
    const span = Math.hypot(size.x, size.z);
    const distance = Math.max(height + size.y, (span + height) / camera.aspect) * 2;
    camera.position.set(size.z >= size.x ? 1 : 0, 0.18, size.z >= size.x ? 0 : 1)
      .normalize().multiplyScalar(distance).add(controls.target);
  }

  // Use the end of a loop as the lead-in to frame zero. A non-looping clip
  // settles on its first pose. Neither case advances the visible animation.
  function settleClip(duration: number, looping: boolean) {
    if (!mixer || !action || !nodes.length || duration < DT) return resetSim();
    const steps = looping ? Math.floor(Math.min(4, duration) / DT) : 64;
    if (looping) {
      action.time = duration - steps * DT;
      mixer.update(0);
    }
    resetSim();
    unturn();
    afterAnim();
    breeze.set(0, 0, 0);
    for (let k = 0; k < steps; k++) {
      if (looping) {
        const lastStep = k === steps - 1;
        action.time = lastStep ? 0 : duration - (steps - k - 1) * DT;
        mixer.update(0);
        afterAnim();
        updateTargets();
        if (lastStep && pendingClip?.motion?.length) wrapMotion(pendingClip.motion);
      }
      simulate();
    }
    pose();
    last = 0;
  }

  function simulate() {
    jiggleGoals();
    stepCloth(nodes, rods, strays, colliders, props().settings.model.gravity ?? info?.gravity_scale ?? 1, breeze, Math.min(16, Math.max(0, props().settings.model.iterations ?? info?.extra_iterations ?? 0)));
    for (let i = 0; i < 4; i++) stepJiggles(DT / 4);
  }

  let lastReport = 0;
  function tick(ts: number) {
    raf = requestAnimationFrame(tick);
    if (!hostEl.isConnected || hostEl.offsetParent === null) {
      last = 0;
      return; // hidden page: no work
    }
    const dt = last ? Math.min((ts - last) / 1000, 0.125) : DT;
    last = ts;
    const st = props();
    if (model && st.playing && (nodes.length || mixer)) {
      elapsed += dt * st.speed;
      while (elapsed >= DT) {
        elapsed -= DT;
        unturn();
        mixer?.update(DT);
        const loop = action && action.time < lastTime;
        lastTime = action?.time ?? 0;
        afterAnim();
        updateTargets();
        if (loop && pendingClip?.motion?.length) wrapMotion(pendingClip.motion);
        else if (loop && !st.inPlace) snap();
        windTime += DT;
        const angle = st.windAngle * Math.PI / 180 + 0.22 * Math.sin(windTime * 1.7);
        const gust = 0.75 + 0.4 * Math.sin(windTime * 2.4) + 0.15 * Math.sin(windTime * 5.3);
        breeze.set(Math.cos(angle), 0.12 * Math.sin(windTime * 3), Math.sin(angle)).multiplyScalar(st.wind * gust);
        simulate();
        pose();
      }
      if (action && st.onTime && ts - lastReport > 100) {
        lastReport = ts;
        st.onTime(action.time, action.getClip().duration);
      }
    }
    if (model) frameTravel(st.inPlace ? undefined : pendingClip?.motion);
    shader?.tick(ts / 1000);
    controls.update();
    if (model && st.inPlace && pendingClip?.motion?.length) {
      display.quaternion.copy(model.quaternion).invert();
      display.position.copy(model.position).negate().applyQuaternion(display.quaternion);
      renderer.render(scene, camera);
      display.quaternion.identity();
      display.position.set(0, 0, 0);
      display.updateMatrixWorld(true);
    } else renderer.render(scene, camera);
  }
  raf = requestAnimationFrame(tick);

  function frame() {
    if (!model) return;
    const box = new THREE.Box3().setFromObject(model);
    if (box.isEmpty()) return;
    const size = box.getSize(new THREE.Vector3());
    const center = box.getCenter(new THREE.Vector3());
    const h = Math.max(size.y, 0.5);
    home.target.set(center.x, center.y, center.z);
    home.pos.set(center.x + h * 0.9, center.y + h * 0.25, center.z + h * 1.9);
    resetView();
  }
  function resetView() {
    camera.position.copy(home.pos);
    controls.target.copy(home.target);
    controls.update();
  }
  /** Put every point on its animated spot, at rest. */
  function snap() {
    for (const t of turners) if (t.jig) t.jig.init = false;
    for (const n of nodes) {
      n.x.copy(n.target);
      n.prev.copy(n.target);
    }
  }
  function resetSim() {
    elapsed = 0;
    windTime = 0;
    unturn();
    if (model) {
      afterAnim();
      updateTargets();
    }
    snap();
    jiggleGoals();
    if (model) pose();
  }

  return {
    load,
    setShader(on: boolean) {
      useShader = on;
      void shader?.set(on);
    },
    setClip,
    setConstraints,
    refresh,
    resetSim,
    resetView,
    dispose() {
      disposed = true;
      cancelAnimationFrame(raf);
      ro.disconnect();
      clear();
      controls.dispose();
      leavePlace();
      renderer.dispose();
      renderer.domElement.remove();
    },
  };
}
