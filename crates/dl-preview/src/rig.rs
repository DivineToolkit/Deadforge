//! The bones of a model: where they rest, and how a mesh hangs on them.

use s2_model::{BonePose, Model};
use serde_json::{json, Value};

use crate::glb::{Glb, List, Use};
use crate::PreviewError;

pub(crate) struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    /// Relative to the parent.
    pub rest: BonePose,
}

/// Column-major, as a `.glb` holds it.
pub(crate) type Matrix = [f32; 16];

#[derive(Default)]
pub(crate) struct Rig {
    pub bones: Vec<Bone>,
    /// The inverse of each bone's rest in the model: right for a mesh that brings none of its own.
    pub inverse_rest: Vec<Matrix>,
}

/// The game's (x, y, z) in inches with Z up to (y, z, x) in metres.
const TO_GLTF: [f32; 16] = {
    let s = 0.0254;
    [0.0, 0.0, s, 0.0, s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]
};

pub(crate) fn to_gltf() -> Value {
    TO_GLTF.to_vec().into()
}

fn unit(q: [f32; 4]) -> [f32; 4] {
    let l = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    if l == 0.0 {
        BonePose::IDENTITY.rotation
    } else {
        q.map(|x| x / l)
    }
}

/// A row-major 3x4 as a column-major 4x4.
pub(crate) fn columns(m: &[f32; 12]) -> Matrix {
    std::array::from_fn(|i| if i % 4 < 3 { m[i % 4 * 4 + i / 4] } else { f32::from(i == 15) })
}

fn inverse(p: &BonePose) -> Option<Matrix> {
    let m = p.matrix();
    let (s2, t) = (p.scale * p.scale, p.position);
    let r: [[f32; 3]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| m[4 * j + i] / s2));
    let row = |i: usize| [r[i][0], r[i][1], r[i][2], -(r[i][0] * t[0] + r[i][1] * t[1] + r[i][2] * t[2])];
    let out: Vec<f32> = [row(0), row(1), row(2)].concat();
    let out: [f32; 12] = out.try_into().ok()?;
    out.iter().all(|x| x.is_finite()).then(|| columns(&out))
}

impl Rig {
    pub fn read(m: &Model) -> Result<Rig, PreviewError> {
        let bad = |e: s2_model::Error| PreviewError::Decode(e.to_string());
        let bones: Vec<Bone> = m
            .skeleton()
            .map_err(bad)?
            .into_iter()
            .map(|b| Bone {
                name: b.name,
                parent: usize::try_from(b.parent).ok(),
                rest: BonePose { position: b.position, rotation: unit(b.rotation), scale: b.scale },
            })
            .collect();
        Self::of(bones, &m.bind_pose().map_err(bad)?)
    }

    /// `world` holds each bone's rest in the model.
    pub fn of(bones: Vec<Bone>, world: &[BonePose]) -> Result<Rig, PreviewError> {
        let inverse_rest = bones
            .iter()
            .zip(world)
            .map(|(b, p)| inverse(p).ok_or_else(|| PreviewError::Decode(format!("the rest pose of bone {} cannot be undone", b.name))))
            .collect::<Result<_, _>>()?;
        Ok(Rig { bones, inverse_rest })
    }
}

/// Where the bones are in a file.
pub(crate) struct Nodes {
    /// The node of bone 0; the others follow in order.
    pub first: usize,
    /// The node over the root bones.
    pub top: usize,
}

/// One node a bone under a node that turns the game's axes. `None` for a model without bones.
pub(crate) fn add_bones(g: &mut Glb, rig: &Rig) -> Result<Option<Nodes>, PreviewError> {
    if rig.bones.is_empty() {
        return Ok(None);
    }
    let first = g.len(List::Nodes);
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); rig.bones.len()];
    let mut roots = Vec::new();
    for (i, b) in rig.bones.iter().enumerate() {
        b.parent.and_then(|p| children.get_mut(p)).unwrap_or(&mut roots).push(first + i);
    }
    for (b, children) in rig.bones.iter().zip(children) {
        let r = &b.rest;
        if [&r.position[..], &r.rotation, &[r.scale]].concat().iter().any(|x| !x.is_finite()) {
            return Err(PreviewError::Decode(format!("the rest pose of bone {} holds a number that is not finite", b.name)));
        }
        let mut n = json!({ "name": b.name, "translation": r.position, "rotation": r.rotation });
        if r.scale != 1.0 {
            n["scale"] = vec![r.scale; 3].into();
        }
        if !children.is_empty() {
            n["children"] = children.into();
        }
        g.push(List::Nodes, n);
    }
    let top = g.push(List::Nodes, json!({ "name": "skeleton", "matrix": to_gltf(), "children": roots }));
    Ok(Some(Nodes { first, top }))
}

/// A skin over all bones; `inverse_bind` takes a mesh's points to each bone.
pub(crate) fn add_skin(g: &mut Glb, nodes: &Nodes, inverse_bind: &[Matrix]) -> Result<usize, PreviewError> {
    let inverse = g.floats(inverse_bind, Use::Data, false)?;
    let joints: Vec<usize> = (nodes.first..nodes.first + inverse_bind.len()).collect();
    Ok(g.push(List::Skins, json!({ "joints": joints, "inverseBindMatrices": inverse, "skeleton": nodes.top })))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn bone(name: &str, parent: Option<usize>, position: [f32; 3], scale: f32) -> Bone {
        Bone { name: name.into(), parent, rest: BonePose { position, scale, ..BonePose::IDENTITY } }
    }

    fn apply(m: &Matrix, p: [f32; 3]) -> [f32; 3] {
        std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
    }

    #[test]
    fn the_inverse_undoes_a_scaled_turned_pose() {
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let p = BonePose { position: [3.0, -4.0, 5.0], rotation: [h, 0.0, 0.0, h], scale: 2.0 };
        let there = columns(&p.matrix());
        let back = apply(&inverse(&p).unwrap(), apply(&there, [1.0, 2.0, 3.0]));
        assert!(back.iter().zip([1.0, 2.0, 3.0]).all(|(a, b)| (a - b).abs() < 1e-5), "{back:?}");
    }

    #[test]
    fn a_scale_of_nothing_names_the_bone() {
        let world = [BonePose { scale: 0.0, ..BonePose::IDENTITY }];
        let e = Rig::of(vec![bone("flat", None, [0.0; 3], 0.0)], &world).err().unwrap().to_string();
        assert!(e.contains("flat"), "{e}");
    }

    #[test]
    fn a_bone_may_come_before_its_parent() {
        let rig = Rig { bones: vec![bone("hand", Some(1), [1.0, 0.0, 0.0], 1.0), bone("arm", None, [0.0, 2.0, 0.0], 1.0)], ..Rig::default() };
        let mut g = Glb::new();
        let n = add_bones(&mut g, &rig).unwrap().unwrap();
        let glb = g.finish(vec![n.top]).unwrap();
        let g = gltf::Gltf::from_slice(&glb).unwrap();
        let top = g.document.default_scene().unwrap().nodes().next().unwrap();
        let arm = top.children().next().unwrap();
        assert_eq!((top.name(), arm.name(), arm.children().next().unwrap().name()), (Some("skeleton"), Some("arm"), Some("hand")));
        // One inch forward, left and up in the game.
        let m = top.transform().matrix();
        let to = |p: [f32; 3]| [0, 1, 2].map(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2]);
        assert_eq!([to([1.0, 0.0, 0.0]), to([0.0, 1.0, 0.0]), to([0.0, 0.0, 1.0])], [[0.0, 0.0, 0.0254], [0.0254, 0.0, 0.0], [0.0, 0.0254, 0.0]]);
    }
}
