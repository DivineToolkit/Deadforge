import { Quaternion, Vector3 } from "three";

const inverse = new Quaternion(), predicted = new Quaternion(), turn = new Quaternion();
const about = new Quaternion(), swing = new Quaternion(), part = new Quaternion();
const axis = new Vector3(), direction = new Vector3();

function blend(a: Quaternion, b: Quaternion, t: number) {
  const k = a.dot(b) < 0 ? -t : t;
  return a.set(a.x * (1 - t) + b.x * k, a.y * (1 - t) + b.y * k,
    a.z * (1 - t) + b.z * k, a.w * (1 - t) + b.w * k).normalize();
}

export type Joint = { rest: Vector3; x: Vector3; restQ: Quaternion; rotation: Quaternion };

// The end joint supplies the predicted frame. Apply the shortest arc to the solved
// segment, then blend swing and axial twist separately in the orient joint's frame.
export function solveTwist(o: Joint, e: Joint, twistWeight: number, swingWeight: number) {
  predicted.copy(e.rotation).multiply(inverse.copy(e.restQ).invert()).multiply(o.restQ);
  axis.subVectors(e.rest, o.rest).normalize().applyQuaternion(inverse.copy(o.restQ).invert());
  direction.subVectors(e.x, o.x).normalize().applyQuaternion(inverse.copy(predicted).invert());
  if (!axis.lengthSq() || !direction.lengthSq()) return;
  predicted.multiply(turn.setFromUnitVectors(axis, direction));
  if (twistWeight === swingWeight) {
    blend(o.rotation, predicted, twistWeight);
    return;
  }
  turn.copy(o.rotation).invert().multiply(predicted);
  const k = turn.x * axis.x + turn.y * axis.y + turn.z * axis.z;
  about.set(axis.x * k, axis.y * k, axis.z * k, turn.w);
  if (about.lengthSq() < 1e-12) about.identity();
  else about.normalize();
  swing.copy(turn).multiply(inverse.copy(about).invert());
  o.rotation.multiply(blend(part.identity(), swing, swingWeight));
  o.rotation.multiply(blend(part.identity(), about, twistWeight)).normalize();
}
