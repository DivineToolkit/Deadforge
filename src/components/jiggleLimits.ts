import type { Vector3 } from "three";

type Range = [number, number];
export type BaseLimits = [Range, Range, Range];
export type SwingLimits = [Range, Range];

/** Project a base spring onto one axis of its animated local box. */
export function limitBase(offset: Vector3, velocity: Vector3, axis: Vector3, [min, max]: Range) {
  const pos = offset.dot(axis);
  const clamped = Math.max(min, Math.min(max, pos));
  if (pos === clamped) return;
  offset.addScaledVector(axis, clamped - pos);
  const speed = velocity.dot(axis);
  if (speed * (pos - clamped) > 0) velocity.addScaledVector(axis, -speed);
}

/** Clip one projected angle, retaining motion along the other axis. */
export function limitSwing(direction: Vector3, velocity: Vector3, forward: Vector3, axis: Vector3, [min, max]: Range) {
  const x = direction.dot(forward);
  const y = direction.dot(axis);
  const angle = Math.atan2(y, x);
  const stop = Math.max(min, Math.min(max, angle));
  if (stop === angle) return;
  const radius = Math.hypot(x, y);
  const sin = Math.sin(stop);
  const cos = Math.cos(stop);
  direction.addScaledVector(forward, radius * cos - x).addScaledVector(axis, radius * sin - y);
  const speed = velocity.dot(axis) * cos - velocity.dot(forward) * sin;
  if (speed * (angle - stop) > 0) velocity.addScaledVector(axis, -speed * cos).addScaledVector(forward, speed * sin);
}
