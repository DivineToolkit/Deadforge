//! Control points that stand on the models a system draws, for the effects it starts.

use std::ops::Range;
use std::sync::Arc;

use s2_kv3::Seg;
use s2_particle::typed::Value;
use s2_particle::{Entry, List, ParticleFile};
use s2_particle_sim::draw::ModelBatch;
use s2_particle_sim::{ControlPoint, Pose, State, Transform};

use crate::body::Limbs;
use crate::figure::Troupe;
use crate::open::up_to_date;
use crate::sim::Program;

pub(crate) const CLASS: &str = "C_OP_SetControlPointsToModelParticles";

/// One function that puts points on models.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Carrier {
    /// Its position among the operators.
    pub index: usize,
    first: usize,
    number: usize,
    /// The particle whose model the first point stands on.
    source: usize,
    /// Where on the model; without it the points stay with the particles.
    attachment: Option<String>,
}

/// A point on a model.
pub(crate) struct Foot {
    pub point: usize,
    pub limbs: Arc<Limbs>,
    pub pose: Arc<Pose>,
    /// Its place, when the model decides that.
    pub at: Option<ControlPoint>,
}

/// Those of `file` that run in `program`, which was built from it.
pub(crate) fn of(file: &ParticleFile, program: &Program) -> Vec<Carrier> {
    // Most files have none, and to read them takes time.
    if !program.report().functions.iter().any(|f| f.class == CLASS) {
        return Vec::new();
    }
    let file = up_to_date(file);
    let runs = |index: usize| {
        let functions = || program.report().functions.iter().filter(|f| f.class == CLASS && !f.disabled && !matches!(f.state, State::Missing(_)));
        functions().any(|f| f.path.segs().iter().any(|s| matches!(s, Seg::Index(i) if *i == index)))
    };
    let functions = file.system().functions(List::Operators).into_iter().filter_map(Entry::function);
    let carrier = |f: s2_particle::Function<'_>| {
        let o = f.typed().ok()?;
        let get = |name: &str| o.get(name).ok().flatten();
        let int = |name: &str, none: i64| if let Some(Value::Int(v)) = get(name) { usize::try_from(v).unwrap_or(0) } else { none as usize };
        let attached = matches!(get("m_bAttachment"), Some(Value::Bool(true)));
        let name = if let Some(Value::String(s)) = get("m_AttachmentName") { s } else { String::new() };
        Some(Carrier {
            index: f.index,
            first: int("m_nFirstControlPoint", 0),
            number: int("m_nNumControlPoints", 1),
            source: int("m_nFirstSourcePoint", 0),
            attachment: attached.then(|| name.to_ascii_lowercase()),
        })
    };
    functions.filter(|f| f.class() == CLASS && runs(f.index)).filter_map(carrier).collect()
}

impl Carrier {
    /// It places its points itself; without that the simulation does.
    pub fn is_attached(&self) -> bool {
        self.attachment.is_some()
    }

    pub fn points(&self) -> Range<usize> {
        let first = self.first.min(s2_particle_sim::POINTS);
        first..first.saturating_add(self.number).min(s2_particle_sim::POINTS)
    }

    /// Where its points stand after a step that drew `batch`. Models left out of it make it unknown whose each one is.
    pub fn feet<'a>(&'a self, troupe: &'a Troupe, batch: &'a ModelBatch, particles: usize) -> impl Iterator<Item = Foot> + 'a {
        let records = if batch.records.len() == particles { &batch.records[..] } else { &[] };
        self.points().zip(records.iter().skip(self.source)).filter_map(|(point, r)| {
            let (limbs, place) = troupe.stands(r)?;
            let place = transform(place);
            let at = self.attachment.as_ref().and_then(|a| limbs.attachments.get(a)).map(|a| place.then(*a));
            let at = at.map(|t| ControlPoint::at(t.position).turned(t.rotation));
            Some(Foot { point, pose: Arc::new(Pose::rest(&limbs.shape, place)), limbs, at })
        })
    }
}

/// What a matrix, by rows, does, when it squeezes no side more than another.
fn transform([a, b, c, x, d, e, f, y, g, h, i, z]: [f32; 12]) -> Transform {
    let scale = (a * a + d * d + g * g).sqrt();
    let [a, b, c, d, e, f, g, h, i] = [a, b, c, d, e, f, g, h, i].map(|v| if scale > 0.0 { v / scale } else { 0.0 });
    // From the largest of the four, as the others may be 0.
    let four = [1.0 + a - e - i, 1.0 - a + e - i, 1.0 - a - e + i, 1.0 + a + e + i];
    let largest = (0..4).max_by(|p, q| four[*p].total_cmp(&four[*q])).unwrap_or(3);
    let [x4, y4, z4, w4] = four;
    let q = match largest {
        0 => [x4, b + d, c + g, h - f],
        1 => [b + d, y4, f + h, c - g],
        2 => [c + g, f + h, z4, d - b],
        _ => [h - f, c - g, d - b, w4],
    };
    let long = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    let rotation = if scale > 0.0 && long > 0.0 { q.map(|v| v / long) } else { [0.0, 0.0, 0.0, 1.0] };
    Transform { position: [x, y, z], rotation, scale }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matrix_gives_back_what_made_it() {
        for [x, y, z, w] in [[0.0_f32, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.1, 0.0], [0.5, -0.5, 0.5, 0.5], [0.1, 0.2, -0.9, 0.2]] {
            let long: f32 = (x * x + y * y + z * z + w * w).sqrt();
            let made = Transform { position: [1.0, 2.0, 3.0], rotation: [x, y, z, w].map(|v: f32| v / long), scale: 2.5 };
            let [r, s, t] = made.matrix();
            let read = transform([r, s, t].concat().try_into().unwrap());
            for p in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
                let [a, b] = [made, read].map(|m| m.then(Transform { position: p, ..Transform::IDENTITY }).position);
                assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-4), "{made:?} {read:?}");
            }
        }
    }
}
