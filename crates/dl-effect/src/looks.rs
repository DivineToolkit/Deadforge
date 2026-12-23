//! What a renderer stores for the shader that the simulation does not pass on.

use s2_particle::typed::{FloatSource, ObjectRef, Value};
use s2_particle::{Entry, List, ParticleFile};

use crate::info::Cut;

/// Which value of the particle multiplies a texture's strength, scale, offset u and v, rotation, zoom and bend; 0 is none.
pub(crate) type By = [u8; 7];

const BY: [&str; 7] = [
    "m_nPerParticleBlend",
    "m_nPerParticleScale",
    "m_nPerParticleOffsetU",
    "m_nPerParticleOffsetV",
    "m_nPerParticleRotation",
    "m_nPerParticleZoom",
    "m_nPerParticleDistortion",
];
/// Where the values begin that are random for each particle.
const RANDOM: u8 = 10;

#[derive(Default)]
pub(crate) struct Looks {
    /// Never seen sharp.
    pub glow: bool,
    /// One for each texture entry that is on.
    pub by: Vec<By>,
    pub cut: Option<Cut>,
    /// What the page does otherwise.
    pub faults: Vec<String>,
}

fn choice(o: &ObjectRef<'_>, field: &str) -> u8 {
    match o.get(field) {
        Ok(Some(Value::Enum(e))) => u8::try_from(e.value).unwrap_or(0),
        _ => 0,
    }
}

pub(crate) fn of(file: &ParticleFile, index: usize) -> Looks {
    let renderer = file.system().functions(List::Renderers).into_iter().filter_map(Entry::function).find(|f| f.index == index);
    let Some(o) = renderer.and_then(|f| f.typed().ok()) else { return Looks::default() };
    let on = |t: &ObjectRef<'_>| !matches!(t.get("m_bEnabled"), Ok(Some(Value::Bool(false))));
    let entries = o.objects("m_vecTexturesInput").unwrap_or_default();
    let by: Vec<By> = entries.iter().filter(|t| on(t)).map(|t| t.object("m_TextureControls").map_or([0; 7], |c| BY.map(|f| choice(&c, f)))).collect();
    let mut faults = Vec::new();
    if by.iter().skip(1).flatten().any(|v| *v >= RANDOM) {
        faults.push("a random value of a texture above the first is dealt otherwise than in the game".into());
    }
    let from = choice(&o, "m_nPerParticleAlphaReference");
    let cut = (from > 0).then(|| {
        let softness = match o.get("m_flAlphaReferenceSoftness") {
            Ok(Some(Value::FloatInput(i))) => match i.source {
                FloatSource::Literal(v) => v as f32,
                _ => {
                    faults.push("the edge of its cut changes with time, here it stays hard".into());
                    0.0
                }
            },
            _ => 0.0,
        };
        Cut { by: from, window: choice(&o, "m_nPerParticleAlphaRefWindow"), kind: choice(&o, "m_nAlphaReferenceType"), softness }
    });
    Looks { glow: matches!(o.get(GLOW_ONLY), Ok(Some(Value::Bool(true)))), by, cut, faults }
}

/// Drawn into the glow round bright things and nowhere else.
pub(crate) const GLOW_ONLY: &str = "m_bOnlyRenderInEffectsBloomPass";

/// Whether the page does what the simulation says it leaves out.
pub(crate) fn is_drawn(reason: &str) -> bool {
    reason.contains("m_nPerParticle")
}
