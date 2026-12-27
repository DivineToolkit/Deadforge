//! What one emitter looks like on its own, told from its file: to find one among many.

use std::collections::BTreeSet;

use s2_particle::ParticleFile;
use s2_particle_sim::draw::BlendMode;
use s2_particle_sim::traits::{Amount, DrawKind, EmitKind};
use s2_particle_sim::Traits;
use serde::Serialize;

use crate::points;
use crate::sim::Program;

/// What an emitter draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Drawn {
    Sprites,
    Ropes,
    Trails,
    Models,
    Decals,
    Lights,
    Look,
}

fn drawn(k: DrawKind) -> Option<Drawn> {
    Some(match k {
        DrawKind::Sprites => Drawn::Sprites,
        DrawKind::Ropes => Drawn::Ropes,
        DrawKind::Trails => Drawn::Trails,
        DrawKind::Models => Drawn::Models,
        DrawKind::Decals => Drawn::Decals,
        DrawKind::Lights => Drawn::Lights,
        DrawKind::ModelLook => Drawn::Look,
        _ => return None,
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Look {
    /// Each kind of drawing once; empty for one that shows nothing itself.
    pub kinds: Vec<Drawn>,
    /// Everything it draws adds light to what is behind.
    pub glows: bool,
    /// Particles come at once, and one after another.
    pub burst: bool,
    pub stream: bool,
    /// It gives particles without an end.
    pub endless: bool,
    pub moves: bool,
    /// Seconds a particle lives, from and to, when the file says so.
    pub life: Option<[f32; 2]>,
    /// Textures, materials and models it draws with, each once.
    pub uses: Vec<String>,
    /// Control points beside 0 that something else has to set for it and what it starts.
    pub points: Vec<u8>,
}

/// The look of a file, and the control points it sets, for those it starts too.
pub(crate) fn of(file: &ParticleFile, program: &Program) -> (Look, BTreeSet<u8>) {
    let own = points::of(file, program);
    let needed = own.needed().iter().filter_map(|p| u8::try_from(p.point).ok()).collect();
    let children = program.report().functions.iter().filter(points::runs).flat_map(|f| &f.points).filter(|u| u.sets && u.of_children);
    let sets = own.places.keys().filter_map(|p| u8::try_from(*p).ok()).chain(children.filter_map(|u| u8::try_from(u.point).ok())).collect();
    let Ok(t) = Traits::read(file) else { return (Look { points: needed, ..Look::default() }, sets) };
    let mut look = Look { points: needed, endless: t.is_endless(), moves: t.moves(), burst: t.initial_particles > 0, ..Look::default() };
    for e in &t.emits {
        match e.kind {
            EmitKind::Burst { .. } => look.burst = true,
            EmitKind::Stream { .. } | EmitKind::Maintain { .. } => look.stream = true,
            _ => {}
        }
    }
    look.life = match t.lifetime {
        Amount::Fixed(v) => Some([v as f32; 2]),
        Amount::Between(a, b) => Some([a as f32, b as f32]),
        _ => None,
    };
    let shown: Vec<_> = t.draws.iter().filter_map(|d| Some((drawn(d.kind)?, d))).collect();
    look.glows = !shown.is_empty()
        && shown.iter().all(|(_, d)| matches!(d.blend, Some(BlendMode::Add | BlendMode::BlendAdd | BlendMode::HalfBlendAdd | BlendMode::Lighten)));
    for (kind, d) in shown {
        if !look.kinds.contains(&kind) {
            look.kinds.push(kind);
        }
        for r in &d.resources {
            if !look.uses.contains(r) {
                look.uses.push(r.clone());
            }
        }
    }
    (look, sets)
}
