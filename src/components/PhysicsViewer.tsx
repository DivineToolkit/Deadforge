// Live physics preview: the model plays one of its own game animations, and its cloth / hair /
// jiggle points are simulated on top the way the game's cloth solver does it (verlet points,
// distance rods, pull back to the animated pose, gravity, collision with the body's capsules).
//
// It is an approximation of the game's solver, close enough to judge stiffness, gravity and
// collision size; the game's own result can differ a little.
import { forwardRef, useEffect, useImperativeHandle, useRef } from "react";
import * as THREE from "three";
import { GLTFLoader, type GLTF } from "three/examples/jsm/loaders/GLTFLoader.js";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import type { BoneConstraint } from "../types";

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
export type AddChain = { collision?: boolean; bones: string[]; stiff_top: number; stiff_tip: number; gravity: number; radius: number; radius_tip?: number | null; bend: number; friction: number; spring: number; damping: number; angle: number; spring2?: number | null; damping2?: number | null; sag?: number; bounce?: number; bounce_damping?: number; bounce_max?: number };
export type PhysSettings = { groups: Record<string, GroupSetting>; colliders: Record<string, number>; added: AddChain[]; added_body: string[]; /** How loose to make the hair and skirts the model already has (0 = as they are). */ loose: number };
export type PhysInfo = {
  path: string;
  nodes: PhysNode[];
  rods: [number, number, number, number, number][];
  bases: [number, number, number, number, number, [number, number, number, number]][];
  groups: PhysGroup[];
  /** Angles in radians, lengths in inches; the arm goes along the bone's X. */
  jiggles?: { node: number; spring: number; damping: number; spring2: number; damping2: number; angle: number; len: number; sag: number; bounce: number; bounce_damping: number; bounce_max: number }[];
  colliders: PhysCollider[];
  gravity_scale: number;
  settings: PhysSettings;
  edited: boolean;
  skipped: number;
};

export const DEFAULT_GROUP: GroupSetting = { on: true, stiffness: 1, gravity: 1, radius: 1, weight: 1, friction: 1 };

export type PhysicsViewerHandle = { reset(): void; resetView(): void };

/** A jiggle bone's springy arm, and the bounce of the bone itself (`bx` = how far it is from where the animation has it). */
type Jig = { k: number; c: number; k2: number; c2: number; limit: number; len: number; sag: number; b: number; bc: number; bmax: number; x: THREE.Vector3; v: THREE.Vector3; goal: THREE.Vector3; side: THREE.Vector3; up: THREE.Vector3; bx: THREE.Vector3; bv: THREE.Vector3; at: THREE.Vector3; init: boolean };

type Props = {
  glb: ArrayBuffer;
  info: PhysInfo;
  /** A bones-only glb holding one game animation; null = stand in the bind pose. */
  clip: ArrayBuffer | null;
  constraints: BoneConstraint[];
  playing: boolean;
  speed: number;
  wind: number;
  windAngle: number;
  /** Keep the model on the spot when the animation walks it away. */
  inPlace: boolean;
  settings: PhysSettings;
  showPoints: boolean;
  showColliders: boolean;
  /** Group or collider id to highlight. */
  focus: string | null;
  onTime?: (t: number, duration: number) => void;
};

const INCH = 0.0254;
/** Source (inches, Z up) to glTF (meters, Y up): (x, y, z) -> (y, z, x). */
const srcToGl = (p: ArrayLike<number>, out = new THREE.Vector3()) => out.set(p[1] * INCH, p[2] * INCH, p[0] * INCH);

const PhysicsViewer = forwardRef<PhysicsViewerHandle, Props>(function PhysicsViewer(props, ref) {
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
  }, [props.settings, props.focus, props.showPoints, props.showColliders]);
  useImperativeHandle(ref, () => ({ reset: () => api.current?.resetSim(), resetView: () => api.current?.resetView() }), []);
  return <div className="pv-canvas" ref={host} />;
});
export default PhysicsViewer;

/** Where a point sits relative to the animated body bone that carries it. */
type Anchor = { bone: THREE.Bone | null; local: THREE.Vector3; restQinv: THREE.Quaternion };

type SimNode = {
  i: number;
  rest: THREE.Vector3; // model space, meters
  x: THREE.Vector3;
  prev: THREE.Vector3;
  target: THREE.Vector3;
  anchor: Anchor;
  pinned: boolean;
  inv: number;
  grav: number;
  vtx: number;
  force: number;
  friction: number;
  damp: number;
  radius: number;
  mask: number;
  group: string | null;
};

function createSim(hostEl: HTMLElement, props: () => Props) {
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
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
  const grid = new THREE.GridHelper(6, 30, 0x4a2f6e, 0x221c2e);
  (grid.material as THREE.Material).transparent = true;
  (grid.material as THREE.Material).opacity = 0.6;
  scene.add(grid);
  const controls = new OrbitControls(camera, renderer.domElement);
  controls.screenSpacePanning = true;
  const home = { pos: new THREE.Vector3(1.6, 1.6, 3.2), target: new THREE.Vector3(0, 1, 0) };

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

  let model: THREE.Object3D | null = null;
  let info: PhysInfo | null = null;
  let nodes: SimNode[] = [];
  let rods: { a: SimNode; b: SimNode; min: number; max: number; relax: number }[] = [];
  let colliders: { id: string; anchors: Anchor[]; radii: number[]; mask: number; centers: THREE.Vector3[] }[] = [];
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
    restBasis: THREE.Matrix4 | null;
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
  let pendingClip: ArrayBuffer | null = null;
  let clipToken = 0;
  let lastTime = 0;
  let rootBone: THREE.Bone | null = null;
  const rootRest = new THREE.Vector3();
  let constraintList: BoneConstraint[] = [];
  let bound: { kind: string; slave: THREE.Object3D; target: THREE.Object3D; q: THREE.Quaternion; v: THREE.Vector3 }[] = [];

  const loader = new GLTFLoader();
  const parse = (b: ArrayBuffer) => new Promise<GLTF>((res, rej) => loader.parse(b.slice(0), "", res, rej));

  function clear() {
    stopClip();
    if (model) {
      scene.remove(model);
      model.traverse((o) => {
        const m = o as THREE.Mesh;
        if (m.isMesh) {
          m.geometry.dispose();
          (Array.isArray(m.material) ? m.material : [m.material]).forEach((x) => x.dispose());
        }
      });
    }
    model = null;
    overlay.clear();
    pointsObj = rodsObj = null;
    colliderObj = null;
    nodes = [];
    rods = [];
    colliders = [];
    driven = [];
    turners = [];
    bound = [];
    rootBone = null;
  }

  function load(glb: ArrayBuffer, inf: PhysInfo) {
    parse(glb).then((gltf) => {
      if (disposed) return;
      clear();
      info = inf;
      model = gltf.scene;
      model.traverse((o) => {
        if ((o as THREE.SkinnedMesh).isSkinnedMesh) o.frustumCulled = false;
      });
      scene.add(model);
      model.updateMatrixWorld(true);
      build(inf);
      bindConstraints();
      // Physics added to the same model: keep the view where it is.
      if (lastGlb !== glb) frame();
      lastGlb = glb;
      if (pendingClip) setClip(pendingClip);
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
    if (mixer) {
      mixer.stopAllAction();
      if (model) mixer.uncacheRoot(model);
    }
    mixer = null;
    action = null;
  }

  function setClip(glb: ArrayBuffer | null) {
    pendingClip = glb;
    if (!model) return;
    stopClip();
    for (const t of turners) t.saved = t.savedPos = null;
    // Back to the bind pose.
    model.traverse((o) => {
      const sm = o as THREE.SkinnedMesh;
      if (sm.isSkinnedMesh) sm.skeleton.pose();
    });
    if (rootBone) rootBone.position.copy(rootRest);
    resetSim();
    if (!glb) return;
    const token = clipToken;
    parse(glb).then((g) => {
      if (token !== clipToken || !model) return;
      const clip = g.animations[0];
      if (!clip) return;
      // The simulation owns the bones it drives: drop any track that would fight it.
      const own = new Set(driven.map((d) => d.bone.name));
      clip.tracks = clip.tracks.filter((t) => !own.has(t.name.split(".")[0]));
      mixer = new THREE.AnimationMixer(model);
      action = mixer.clipAction(clip);
      action.setLoop(THREE.LoopRepeat, Infinity);
      action.play();
      lastTime = 0;
      mixer.update(0);
      afterAnim();
      resetSim();
    });
  }

  /** After the animation moved the bones: constraints, in-place, world matrices. */
  function afterAnim() {
    if (!model) return;
    applyConstraints();
    if (rootBone && props().inPlace) {
      rootBone.position.x = rootRest.x;
      rootBone.position.z = rootRest.z;
    }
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
    // The topmost bone carries any walk-away motion of a clip.
    for (const b of bones.values()) {
      if (!(b.parent as THREE.Bone | null)?.isBone) {
        rootBone = b;
        rootRest.copy(b.position);
        break;
      }
    }
    // The glb's root transform: the average offset between our conversion and the bones.
    const off = new THREE.Vector3();
    let matched = 0;
    const tmp = new THREE.Vector3();
    const wp = new THREE.Vector3();
    for (const n of inf.nodes) {
      const b = byName(n.name);
      if (!b) continue;
      b.getWorldPosition(wp);
      off.add(wp.sub(srcToGl(n.pos, tmp)));
      matched++;
    }
    if (matched) off.divideScalar(matched);
    const place = (p: ArrayLike<number>) => srcToGl(p).add(off);

    nodes = inf.nodes.map((n, i) => {
      const rest = place(n.pos);
      return {
        i,
        rest,
        x: rest.clone(),
        prev: rest.clone(),
        target: rest.clone(),
        anchor: { bone: null, local: rest.clone(), restQinv: new THREE.Quaternion() },
        pinned: n.pinned,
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
    rods = inf.rods.map(([a, b, min, max, relax]) => ({ a: nodes[a], b: nodes[b], min: min * INCH, max: max * INCH, relax }));

    // Bones driven by the simulation (hair, skirt, earrings and the cloth points' own bones).
    const childOf = new Map<number, number>();
    inf.nodes.forEach((n, i) => {
      if (n.parent >= 0 && !childOf.has(n.parent)) childOf.set(n.parent, i);
    });
    const baseOf = new Map<number, number[]>();
    for (const [node, x0, x1, y0, y1] of inf.bases) baseOf.set(node, [x0, x1, y0, y1]);
    const list: typeof driven = [];
    for (const s of nodes) {
      if (s.pinned) continue;
      const bone = byName(inf.nodes[s.i].name);
      if (!bone) continue;
      const restQ = new THREE.Quaternion();
      const restScale = new THREE.Vector3();
      bone.matrixWorld.decompose(new THREE.Vector3(), restQ, restScale);
      const c = childOf.get(s.i);
      const aim = c !== undefined ? nodes[c] : null;
      const base = baseOf.get(s.i) ?? null;
      let follow: THREE.Quaternion | null = null;
      if (!aim && !base && bone.parent) follow = bone.parent.getWorldQuaternion(new THREE.Quaternion()).invert().multiply(restQ);
      list.push({ bone, node: s, restQ, restScale, aim, restAim: aim ? aim.rest.clone().sub(s.rest).normalize() : null, base, restBasis: base ? basis(base, true) : null, follow });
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
        turners.push({ bone, node: s, aim: null, jig: { k: j.spring, c: j.damping, k2: j.spring2, c2: j.damping2, limit: j.angle, len: j.len * INCH, sag: j.sag * INCH, b: j.bounce, bc: j.bounce_damping, bmax: j.bounce_max * INCH, x: v(), v: v(), goal: v(), side: v(), up: v(), bx: v(), bv: v(), at: v(), init: false }, saved: null });
        continue;
      }
      const c = childOf.get(s.i);
      if (!inf.nodes[s.i].turns || c === undefined || inf.nodes[c].pinned || byName(inf.nodes[c].name)?.parent !== bone) continue;
      turners.push({ bone, node: s, aim: nodes[c], jig: null, saved: null });
    }

    // Each point rides on the first animated body bone up its tree (else the nearest one).
    const bodyBones = [...bones.values()].filter((b) => !drivenSet.has(b));
    const bonePos = new Map(bodyBones.map((b) => [b, b.getWorldPosition(new THREE.Vector3())]));
    const anchorBone = (i: number): THREE.Bone | null => {
      let n = i;
      for (let k = 0; k < inf.nodes.length && n >= 0; k++) {
        const b = byName(inf.nodes[n].name);
        if (b && !drivenSet.has(b)) return b;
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
    for (const n of nodes) n.anchor = anchorFor(anchorBone(n.i), n.rest);

    colliders = inf.colliders.map((c) => {
      const n = inf.nodes[c.node];
      const q = new THREE.Quaternion(n.rot[0], n.rot[1], n.rot[2], n.rot[3]);
      const bone = anchorBone(c.node);
      const anchors = c.spheres.map(([x, y, z]) => {
        const p = new THREE.Vector3(x, y, z).applyQuaternion(q).add(new THREE.Vector3(...n.pos));
        return anchorFor(bone, place([p.x, p.y, p.z]));
      });
      return { id: c.id, anchors, radii: c.spheres.map((s) => s[3] * INCH), mask: c.mask, centers: anchors.map((a) => a.local.clone()) };
    });
    updateTargets();
    buildOverlay();
  }

  const at = (a: Anchor, out: THREE.Vector3) => (a.bone ? out.copy(a.local).applyMatrix4(a.bone.matrixWorld) : out.copy(a.local));
  function updateTargets() {
    for (const n of nodes) at(n.anchor, n.target);
    for (const c of colliders) c.anchors.forEach((a, k) => at(a, c.centers[k]));
  }

  /** An orthonormal frame from four points (x from x0 - x1, y from y0 - y1). */
  function basis(b: number[], rest: boolean) {
    const p = (i: number) => (rest ? nodes[i].rest : nodes[i].x);
    const x = p(b[0]).clone().sub(p(b[1])).normalize();
    const y = p(b[2]).clone().sub(p(b[3]));
    y.sub(x.clone().multiplyScalar(x.dot(y))).normalize();
    const z = new THREE.Vector3().crossVectors(x, y);
    return new THREE.Matrix4().makeBasis(x, y, z);
  }

  function buildOverlay() {
    overlay.clear();
    const pos = new Float32Array(nodes.length * 3);
    const col = new Float32Array(nodes.length * 3);
    const g = new THREE.BufferGeometry();
    g.setAttribute("position", new THREE.BufferAttribute(pos, 3));
    g.setAttribute("color", new THREE.BufferAttribute(col, 3));
    pointsObj = new THREE.Points(g, new THREE.PointsMaterial({ size: 0.022, vertexColors: true, depthTest: false, transparent: true, opacity: 0.95 }));
    pointsObj.renderOrder = 10;
    pointsObj.frustumCulled = false;
    overlay.add(pointsObj);
    const rg = new THREE.BufferGeometry();
    rg.setAttribute("position", new THREE.BufferAttribute(new Float32Array(rods.length * 6), 3));
    rodsObj = new THREE.LineSegments(rg, new THREE.LineBasicMaterial({ color: 0xc9a2ff, transparent: true, opacity: 0.25, depthTest: false }));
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
    for (const n of nodes) {
      const raw = info.nodes[n.i];
      const gs = (n.group && s.groups[n.group]) || DEFAULT_GROUP;
      n.force = Math.min(0.99, raw.anim_force * gs.stiffness);
      n.vtx = gs.on ? Math.min(0.99, raw.anim_vertex * gs.stiffness) : 1;
      n.grav = raw.gravity * INCH * gs.gravity;
      n.inv = raw.inv_mass > 0 && gs.weight > 0 ? raw.inv_mass / gs.weight : raw.inv_mass;
      n.friction = Math.min(1, raw.friction * gs.friction);
      n.radius = raw.radius * INCH * gs.radius;
    }
    const col = pointsObj.geometry.getAttribute("color") as THREE.BufferAttribute;
    const c = new THREE.Color();
    for (const n of nodes) {
      const gs = n.group ? s.groups[n.group] : undefined;
      if (n.pinned) c.set(0x5a5470);
      else if (st.focus && n.group === st.focus) c.set(0xffd166);
      else if (gs && !gs.on) c.set(0x777777);
      else c.set(info.nodes[n.i].name.startsWith("$") ? 0x7ad7ff : 0xff7ad9);
      col.setXYZ(n.i, c.r, c.g, c.b);
    }
    col.needsUpdate = true;
    pointsObj.visible = st.showPoints;
    rodsObj!.visible = st.showPoints;
    // Colliders: wire spheres (a capsule is two spheres and the line joining them).
    colliderObj!.clear();
    if (st.showColliders) {
      for (const cl of colliders) {
        const m = s.colliders[cl.id] ?? 1;
        const hot = st.focus === cl.id;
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
  }

  // ---- solver ----
  const tmpV = new THREE.Vector3();
  const tmpA = new THREE.Vector3();
  const tmpC = new THREE.Vector3();
  const down = new THREE.Vector3(0, -1, 0);
  // Preview-only acceleration in m/s^2. Keep gusts coherent across connected points.
  const breeze = new THREE.Vector3();
  let windTime = 0;
  function step(dt: number) {
    const st = props();
    const gscale = info?.gravity_scale ?? 1;
    for (const n of nodes) {
      if (n.pinned || n.inv <= 0) {
        n.prev.copy(n.x);
        n.x.copy(n.target);
        continue;
      }
      // verlet: x' = x + (x - prev) * (1 - damping) + g dt^2
      tmpV.copy(n.x).sub(n.prev).multiplyScalar(1 - Math.min(0.9, n.damp));
      n.prev.copy(n.x);
      n.x.add(tmpV);
      n.x.addScaledVector(down, n.grav * gscale * dt * dt);
      n.x.addScaledVector(breeze, dt * dt);
      // spring toward the animated pose
      if (n.force > 0) n.x.addScaledVector(tmpV.copy(n.target).sub(n.x), Math.min(1, n.force * 0.02));
    }
    for (let it = 0; it < 4; it++) {
      for (const r of rods) {
        const wa = r.a.pinned ? 0 : r.a.inv;
        const wb = r.b.pinned ? 0 : r.b.inv;
        const w = wa + wb;
        if (w <= 0) continue;
        tmpV.copy(r.b.x).sub(r.a.x);
        const d = tmpV.length();
        if (d < 1e-7) continue;
        let goal: number;
        if (d > r.max) goal = r.max;
        else if (d < r.min) goal = r.min;
        else continue;
        const corr = ((d - goal) / d) * r.relax;
        r.a.x.addScaledVector(tmpV, (corr * wa) / w);
        r.b.x.addScaledVector(tmpV, (-corr * wb) / w);
      }
      for (const cl of colliders) {
        const m = st.settings.colliders[cl.id] ?? 1;
        for (const n of nodes) {
          if (n.pinned || n.inv <= 0 || !(n.mask & cl.mask)) continue;
          let r: number;
          if (cl.centers.length === 2) {
            const a = cl.centers[0];
            tmpA.copy(cl.centers[1]).sub(a);
            const len2 = tmpA.lengthSq() || 1e-9;
            const f = Math.max(0, Math.min(1, tmpV.copy(n.x).sub(a).dot(tmpA) / len2));
            tmpC.copy(a).addScaledVector(tmpA, f);
            r = (cl.radii[0] + (cl.radii[1] - cl.radii[0]) * f) * m;
          } else {
            tmpC.copy(cl.centers[0]);
            r = cl.radii[0] * m;
          }
          tmpV.copy(n.x).sub(tmpC);
          const d = tmpV.length();
          const min = r + n.radius;
          if (d < min && d > 1e-7) {
            tmpV.divideScalar(d);
            n.x.copy(tmpC).addScaledVector(tmpV, min);
            // Reduce sliding along the contact surface by the friction impulse.
            tmpA.subVectors(n.x, n.prev);
            tmpA.addScaledVector(tmpV, -tmpA.dot(tmpV));
            n.prev.add(tmpA.clampLength(0, n.friction * (min - d)));
          }
        }
      }
    }
    // stiffness: pull toward the animated pose (1 = locked to it)
    for (const n of nodes) if (!n.pinned && n.vtx > 0) n.x.lerp(n.target, n.vtx);
  }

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
      jig.goal.set(e[0], e[1], e[2]).normalize().multiplyScalar(jig.len).add(at);
      if (!jig.init) {
        jig.x.copy(jig.goal);
        jig.v.set(0, 0, 0);
        jig.bx.set(0, 0, 0);
        jig.bv.set(0, 0, 0);
        jig.at.copy(at);
        jig.init = true;
      } else if (jig.b > 0) {
        // The body moved: the bone stays behind and its spring pulls it along.
        jig.bx.sub(tmpV.copy(at).sub(jig.at));
        if (jig.bx.lengthSq() > 4) jig.bx.set(0, 0, 0);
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
        if (jig.bx.length() > jig.bmax) {
          jig.bx.setLength(jig.bmax);
          jig.bv.multiplyScalar(0.5);
        }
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
      dir.copy(jig.goal).sub(ra).normalize();
      tmpV.copy(jig.x).sub(ra).normalize();
      const a = dir.angleTo(tmpV);
      if (a > jig.limit) {
        dq.setFromUnitVectors(dir, tmpV);
        tmpV.copy(dir).applyQuaternion(q.identity().slerp(dq, jig.limit / a));
        jig.v.multiplyScalar(0.5);
      }
      jig.x.copy(ra).addScaledVector(tmpV, jig.len);
    }
  }
  function pose() {
    for (const t of turners) {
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
      // How far the body bone it hangs from has turned since the bind pose.
      const a = d.node.anchor;
      if (a.bone) a.bone.getWorldQuaternion(aq).multiply(a.restQinv);
      else aq.identity();
      q.copy(d.restQ);
      if (d.base && d.restBasis) {
        const now = basis(d.base, false);
        dq.setFromRotationMatrix(now.multiply(d.restBasis.clone().invert()));
        q.premultiply(dq);
      } else if (d.aim && d.restAim) {
        dir.copy(d.aim.x).sub(d.node.x).normalize();
        ra.copy(d.restAim).applyQuaternion(aq);
        dq.setFromUnitVectors(ra, dir);
        q.premultiply(aq).premultiply(dq);
      } else if (d.follow) {
        q.setFromRotationMatrix(m4.extractRotation(d.bone.parent!.matrixWorld)).multiply(d.follow);
      } else q.premultiply(aq);
      m4.compose(d.node.x, q, d.restScale);
      const parent = d.bone.parent!;
      pm.copy(parent.matrixWorld).invert();
      d.bone.matrix.copy(pm.multiply(m4));
      d.bone.matrixWorld.copy(m4);
      for (const ch of d.bone.children) ch.updateMatrixWorld(true);
    }
    if (pointsObj && pointsObj.visible) {
      const pa = pointsObj.geometry.getAttribute("position") as THREE.BufferAttribute;
      for (const n of nodes) pa.setXYZ(n.i, n.x.x, n.x.y, n.x.z);
      pa.needsUpdate = true;
      const rp = rodsObj!.geometry.getAttribute("position") as THREE.BufferAttribute;
      rods.forEach((r, k) => {
        rp.setXYZ(k * 2, r.a.x.x, r.a.x.y, r.a.x.z);
        rp.setXYZ(k * 2 + 1, r.b.x.x, r.b.x.y, r.b.x.z);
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

  let lastReport = 0;
  function tick(ts: number) {
    raf = requestAnimationFrame(tick);
    if (!hostEl.isConnected || hostEl.offsetParent === null) {
      last = 0;
      return; // hidden page: no work
    }
    const dt = last ? Math.min((ts - last) / 1000, 1 / 20) : 1 / 60;
    last = ts;
    const st = props();
    if (model && st.playing && (nodes.length || mixer)) {
      const sdt = dt * st.speed;
      unturn();
      if (mixer && action) {
        mixer.update(sdt);
        // The clip looped: the body jumped back, so start the cloth from the new pose.
        const jumped = action.time < lastTime;
        lastTime = action.time;
        afterAnim();
        updateTargets();
        if (jumped && !st.inPlace) snap();
      } else {
        afterAnim();
        updateTargets();
      }
      windTime += sdt;
      const angle = st.windAngle * Math.PI / 180 + 0.22 * Math.sin(windTime * 1.7);
      const gust = 0.75 + 0.4 * Math.sin(windTime * 2.4) + 0.15 * Math.sin(windTime * 5.3);
      breeze.set(Math.cos(angle), 0.12 * Math.sin(windTime * 3), Math.sin(angle)).multiplyScalar(st.wind * gust);
      const sub = Math.max(1, Math.round(sdt * 120));
      jiggleGoals();
      for (let i = 0; i < sub; i++) step(sdt / sub);
      for (let i = 0; i < 4; i++) stepJiggles(sdt / 4);
      pose();
      if (action && st.onTime && ts - lastReport > 100) {
        lastReport = ts;
        st.onTime(action.time, action.getClip().duration);
      }
    }
    controls.update();
    renderer.render(scene, camera);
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
    for (const n of nodes) {
      n.x.copy(n.target);
      n.prev.copy(n.target);
    }
  }
  function resetSim() {
    windTime = 0;
    unturn();
    for (const t of turners) if (t.jig) t.jig.init = false;
    if (model) {
      afterAnim();
      updateTargets();
    }
    snap();
  }

  return {
    load,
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
      renderer.dispose();
      renderer.domElement.remove();
    },
  };
}
