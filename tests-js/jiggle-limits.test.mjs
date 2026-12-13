import assert from "node:assert/strict";
import { test } from "node:test";
import { Vector3 } from "three";
import { limitBase, limitSwing } from "../src/components/jiggleLimits.ts";

const forward = new Vector3(0, 0, 1);
const side = new Vector3(1, 0, 0);
const up = new Vector3(0, 1, 0);
const close = (x, y) => assert.ok(Math.abs(x - y) < 1e-8, `${x} != ${y}`);

test("base spring obeys each local bound and preserves inward velocity", () => {
  const offset = new Vector3(2, 1, -3);
  const velocity = new Vector3(-1, 5, -4);
  limitBase(offset, velocity, forward, [-2, 1]);
  limitBase(offset, velocity, side, [-1, 1]);
  limitBase(offset, velocity, up, [-2, 2]);
  assert.deepEqual(offset.toArray(), [1, 1, -2]);
  assert.deepEqual(velocity.toArray(), [-1, 5, 0]);
});

test("a rotated bone's bounce box rotates with it", () => {
  const local = new Vector3(1, 1, 0).normalize();
  const offset = new Vector3(2, 0, 0);
  limitBase(offset, new Vector3(), local, [-1, 1]);
  close(offset.dot(local), 1);
  close(offset.x - offset.y, 2);
});

test("paired ModelDoc swing limits clip yaw and pitch without shortening the arm", () => {
  const max = 20 * Math.PI / 180;
  for (const sign of [-1, 1]) {
    const direction = new Vector3(sign, -sign, 1).normalize();
    const velocity = new Vector3(sign, -sign, 0);
    limitSwing(direction, velocity, forward, side, [-max, max]);
    close(Math.atan2(direction.x, direction.z), sign * max);
    close(direction.y, -sign / Math.sqrt(3));
    close(velocity.y, -sign);
    limitSwing(direction, velocity, forward, up, [-max, max]);
    close(Math.atan2(direction.y, direction.z), -sign * max);
    assert.ok(Math.abs(Math.atan2(direction.x, direction.z)) <= max);
    close(direction.length(), 1);
  }
});
