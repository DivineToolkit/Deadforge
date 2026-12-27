//! Common parts with values to start from. Each value is the middle or the most frequent one of the game's own effects.

use std::collections::BTreeMap;

use s2_particle::schema::schema;
use s2_particle::typed::ValueError;
use s2_particle::{List, ParticleFile};

use crate::field::{Choice, Field, FloatIn, Map, Source, VecIn};
use crate::op::{Op, PartData};
use crate::parts::{blank, NewPart};
use crate::refusal::{Refusal, Why};
use crate::Session;

pub(crate) struct Start {
    pub list: List,
    class: &'static str,
    pub title: &'static str,
    /// One of the parts of a first emitter.
    is_first: bool,
    pub fields: Vec<(&'static str, Field)>,
}

fn number(value: f64) -> Field {
    Field::FloatInput(FloatIn::literal(value))
}

fn plain(value: f64) -> Field {
    Field::Float { value }
}

fn whole(value: i64) -> Field {
    Field::Int { value }
}

fn between(min: f64, max: f64, sign_flip: bool) -> Field {
    let mode = Choice::Name("PF_RANDOM_MODE_CONSTANT".into());
    Field::FloatInput(FloatIn { source: Source::Random { min, max, mode, seed: 0, sign_flip }, map: Map::Direct })
}

fn vector(value: [f64; 3]) -> Field {
    Field::VecInput { input: VecIn::Literal { value } }
}

fn choice(name: &str) -> Field {
    Field::Choice { choice: Choice::Name(name.into()) }
}

fn color(rgb: [u8; 3]) -> Field {
    Field::Color { color: rgb.to_vec() }
}

const ON: Field = Field::Bool { on: true };

/// A list of one object that names one file.
fn one_file(class: &str, field: &str, name: &str) -> Field {
    let file = Field::File { name: name.into() };
    Field::List { items: vec![Field::Object { class: class.into(), fields: BTreeMap::from([(field.to_owned(), file)]) }] }
}

/// A renderer of additive light with this texture.
fn glowing(texture: &str, bright: f64) -> Vec<(&'static str, Field)> {
    vec![
        ("m_vecTexturesInput", one_file("TextureGroup_t", "m_hTexture", texture)),
        ("m_nOutputBlendMode", choice("PARTICLE_OUTPUT_BLEND_MODE_ADD")),
        ("m_flSelfIllumAmount", number(1.0)),
        ("m_flOverbrightFactor", number(bright)),
    ]
}

pub(crate) fn starts() -> Vec<Start> {
    let start = |list, class, title, fields| Start { list, class, title, is_first: false, fields };
    let first = |list, class, title, fields| Start { list, class, title, is_first: true, fields };
    let float = "C_INIT_InitFloat";
    let mut trails = glowing("materials/particle/sparks/sparks.vtex", 6.0);
    trails.extend([("m_flMaxLength", plain(100.0)), ("m_flLengthFadeInTime", plain(0.1)), ("m_bIgnoreDT", ON)]);
    let mut ropes = glowing("materials/particle/beam_generic_2.vtex", 2.0);
    ropes.extend([("m_nMinTesselation", whole(2)), ("m_nMaxTesselation", whole(4)), ("m_flTextureVWorldSize", number(300.0))]);
    vec![
        first(List::Emitters, "C_OP_InstantaneousEmitter", "A burst of particles", vec![("m_nParticlesToEmit", number(14.0))]),
        start(List::Emitters, "C_OP_ContinuousEmitter", "A steady stream", vec![("m_flEmitRate", number(20.0))]),
        start(List::Emitters, "C_OP_InstantaneousEmitter", "One particle for each point of a snapshot", vec![("m_nSnapshotControlPoint", whole(0))]),
        first(List::Initializers, float, "Lifetime", vec![("m_nOutputField", whole(1)), ("m_InputValue", between(0.5, 0.8, false))]),
        first(List::Initializers, float, "Size", vec![("m_nOutputField", whole(3)), ("m_InputValue", between(10.0, 15.0, false))]),
        start(List::Initializers, float, "Opacity", vec![("m_nOutputField", whole(7)), ("m_InputValue", between(0.5, 0.8, false))]),
        first(List::Initializers, float, "Any rotation", vec![("m_nOutputField", whole(4)), ("m_InputValue", between(0.0, 360.0, true))]),
        start(List::Initializers, float, "Spin speed", vec![("m_nOutputField", whole(5)), ("m_InputValue", between(10.0, 40.0, true))]),
        first(
            List::Initializers,
            "C_INIT_CreateWithinSphereTransform",
            "Around a point, flying off",
            vec![("m_fRadiusMax", number(10.0)), ("m_fSpeedMin", number(50.0)), ("m_fSpeedMax", number(100.0))],
        ),
        start(
            List::Initializers,
            "C_INIT_RingWave",
            "On a ring",
            vec![("m_flInitialRadius", number(30.0)), ("m_flParticlesPerOrbit", number(22.0)), ("m_bEvenDistribution", ON)],
        ),
        start(List::Initializers, "C_INIT_InitFromCPSnapshot", "On the points of a snapshot", vec![]),
        start(
            List::Initializers,
            "C_INIT_PositionOffset",
            "A little higher",
            vec![("m_OffsetMin", vector([0.0, 0.0, 20.0])), ("m_OffsetMax", vector([0.0, 0.0, 20.0]))],
        ),
        first(
            List::Initializers,
            "C_INIT_RandomColor",
            "A colour between two",
            vec![("m_ColorMin", color([254, 207, 120])), ("m_ColorMax", color([255, 139, 36]))],
        ),
        first(List::Operators, "C_OP_Decay", "End at the end of life", vec![]),
        first(List::Operators, "C_OP_BasicMovement", "Move, slowing down", vec![("m_fDrag", number(0.08))]),
        start(List::Operators, "C_OP_FadeInSimple", "Fade in", vec![("m_flFadeInTime", plain(0.1))]),
        first(List::Operators, "C_OP_FadeOutSimple", "Fade out", vec![("m_flFadeOutTime", plain(0.5))]),
        start(List::Operators, "C_OP_InterpolateRadius", "Shrink to nothing", vec![("m_flEndScale", plain(0.0)), ("m_flBias", plain(0.75))]),
        start(List::Operators, "C_OP_ColorInterpolate", "Darken to black", vec![("m_ColorFade", color([0, 0, 0]))]),
        start(List::Operators, "C_OP_SpinUpdate", "Spin by the spin speed", vec![]),
        start(List::Operators, "C_OP_PositionLock", "Follow the control point", vec![]),
        start(
            List::Operators,
            "C_OP_VectorNoise",
            "Wobble",
            vec![
                ("m_nFieldOutput", whole(0)),
                ("m_vecOutputMin", Field::Vector { value: [-5.0; 3] }),
                ("m_vecOutputMax", Field::Vector { value: [5.0; 3] }),
                ("m_fl4NoiseScale", plain(0.28)),
                ("m_bAdditive", ON),
            ],
        ),
        first(List::Renderers, "C_OP_RenderSprites", "A soft glow", glowing("materials/particle/glows/glow07.vtex", 4.0)),
        start(List::Renderers, "C_OP_RenderTrails", "Sparks along their way", trails),
        start(List::Renderers, "C_OP_RenderRopes", "A beam through all particles", ropes),
        start(
            List::Renderers,
            "C_OP_RenderStandardLight",
            "Light on what is around",
            vec![("m_flIntensity", number(3.0)), ("m_flRadiusMultiplier", number(4.0))],
        ),
        start(
            List::Renderers,
            "C_OP_RenderModels",
            "A sphere",
            vec![("m_ModelList", one_file("ModelReference_t", "m_model", "models/particle/aligned_sphere_fx_model.vmdl"))],
        ),
        start(
            List::Renderers,
            "C_OP_RenderProjected",
            "A ring on the ground",
            vec![
                (
                    "m_vecProjectedMaterials",
                    one_file("RenderProjectedMaterial_t", "m_hMaterial", "materials/particle/generic/generic_ring_wave_projected.vmat"),
                ),
                ("m_bEnableProjectedDepthControls", ON),
                ("m_flMinProjectionDepth", plain(-50.0)),
                ("m_flMaxProjectionDepth", plain(150.0)),
            ],
        ),
        start(
            List::Forces,
            "C_OP_CurlNoiseForce",
            "Swirl",
            vec![("m_nNoiseType", choice("PARTICLE_DIR_NOISE_CURL")), ("m_vecNoiseFreq", vector([0.05; 3])), ("m_vecNoiseScale", vector([100.0; 3]))],
        ),
        start(
            List::Forces,
            "C_OP_AttractToControlPoint",
            "Pull to the control point",
            vec![("m_fForceAmount", number(350.0)), ("m_fFalloffPower", plain(0.0))],
        ),
        start(
            List::Forces,
            "C_OP_RandomForce",
            "Push at random",
            vec![("m_MinForce", Field::Vector { value: [-12.0; 3] }), ("m_MaxForce", Field::Vector { value: [12.0; 3] })],
        ),
        start(
            List::Constraints,
            "C_OP_WorldTraceConstraint",
            "Bounce off the ground",
            vec![("m_flBounceAmount", number(0.4)), ("m_flSlideAmount", number(0.25)), ("m_CollisionGroupName", Field::Text { text: "DEBRIS".into() })],
        ),
        start(List::PreEmission, "C_OP_StopAfterCPDuration", "Stop after a time", vec![("m_flDuration", number(2.5))]),
    ]
}

/// The part with its values; an error where the game would not take it in this file.
fn make(file: &mut ParticleFile, s: &Start) -> Result<PartData, ValueError> {
    let none = || ValueError::NotAnObject(s.class.to_owned());
    let at = file.insert_part(s.list, usize::MAX, &blank(s.class).ok_or_else(none)?)?;
    let made = (|| {
        let mut o = file.function_mut(s.list, at)?;
        for (name, value) in &s.fields {
            let (_, f) = schema().field(s.class, name).ok_or_else(|| ValueError::UnknownField { class: s.class, field: (*name).to_owned() })?;
            o.set(name, &value.value(f.ty)?)?;
        }
        let part = file.system().functions(s.list).get(at).and_then(|e| e.function()).map(|f| f.part());
        part.ok_or_else(none)?
    })();
    file.remove_function(s.list, at)?;
    made.map(PartData)
}

impl Session {
    /// Common parts for `list` of this emitter, with values to start from.
    pub fn common(&self, list: List) -> Vec<NewPart> {
        let mut file = self.file().clone();
        let one = |s: Start| Some(NewPart { class: s.class, name: s.title.to_owned(), is_common: true, part: make(&mut file, &s).ok()? });
        starts().into_iter().filter(|s| s.list == list).filter_map(one).collect()
    }

    /// The changes that put a first emitter into an effect without parts: a small burst of glows.
    pub fn first_parts(&self) -> Result<Vec<Op>, Refusal> {
        let not = |w: Why| w.refuse("The parts were not added.");
        if !self.file().system().all_functions().is_empty() {
            return Err(not(Why::plain("There are parts in it already.")));
        }
        let mut file = self.file().clone();
        let mut ops: Vec<Op> = Vec::new();
        for s in starts().into_iter().filter(|s| s.is_first) {
            let index = ops.iter().filter(|o| matches!(o, Op::Insert { list, .. } if *list == s.list)).count();
            let part = make(&mut file, &s).map_err(|e| not(Why::value(&e, None, self.file())))?;
            ops.push(Op::Insert { list: s.list, index, part });
        }
        Ok(ops)
    }
}
