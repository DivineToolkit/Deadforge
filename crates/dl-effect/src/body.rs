//! The hero an effect plays on, standing idle: its bones and hitboxes for the simulation, its attachments for control points.

use std::collections::BTreeMap;
use std::sync::Arc;

use s2_model::{Attachment, BonePose, HitboxShape as Shape, Model};
use s2_particle_sim::model::{Bone, Hitbox, HitboxSet, HitboxShape};
use s2_particle_sim::{Anchor, ControlPoint, ModelShape, Pose, Transform};

use crate::clips::Clips;

/// What heroes play while they stand with their weapon, by the names their files have for it; the first that is there counts.
const IDLES: [&str; 8] = [
    "primary_stand_idle",
    "primary_idle",
    "weapon_stand_idle",
    "weapon_idle",
    "out_of_combat_stand_idle",
    "outofcombat_stand_idle",
    "weapon_stand_idle1",
    "aim_idle",
];

#[derive(Clone)]
pub struct Body {
    /// The compiled model.
    pub(crate) file: Arc<[u8]>,
    pub(crate) limbs: Arc<Limbs>,
    pub(crate) pose: Arc<Pose>,
    root: Transform,
    idle: Option<Arc<Idle>>,
    /// Where its bones are, unless it stands as it was built.
    moved: Option<Arc<Vec<Transform>>>,
}

struct Idle {
    clips: Clips,
    sequence: usize,
    root: Option<usize>,
}

/// The bones and hitboxes of a model and what is attached to them, as it was built.
pub(crate) struct Limbs {
    pub shape: Arc<ModelShape>,
    /// By name in small letters.
    pub attachments: BTreeMap<String, Transform>,
}

impl Limbs {
    pub fn of(model: &Model<'_>) -> s2_model::Result<Limbs> {
        let shape = shape(model)?;
        let attachments = model.attachments()?;
        let attachments = attachments
            .iter()
            .filter_map(|a| {
                Some((a.key.to_ascii_lowercase(), attached(a, |bone| shape.bones.iter().find(|b| b.name.eq_ignore_ascii_case(bone)).map(|b| b.bind))?))
            })
            .collect();
        Ok(Limbs { shape: Arc::new(shape), attachments })
    }
}

impl Body {
    /// From a compiled model. It stands at the origin.
    pub fn read(vmdl: &[u8]) -> Result<Body, String> {
        let model = Model::parse(vmdl).map_err(|e| e.to_string())?;
        let limbs = Limbs::of(&model).map_err(|e| e.to_string())?;
        let first = model.skeleton().map_err(|e| e.to_string())?.iter().position(|b| b.parent < 0);
        let root = first.and_then(|i| limbs.shape.bones.get(i)).map_or(Transform::IDENTITY, |b| b.bind);
        let pose = Pose::rest(&limbs.shape, Transform::IDENTITY);
        let idle = Clips::read(vmdl).ok().and_then(|clips| {
            let plays = |n: &&str| clips.named(n, "").filter(|s| clips.moves_bones(Some(*s)));
            let sequence = IDLES.iter().find_map(plays)?;
            Some(Arc::new(Idle { clips, sequence, root: first }))
        });
        let built = Body { file: vmdl.into(), limbs: Arc::new(limbs), pose: Arc::new(pose), root, idle, moved: None };
        Ok(built.at(0.0).unwrap_or(built))
    }

    /// Whether it moves as it does in the game while nobody plays it.
    pub(crate) fn idles(&self) -> bool {
        self.moved.is_some()
    }

    /// The same so many seconds later; `None` when it does not move.
    pub(crate) fn at(&self, seconds: f32) -> Option<Body> {
        let idle = self.idle.as_ref()?;
        let bones = idle.clips.places(idle.clips.round(idle.sequence, seconds)?)?;
        let whole = |t: &Transform| t.position.iter().chain(&t.rotation).chain([&t.scale]).all(|v| v.is_finite());
        if !bones.iter().all(whole) {
            return None;
        }
        let root = idle.root.and_then(|i| bones.get(i).copied()).unwrap_or(self.root);
        let pose = Pose { place: Transform::IDENTITY, bones: bones.clone(), bounds: None };
        Some(Body { pose: Arc::new(pose), root, moved: Some(Arc::new(bones)), ..self.clone() })
    }

    /// Where an anchor of this hero is. The eyes, the middle and the like are not in the model file: they give its origin.
    pub(crate) fn anchor(&self, anchor: &Anchor) -> ControlPoint {
        let at = match anchor {
            Anchor::RootBone => Some(self.root),
            Anchor::Attachment(name) => {
                let name = name.to_ascii_lowercase();
                match (&self.idle, &self.moved) {
                    (Some(idle), Some(bones)) => idle.clips.attachment(&name, bones),
                    _ => self.limbs.attachments.get(&name).copied(),
                }
            }
            _ => None,
        };
        at.map_or_else(ControlPoint::default, |t| ControlPoint::at(t.position).turned(t.rotation))
    }
}

fn transform(p: &BonePose) -> Transform {
    Transform { position: p.position, rotation: p.rotation, scale: p.scale }
}

fn shape(model: &Model<'_>) -> s2_model::Result<ModelShape> {
    let bones = model.skeleton()?.into_iter().zip(model.bind_pose()?).map(|(b, p)| Bone { name: b.name, bind: transform(&p) }).collect();
    let hitbox = |h: s2_model::Hitbox| {
        let shape = match h.shape {
            Shape::Box => HitboxShape::Box { mins: h.min, maxs: h.max },
            Shape::Sphere => HitboxShape::Sphere { center: h.min, radius: h.radius },
            Shape::Capsule => HitboxShape::Capsule { ends: [h.min, h.max], radius: h.radius },
            _ => return None,
        };
        Some(Hitbox { bone: h.bone, shape })
    };
    let set = |s: s2_model::HitboxSet| HitboxSet { name: s.name, boxes: s.hitboxes.into_iter().filter_map(hitbox).collect() };
    Ok(ModelShape { bones, hitbox_sets: model.hitbox_sets()?.into_iter().map(set).collect() })
}

/// Between its bones by their weights, turned as the heaviest says; `bone` gives the place of one.
pub(crate) fn attached(a: &Attachment, bone: impl Fn(&str) -> Option<Transform>) -> Option<Transform> {
    let places = a.influences.iter().map(|i| {
        let of = if i.root_transform { Transform::IDENTITY } else { bone(&i.bone).unwrap_or(Transform::IDENTITY) };
        (i.weight, of.then(Transform { position: i.offset, rotation: i.rotation, scale: 1.0 }))
    });
    let places: Vec<(f32, Transform)> = places.collect();
    let all: f32 = places.iter().map(|(w, _)| w).sum();
    let (_, heaviest) = places.iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    if all <= 0.0 {
        return Some(*heaviest);
    }
    let middle = |k: usize| places.iter().map(|(w, t)| t.position[k] * w / all).sum();
    Some(Transform { position: [0, 1, 2].map(middle), ..*heaviest })
}

#[cfg(test)]
pub(crate) fn made(bone: &str, at: [f32; 3], radius: f32) -> Body {
    let bind = Transform { position: at, ..Transform::IDENTITY };
    let shape = HitboxShape::Sphere { center: [0.0; 3], radius };
    let boxes = vec![Hitbox { bone: bone.into(), shape }];
    let shape = ModelShape { bones: vec![Bone { name: bone.into(), bind }], hitbox_sets: vec![HitboxSet { name: "default".into(), boxes }] };
    let pose = Pose::rest(&shape, Transform::IDENTITY);
    let limbs = Limbs { shape: Arc::new(shape), attachments: BTreeMap::from([("hand".into(), bind)]) };
    Body { file: Arc::new([]), limbs: Arc::new(limbs), pose: Arc::new(pose), root: bind, idle: None, moved: None }
}
