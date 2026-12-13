import { Vector3 } from "three";

export const INCH = 0.0254;
// Goal attraction, vertex damping and rod relaxation are coefficients per game tick.
export const DT = 1 / 64;
export type Particle = {
  x: Vector3; prev: Vector3; target: Vector3;
  pinned: boolean; locked: boolean; inv: number; grav: number; damp: number;
  force: number; vtx: number; friction: number; radius: number; mask: number;
};
export type Rod = { a: Particle; b: Particle; weight: number; min: number; max: number; relax: number };
export type Stray = { node: Particle; limit: number; relax: number };
export type Collider = { centers: Vector3[]; radii: number[]; scale: number; mask: number };

const delta = new Vector3();
const axis = new Vector3();
const center = new Vector3();
const fixed = (n: Particle) => n.pinned || n.locked || n.inv <= 0;

export function stepCloth(nodes: Particle[], rods: Rod[], strays: Stray[], colliders: Collider[],
  gravityScale: number, wind: Vector3, extraIterations = 0) {
  for (const n of nodes) {
    if (fixed(n)) {
      n.prev.copy(n.locked ? n.target : n.x);
      n.x.copy(n.target);
      continue;
    }
    delta.subVectors(n.x, n.prev);
    n.prev.copy(n.x);
    n.x.addScaledVector(delta, 1 - Math.min(1, n.damp));
    n.x.y -= n.grav * gravityScale * DT * DT;
    n.x.addScaledVector(wind, DT * DT);
  }
  for (let pass = 0; pass <= extraIterations; pass++) {
    for (const { a, b, weight, min, max, relax } of rods) {
      delta.subVectors(b.x, a.x);
      const length = Math.max(delta.length(), 3e-5 * INCH);
      const correction = (1 - Math.max(min, Math.min(max, length)) / length) * relax;
      if (!correction) continue;
      const w = fixed(a) ? 0 : fixed(b) ? 1 : weight;
      if (!fixed(a)) a.x.addScaledVector(delta, correction * w);
      if (!fixed(b)) b.x.addScaledVector(delta, -correction * (1 - w));
    }
  }
  for (const { node, limit, relax } of strays) {
    if (fixed(node)) continue;
    const d = node.x.distanceTo(node.target);
    if (d > limit) node.x.lerp(node.target, (1 - limit / d) * relax);
  }
  for (const n of nodes) {
    if (fixed(n)) continue;
    if (n.force > 0.9999) {
      n.x.copy(n.target);
      n.prev.copy(n.target);
    } else {
      n.x.lerp(n.target, n.force);
      // Vertex attraction damps the next Verlet displacement.
      n.prev.lerp(n.x, n.vtx);
    }
  }
  for (const c of colliders) {
    if (!c.centers.length || !c.radii.length || !c.mask) continue;
    const [a, b = a] = c.centers;
    const length = axis.subVectors(b, a).length();
    const r0 = c.radii[0] * c.scale;
    const dr = (c.radii[1] ?? c.radii[0]) * c.scale - r0;
    axis.normalize();
    for (const n of nodes) {
      if (fixed(n) || !(n.mask & c.mask)) continue;
      // Coincident endpoints form a single sphere, regardless of bone order.
      let t = length === 0 && dr < 0 ? 0 : 1;
      if (length - dr > 0.5 * INCH && length > 0) {
        const along = delta.subVectors(n.x, a).dot(axis);
        const side = delta.addScaledVector(axis, -along).length();
        t = Math.max(0, Math.min(1, (along + dr / length * side) / length));
      }
      center.lerpVectors(a, b, t);
      const d = delta.subVectors(n.x, center).length();
      const reach = r0 + dr * t + n.radius;
      if (d >= reach) continue;
      if (d <= 1e-5 * INCH) {
        n.x.y += reach;
        continue;
      }
      delta.divideScalar(d);
      n.x.copy(center).addScaledVector(delta, reach);
      if (n.friction > 0) {
        center.subVectors(n.x, n.prev);
        center.addScaledVector(delta, -center.dot(delta));
        n.prev.add(center.clampLength(0, n.friction * (reach - d)));
      }
    }
  }
}
