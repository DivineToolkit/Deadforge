//! The simulation crate behind the few calls the rest needs; nothing else names it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::Deserialize;

use s2_kv3::Seg;
use s2_particle::snapshot::Snapshot;
use s2_particle::typed::Value;
use s2_particle::{Entry, Function, List, ParticleFile};
use s2_particle_sim as engine;
use s2_particle_sim::draw::{
    falloff_curve, AlphaReference, Animation, BeamRecord, BeamSettings, BlendMode, CableBatch, CableSettings, DrawList, Falloff, Feathering, LightKind,
    LightParams, LightRecord, LightSettings, ModelSettings, OmniRecord, OmniSettings, Orientation, ProjectedSettings, RendererSettings, Sort, SpriteBatch,
    SpriteParams, SpriteSettings, SpriteTexture, StripBatch, StripRecord, StripSettings, StripTexture, TextureParams, FACTOR_SEEDS, SHEET_RATE_SEEDS,
};
use s2_particle_sim::math;
use s2_particle_sim::model::ModelSequence;

use crate::body::Body;
use crate::compiled;
use crate::decal::{Mark, Marks};
use crate::figure::{Paints, Shown, Troupe};
use crate::info::{Blend, Cut, Part, PartList, PartState, Runs, Strip, TableState};
use crate::near::Near;
use crate::order::MEASURED_IN;
use crate::packet::{put_f32s, put_u32, LAMP, PARAMS, SURFACE_VALUES, TEXTURE_PARAMS};
use crate::points;
use crate::scene::Scene;

/// The `particles.dll` the rules were last compared with: its length and hash.
const TRACED: (usize, &str) = (6_126_744, "931b0ccafaeb5616ea0d2c176fd28672adf6065e5dd7e7a36241e148a4dd4536");

fn is_traced(dll: &[u8]) -> bool {
    dll.len() == TRACED.0 && blake3::hash(dll).to_hex().as_str() == TRACED.1
}

/// The engine's random numbers and noise.
#[derive(Clone)]
pub struct Tables {
    tables: Arc<engine::Tables>,
    state: TableState,
    build: Option<u32>,
}

impl Tables {
    /// From the bytes of the installed game's `particles.dll`. The rules count as checked for the traced file alone: an
    /// update can change them and leave the numbers as they are.
    pub fn from_game(dll: &[u8]) -> Result<Tables, String> {
        let tables = engine::Tables::from_particles_dll(dll).map_err(|e| e.to_string())?;
        let known = [tables.random_source(), tables.noise_source()].iter().all(|s| *s == engine::Source::Verified);
        let checked = known && is_traced(dll);
        Ok(Tables { tables: Arc::new(tables), state: if checked { TableState::Verified } else { TableState::NewBuild }, build: None })
    }

    /// With the `ClientVersion` of the installed game, if it is known.
    pub fn of_build(self, build: Option<u32>) -> Tables {
        Tables { build, ..self }
    }

    /// Other numbers with the same spread, for a creator who wants to play without the game's.
    pub fn stand_in() -> Tables {
        Tables { tables: Arc::new(engine::Tables::substitute()), state: TableState::Missing, build: Some(MEASURED_IN) }
    }

    /// The same, taken for the game's in a test.
    #[cfg(test)]
    pub fn as_if_checked() -> Tables {
        Tables { state: TableState::Verified, ..Tables::stand_in() }
    }

    pub fn state(&self) -> TableState {
        self.state
    }

    pub(crate) fn build(&self) -> Option<u32> {
        self.build
    }
}

/// A file ready to run, with the snapshot it starts from.
#[derive(Clone)]
pub(crate) struct Program(Arc<engine::Program>, Option<Arc<Snapshot>>);

/// How large models are, by the names the files give them.
pub(crate) type Sizes = Arc<BTreeMap<String, Size>>;

pub(crate) struct Size {
    /// The least and the greatest corner of all its meshes.
    pub corners: [[f32; 3]; 2],
    /// None when nothing of it moves. How large it is in each is read only where a system asks.
    pub sequences: Vec<ModelSequence>,
    /// Whether the game counts it as seen through.
    pub translucent: bool,
}

/// Classes that ask for the box round all that is drawn.
const MEASURING: [&str; 4] = ["C_OP_SetControlPointToCenter", "C_OP_DistanceCull", "C_OP_PinParticleToCP", "C_OP_IntraParticleForce"];

fn runs_at_all(f: &engine::FunctionReport) -> bool {
    !f.disabled && !matches!(f.state, engine::State::Missing(_))
}

/// Whether how much of its sprites is seen goes by the camera and a point.
fn looks_at_point(file: &ParticleFile, index: usize) -> bool {
    let renderer = file.system().functions(List::Renderers).into_iter().filter_map(Entry::function).find(|f| f.index == index);
    let looks = |f: Function<'_>| {
        let inputs = f.typed().ok()?.object("VisibilityInputs").ok()?;
        let point = inputs.effective("m_nCPin").ok()?;
        Some(matches!(point.value(), Some(Value::Int(p)) if *p >= 0))
    };
    renderer.and_then(looks).unwrap_or(false)
}

/// Whether how strong and large its sprites are goes by how much of a point is seen.
pub(crate) fn fades_by_sight(file: &ParticleFile, index: usize) -> bool {
    let renderer = file.system().functions(List::Renderers).into_iter().filter_map(Entry::function).find(|f| f.index == index);
    let even = |f: Function<'_>| {
        let inputs = f.typed().ok()?.object("VisibilityInputs").ok()?;
        let [from, to] = ["m_flInputMin", "m_flInputMax"].map(|n| match inputs.effective(n).ok()?.value()? {
            Value::Int(v) => Some(*v as f64),
            Value::Float(v) => Some(*v),
            _ => None,
        });
        Some(from? == to?)
    };
    looks_at_point(file, index) && !renderer.and_then(even).unwrap_or(false)
}

/// Classes that ask where the camera is.
const WATCHING: [&str; 3] = ["C_OP_ControlPointToRadialScreenSpace", "C_OP_DecayOffscreen", "C_OP_RenderScreenVelocityRotate"];

/// What runs as in the game, but goes by something that is not the same here.
const LEFT_OPEN: [(&[&str], &str); 2] = [
    (&WATCHING, "it goes by the camera, and here that is the one of this picture, not a player's"),
    (&["C_OP_ExternalWindForce"], "the wind of a map is not here"),
];

/// A renderer that draws, with what the page needs of its settings.
pub(crate) struct Drawer {
    pub index: usize,
    /// What sprites and strips share.
    pub settings: SpriteSettings,
    pub strip: Option<Strip>,
}

/// The texels of a gradient that stands for a texture: one row, as stored in a texture.
pub(crate) type Row = Box<[[u8; 4]; 64]>;

/// Functions to play without: the system, the list and the position there.
pub(crate) type Off = (usize, List, usize);

/// An effect with everything it starts, ready to run.
#[derive(Clone)]
pub(crate) struct Whole {
    path: String,
    effect: Arc<engine::Effect>,
    /// Every file that was asked for, by path.
    files: Arc<BTreeMap<String, ParticleFile>>,
    snapshots: Arc<BTreeMap<String, Arc<Snapshot>>>,
}

/// One system of a [`Whole`]; each comes after the one that starts it.
pub(crate) struct Below {
    pub path: String,
    pub program: Program,
    pub parent: Option<usize>,
    /// Its place among the children of that one.
    pub child: usize,
    pub delay: f32,
    pub at_end: bool,
    /// What it asks for beyond its functions and does not get.
    pub asks: Vec<String>,
}

impl Whole {
    pub fn load(path: &str, mut read: impl FnMut(&str) -> Option<ParticleFile>, mut snapshot: impl FnMut(&str) -> Option<Snapshot>) -> Result<Whole, String> {
        let mut files = BTreeMap::new();
        let load = |name: &str| {
            let path = compiled(name);
            let file = read(&path)?;
            files.insert(path, file.clone());
            Some(file)
        };
        let effect = engine::Effect::load(path, load, engine::EffectLimits::default()).map_err(|e| format!("{path} cannot be run: {e}"))?;
        let mut snapshots = BTreeMap::new();
        let effect = effect.with_snapshots(|name| {
            let of = Arc::new(snapshot(&compiled(name))?);
            snapshots.insert(name.to_owned(), Arc::clone(&of));
            Some(of)
        });
        Ok(Whole { path: path.to_owned(), effect: Arc::new(effect), files: Arc::new(files), snapshots: Arc::new(snapshots) })
    }

    pub fn file(&self, path: &str) -> Option<&ParticleFile> {
        self.files.get(path)
    }

    pub fn systems(&self) -> Vec<Below> {
        let below = |(i, s): (usize, &engine::EffectSystem)| Below {
            path: compiled(&s.name),
            program: Program(Arc::clone(&s.program), None),
            parent: s.parent,
            child: s.child,
            delay: s.delay,
            at_end: s.endcap_only,
            asks: self.effect.reasons(i).map(reason).collect(),
        };
        self.effect.systems().iter().enumerate().map(below).collect()
    }

    pub fn starts(&self, configuration: Option<&str>, on: Option<&Body>) -> Vec<Start> {
        Start::all(self.effect.start(Some(configuration.unwrap_or(CONFIGURATION))), on)
    }

    /// The parts of points that the one above system `i` sets for it alone.
    pub fn given(&self, i: usize) -> Vec<(i64, u8)> {
        let runs = |p: &engine::ChildPoint| {
            let above = self.effect.systems().get(p.system).map(|s| s.program.report());
            above.and_then(|r| r.functions.iter().find(|f| f.path == p.function)).is_some_and(|f| !matches!(f.state, engine::State::Missing(_)))
        };
        let of_it = self.effect.child_points().into_iter().filter(|p| p.child == i && runs(p));
        of_it.map(|p| (p.point as i64, points::part(None, p.kind, true))).collect()
    }

    pub fn missing(&self) -> Vec<String> {
        self.effect.missing().iter().map(|n| compiled(n)).collect()
    }

    pub fn is_exact(&self) -> bool {
        self.effect.is_exact()
    }
}

/// What runs: one system on its own, or an effect with everything it starts.
#[derive(Clone)]
pub(crate) enum Source {
    One { file: Box<ParticleFile>, program: Program, sizes: Sizes },
    All(Whole, Sizes),
}

impl Source {
    /// The same without some functions. The files that hold them are not changed, and a file that plays twice loses them
    /// only in the systems named.
    pub fn without(&self, off: &[Off]) -> Result<Source, String> {
        if off.is_empty() {
            return Ok(self.clone());
        }
        match self {
            Source::One { file, program: Program(_, snapshot), sizes } => {
                let own = off.iter().map(|(system, list, index)| (*system == 0).then_some((*list, *index)));
                let own: Vec<(List, usize)> = own.collect::<Option<_>>().ok_or("The effect has no such system.")?;
                let program = engine::Program::build_without(file, &own).map_err(|e| e.to_string())?;
                Ok(Source::One { file: file.clone(), program: Program(Arc::new(program), snapshot.clone()), sizes: Arc::clone(sizes) })
            }
            Source::All(whole, sizes) => {
                let load = |name: &str| whole.files.get(&compiled(name)).cloned();
                let effect = engine::Effect::load_without(&whole.path, load, engine::EffectLimits::default(), off).map_err(|e| e.to_string())?;
                let effect = effect.with_snapshots(|name| whole.snapshots.get(name).cloned());
                Ok(Source::All(Whole { effect: Arc::new(effect), ..whole.clone() }, Arc::clone(sizes)))
            }
        }
    }

    pub fn max_particles(&self) -> usize {
        match self {
            Source::One { program, .. } => program.max_particles(),
            Source::All(whole, _) => whole.effect.systems().iter().map(|s| s.program.definition().max_particles).sum(),
        }
    }

    /// Whether what its particles do goes by the camera, not only how they are drawn.
    pub fn is_steered(&self) -> bool {
        let steers = |p: &engine::Program| p.report().functions.iter().filter(|f| runs_at_all(f)).any(|f| WATCHING.contains(&f.class.as_str()));
        match self {
            Source::One { program, .. } => steers(&program.0),
            Source::All(whole, _) => whole.effect.systems().iter().any(|s| steers(&s.program)),
        }
    }
}

impl Program {
    pub fn build(file: &ParticleFile) -> Result<Program, engine::SimError> {
        engine::Program::build(file).map(|p| Program(Arc::new(p), None))
    }

    /// `load` gives the snapshot of a path.
    pub fn with_snapshot(mut self, load: impl FnOnce(&str) -> Option<Snapshot>) -> Program {
        self.1 = self.0.definition().snapshot.as_ref().and_then(|(name, _)| load(&compiled(name))).map(Arc::new);
        self
    }

    pub fn report(&self) -> &engine::SystemReport {
        self.0.report()
    }

    /// Whether it asks how large it or what it starts is.
    pub fn measures(&self) -> bool {
        self.0.report().functions.iter().any(|f| !f.disabled && MEASURING.contains(&f.class.as_str()))
    }

    fn bind(&self, mut sim: engine::Sim) -> engine::Sim {
        if let (Some(snapshot), Some((_, point))) = (&self.1, &self.0.definition().snapshot) {
            sim.set_snapshot(*point, Some(Arc::clone(snapshot)));
        }
        sim
    }

    pub fn configurations(&self) -> &[engine::Configuration] {
        self.0.configurations()
    }

    pub fn max_particles(&self) -> usize {
        self.0.definition().max_particles
    }

    pub fn starts(&self, configuration: Option<&str>, on: Option<&Body>) -> Vec<Start> {
        Start::all(self.0.start(Some(configuration.unwrap_or(CONFIGURATION))), on)
    }

    /// The seven lists of `file`, which it was built from, with how each function runs. `clothless`: the renderers whose models
    /// have no cloth.
    pub fn lists(&self, file: &ParticleFile, clothless: &[usize]) -> Vec<PartList> {
        let functions = &self.0.report().functions;
        let part = |f: &engine::FunctionReport| {
            let index = f.path.segs().iter().find_map(|s| if let Seg::Index(i) = s { Some(*i) } else { None }).unwrap_or(0);
            let (state, reasons) = match &f.state {
                engine::State::Implemented => (PartState::Exact, Vec::new()),
                engine::State::Approximate(r) => {
                    let left: Vec<_> =
                        r.iter().filter(|r| !(is_cloth(r) && clothless.contains(&index) && f.path.to_string().starts_with(List::Renderers.key()))).collect();
                    let state = match () {
                        () if left.is_empty() => PartState::Exact,
                        () if left.iter().all(|r| is_open(r)) => PartState::Unsure,
                        () => PartState::About,
                    };
                    (state, left.into_iter().map(reason).collect())
                }
                engine::State::Missing(r @ engine::Reason::Dropped) => (PartState::Off, vec![reason(r)]),
                engine::State::Missing(r) => (PartState::Missing, vec![reason(r)]),
                _ => (PartState::About, vec!["how well it runs is not known to the preview yet".into()]),
            };
            let (state, reasons) = match LEFT_OPEN.iter().find(|(classes, _)| classes.contains(&f.class.as_str())) {
                Some((_, why)) if matches!(state, PartState::Exact | PartState::Unsure | PartState::About) => {
                    (if state == PartState::Exact { PartState::Unsure } else { state }, reasons.into_iter().chain([(*why).to_owned()]).collect())
                }
                _ => (state, reasons),
            };
            let (state, reasons) = if f.disabled { (PartState::Off, vec!["it is turned off in the file".into()]) } else { (state, reasons) };
            Part { index, class: f.class.clone(), state, reasons, runs: Runs::Always, settings: Vec::new() }
        };
        let of = |l: List| functions.iter().filter(move |f| f.path.to_string().starts_with(&format!("{}[", l.key())));
        let mut lists: Vec<PartList> = List::ALL.into_iter().map(|l| PartList { key: l.key(), name: name(l), parts: of(l).map(part).collect() }).collect();
        for (l, list) in List::ALL.into_iter().zip(&mut lists) {
            for f in file.system().functions(l).into_iter().filter_map(Entry::function) {
                list.parts.iter_mut().filter(|p| p.index == f.index).for_each(|p| p.runs = runs(&f));
            }
        }
        lists
    }

    /// What the system asks for beyond its functions. The page lists children on their own.
    pub fn system(&self) -> Vec<String> {
        let done = |r: &&engine::Reason| matches!(r, engine::Reason::Field { field } if field == "m_Children" || field == "m_hSnapshot" && self.1.is_some());
        self.0.report().system.iter().filter(|r| !done(r)).map(reason).collect()
    }

    pub fn drawers(&self) -> Vec<Drawer> {
        let drawer = |(index, settings)| match settings {
            RendererSettings::Sprite(settings) => Some(Drawer { index, settings, strip: None }),
            RendererSettings::Strip(s) => Some(Drawer::of_strip(index, s)),
            _ => None,
        };
        self.0.renderers().filter_map(drawer).collect()
    }

    /// The renderers that the page draws without sprites and strips.
    pub fn solids(&self) -> impl Iterator<Item = usize> + '_ {
        use RendererSettings::{Beam, Cable, Light, Model, Omni, Projected};
        self.0.renderers().filter(|(_, s)| matches!(s, Model(_) | Cable(_) | Light(_) | Omni(_) | Beam(_) | Projected(_))).map(|(i, _)| i)
    }

    /// Renderers that the page shows nothing of, and why; `None` for one that has nothing to show.
    pub fn unseen(&self) -> impl Iterator<Item = (usize, Option<&'static str>)> + '_ {
        self.0.renderers().filter_map(|(i, s)| {
            let why = match s {
                RendererSettings::Status(_) => Some("how it changes the look of the hero under it is not drawn yet"),
                RendererSettings::Shake(_) => Some("the game shakes the camera; the preview's camera stands still"),
                RendererSettings::Blob(_) => Some("the liquid its particles melt into is not drawn yet"),
                RendererSettings::Nothing => None,
                _ => return None,
            };
            Some((i, why))
        })
    }

    pub fn beams(&self) -> Vec<(usize, BeamSettings)> {
        self.0.renderers().filter_map(|(i, s)| if let RendererSettings::Beam(s) = s { Some((i, s)) } else { None }).collect()
    }

    /// Whether it looks different from another place, beyond how it is drawn.
    pub fn watches(&self, file: &ParticleFile) -> bool {
        let index = |f: &engine::FunctionReport| f.path.segs().iter().find_map(|s| if let Seg::Index(i) = s { Some(*i) } else { None });
        let now = crate::open::up_to_date(file);
        self.0
            .report()
            .functions
            .iter()
            .filter(|f| runs_at_all(f))
            .any(|f| WATCHING.contains(&f.class.as_str()) || f.class == "C_OP_RenderSprites" && index(f).is_some_and(|i| looks_at_point(&now, i)))
    }

    pub fn models(&self) -> Vec<(usize, ModelSettings)> {
        self.0.renderers().filter_map(|(i, s)| if let RendererSettings::Model(s) = s { Some((i, s)) } else { None }).collect()
    }

    pub fn lights(&self) -> Vec<(usize, LightSettings)> {
        self.0.renderers().filter_map(|(i, s)| if let RendererSettings::Light(s) = s { Some((i, s)) } else { None }).collect()
    }

    pub fn round_lights(&self) -> Vec<(usize, OmniSettings)> {
        self.0.renderers().filter_map(|(i, s)| if let RendererSettings::Omni(s) = s { Some((i, s)) } else { None }).collect()
    }

    pub fn decals(&self) -> Vec<(usize, ProjectedSettings)> {
        self.0.renderers().filter_map(|(i, s)| if let RendererSettings::Projected(s) = s { Some((i, s)) } else { None }).collect()
    }

    pub fn cables(&self) -> Vec<(usize, CableSettings)> {
        self.0.renderers().filter_map(|(i, s)| if let RendererSettings::Cable(s) = s { Some((i, s)) } else { None }).collect()
    }
}

/// Classes that wait for the end by themselves, whatever the file says.
const WAITING: [&str; 3] = ["C_OP_EndCapDecay", "C_OP_EndCapTimedDecay", "C_OP_LerpEndCapScalar"];

fn runs(f: &Function<'_>) -> Runs {
    if WAITING.contains(&f.class()) {
        return Runs::After;
    }
    match f.typed().ok().and_then(|o| o.get("m_nOpEndCapState").ok().flatten()) {
        Some(Value::Enum(e)) if e.value == 0 => Runs::Before,
        Some(Value::Enum(e)) if e.value == 1 => Runs::After,
        _ => Runs::Always,
    }
}

/// It matters only for models with cloth.
fn is_cloth(r: &engine::Reason) -> bool {
    matches!(r, engine::Reason::Field { field } if field == "m_bEnableClothSimulation")
}

/// It runs by a rule that nobody proved, rather than differently.
fn is_open(r: &engine::Reason) -> bool {
    matches!(r, engine::Reason::Unproven(_) | engine::Reason::UnprovenInput { .. } | engine::Reason::Unstored(_))
}

fn reason(r: &engine::Reason) -> String {
    match r {
        engine::Reason::Class => "the preview does not run this class yet".into(),
        engine::Reason::Dropped => "the game drops it when it loads the file".into(),
        engine::Reason::SheetTimes => "how long the pictures of a texture play could not be read, so what should live that long keeps the life it had".into(),
        engine::Reason::LightStyle => "the light style by which it flickers could not be read, so it shines evenly".into(),
        engine::Reason::Field { field } if field.ends_with(".m_nTextureType") => {
            "a texture that moves its pictures or holds light worked out before is not used".into()
        }
        engine::Reason::Field { field } if bends_bolt(field) => "the path its bolt takes is bent or moved, and here it runs straight from end to end".into(),
        r => r.to_string(),
    }
}

/// Whether the field is one that only lightning leaves unread; one with ` = ` names a point that cannot be.
pub(crate) fn bends_bolt(field: &str) -> bool {
    field == "m_bSaveOffset" || field.starts_with("m_PathParams") && !field.contains(" = ")
}

fn name(l: List) -> &'static str {
    match l {
        List::PreEmission => "Before emission",
        List::Emitters => "Emitters",
        List::Initializers => "Initializers",
        List::Operators => "Operators",
        List::Forces => "Forces",
        List::Constraints => "Constraints",
        List::Renderers => "Renderers",
    }
}

/// What the random numbers of the texture entry `i` are made with; `sheets` when any of them has one.
pub(crate) fn seeds(i: usize, sheets: bool) -> [f32; 10] {
    let i = i.min(FACTOR_SEEDS.len() - 1);
    let s = &FACTOR_SEEDS[i][usize::from(sheets)];
    let ([u, v], [x, y]) = (s.offset, s.randomize);
    [s.blend, s.scale, u, v, s.rotation, s.zoom, s.distortion, SHEET_RATE_SEEDS[i], x, y]
}

/// Which value of the particle multiplies a texture's strength, scale, offset u and v, rotation, zoom and bend; 0 is none.
pub(crate) fn factors(t: &SpriteTexture) -> [u8; 7] {
    let f = &t.factors;
    [f.blend, f.scale, f.offset[0], f.offset[1], f.rotation, f.zoom, f.distortion].map(|f| f.0)
}

impl Drawer {
    fn of_strip(index: usize, s: StripSettings) -> Drawer {
        let strip = Strip { limited: s.limits_size, clamp_v: s.clamp_v, along: s.texture == StripTexture::Along, steps: s.steps, step_scale: s.step_scale };
        let mut settings = SpriteSettings::default();
        settings.blend = s.blend;
        settings.orientation = s.orientation;
        settings.sort = s.sort;
        settings.textures = s.textures;
        settings.gamma_correct_colors = s.gamma_correct_colors;
        settings.animation = s.animation;
        settings.animation_rate = s.animation_rate;
        settings.animate_in_fps = s.animate_in_fps;
        settings.blend_frames = s.blend_frames;
        settings.start_fade_dot = s.start_fade_dot;
        settings.end_fade_dot = s.end_fade_dot;
        settings.feathering = s.feathering;
        settings.disable_depth_test = s.disable_depth_test;
        settings.reverse_depth_test = s.reverse_depth_test;
        settings.alpha_reference = s.alpha_reference;
        settings.crops = s.crops;
        settings.refraction = s.refraction;
        settings.only_in_glow = s.only_in_glow;
        Drawer { index, settings, strip: Some(strip) }
    }

    pub fn cut(&self) -> Option<Cut> {
        let of = |a: AlphaReference| Cut { by: a.reference.0, window: a.window.0, opaque_texture: a.opaque_texture, opaque_particle: a.opaque_particle };
        self.settings.alpha_reference.map(of)
    }

    /// What runs its sheet when that is not the age.
    pub fn clock(&self) -> Option<Animation> {
        Some(self.settings.animation).filter(|a| *a != Animation::FixedRate && !self.is_rope())
    }

    /// Whole passes of the sheet for each second, or for each whole number of [`Self::clock`].
    pub fn sheet_rate(&self) -> f32 {
        if self.clock() == Some(Animation::ManualFrames) {
            1.0
        } else {
            self.settings.animation_rate
        }
    }

    pub fn is_rope(&self) -> bool {
        self.strip.is_some_and(|s| s.along)
    }

    fn known_blend(&self) -> Option<Blend> {
        Some(match self.settings.blend {
            BlendMode::Alpha => Blend::Alpha,
            BlendMode::Add => Blend::Add,
            BlendMode::BlendAdd => Blend::BlendAdd,
            BlendMode::HalfBlendAdd => Blend::HalfBlendAdd,
            BlendMode::NegHalfBlendAdd => Blend::NegHalfBlendAdd,
            BlendMode::Mod2x => Blend::Mod2x,
            BlendMode::Lighten => Blend::Lighten,
            _ => return None,
        })
    }

    pub fn blend(&self) -> Blend {
        self.known_blend().unwrap_or(Blend::Alpha)
    }

    /// `m_nOrientationType`.
    fn known_orientation(&self) -> Option<u8> {
        Some(match self.settings.orientation {
            Orientation::ScreenAligned => 0,
            Orientation::ScreenZAligned => 1,
            Orientation::WorldZAligned => 2,
            Orientation::ParticleNormal => 3,
            Orientation::ScreenAlignToNormal => 4,
            Orientation::Full3Axis => 5,
            _ => return None,
        })
    }

    pub fn orientation(&self) -> u8 {
        self.known_orientation().unwrap_or(0)
    }

    /// What the page has no rule for and draws in the plainest way.
    pub fn unknown(&self) -> impl Iterator<Item = &'static str> {
        let blend = self.known_blend().is_none().then_some("how it blends with what is behind it");
        blend.into_iter().chain(self.known_orientation().is_none().then_some("which way it faces"))
    }

    /// Trails always are, ropes never.
    pub fn is_sorted(&self) -> bool {
        !self.is_rope() && (self.strip.is_some() || self.settings.sort == Sort::Nearest)
    }

    pub fn is_feathered(&self) -> bool {
        self.settings.feathering != Feathering::Off
    }
}

/// The set of control points that the game takes when an ability names none.
pub(crate) const CONFIGURATION: &str = "game";

#[derive(Debug, Clone, PartialEq)]
enum On {
    Filed(engine::StartPoint),
    /// The ability's code says so.
    Anchor(engine::Anchor),
}

/// A control point at the begin. Without a hero, what is attached to one stands as if it were at the origin.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Start {
    pub point: usize,
    place: engine::ControlPoint,
    /// What it goes along with, when that is a part of the hero.
    on: Option<On>,
    /// The effect's file says it.
    pub filed: bool,
    /// What the game attaches it to; `None` for a fixed place.
    pub attach: Option<String>,
    /// It goes on moving with that.
    pub follows: bool,
    /// It begins at a bone or an attachment of a hero.
    pub on_hero: bool,
    /// No hero is there: it is in the scene or at the camera.
    pub fixed: bool,
}

impl Start {
    pub fn new(point: usize, at: [f32; 3]) -> Start {
        Start { point, place: engine::ControlPoint::at(at), on: None, filed: false, attach: None, follows: false, on_hero: false, fixed: false }
    }

    /// At an attachment of the hero, as code puts it.
    pub fn attached(point: usize, name: &str, hero: Option<&Body>) -> Start {
        let anchor = engine::Anchor::Attachment(name.to_owned());
        let place = hero.map(|h| h.anchor(&anchor)).unwrap_or_default();
        let attach = Some(format!("follows \"{name}\" on the hero"));
        Start { place, on: Some(On::Anchor(anchor)), attach, follows: true, on_hero: true, ..Start::new(point, [0.0; 3]) }
    }

    /// Those that are somewhere, by what the file or the game's habit says.
    fn all(start: engine::Start, on: Option<&Body>) -> Vec<Start> {
        let known = start.points.into_iter().filter(|p| p.origin != engine::Origin::Unknown);
        let on_hero = |p: &engine::StartPoint| matches!(p.anchor, engine::Anchor::RootBone | engine::Anchor::Attachment(_));
        let one = |p: engine::StartPoint| Start {
            point: p.point,
            place: p.at(&on.map(|b| b.anchor(&p.anchor)).unwrap_or_default()),
            on: Some(p.clone()).filter(|p| p.follows && on_hero(p)).map(On::Filed),
            filed: p.origin == engine::Origin::File,
            attach: attached(&p),
            follows: p.follows && p.anchor != engine::Anchor::Scene,
            on_hero: on_hero(&p),
            fixed: matches!(p.anchor, engine::Anchor::Scene | engine::Anchor::Camera),
        };
        known.map(one).collect()
    }

    pub fn at(&self) -> [f32; 3] {
        self.place.position
    }

    /// Where it is with the hero as it stands now; `None` when it does not go along.
    pub fn along(&self, hero: &Body) -> Option<Start> {
        let place = match self.on.as_ref()? {
            On::Filed(p) => p.at(&hero.anchor(&p.anchor)),
            On::Anchor(a) => hero.anchor(a),
        };
        Some(Start { place, ..self.clone() })
    }

    /// Turned as it is, at another place.
    pub fn moved(&self, at: [f32; 3]) -> Start {
        Start { place: engine::ControlPoint { position: at, ..self.place }, ..self.clone() }
    }
}

fn attached(p: &engine::StartPoint) -> Option<String> {
    let whose = if p.entity.eq_ignore_ascii_case("parent") { "the owner's parent" } else { "the hero" };
    let what = match &p.anchor {
        engine::Anchor::Scene => return None,
        engine::Anchor::Model if p.origin == engine::Origin::Default => "what the effect plays on".into(),
        engine::Anchor::Model => format!("the origin of {whose}"),
        engine::Anchor::RootBone => format!("the root bone of {whose}"),
        engine::Anchor::Attachment(name) => format!("\"{name}\" on {whose}"),
        engine::Anchor::Eyes => format!("the eyes of {whose}"),
        engine::Anchor::Overhead => format!("a point above {whose}"),
        engine::Anchor::Center => format!("the centre of {whose}"),
        engine::Anchor::Camera => "the camera".into(),
        engine::Anchor::Water => format!("the water below {whose}"),
        engine::Anchor::HealthBar => format!("the health bar of {whose}"),
        _ => "a place only the game knows".into(),
    };
    Some(format!("{} {what}", if p.follows { "follows" } else { "begins at" }))
}

/// How the random values of one play are dealt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cast {
    /// As the game plays effects; the number stands for its clock.
    Game(u32),
    /// As the engine runs an effect created with a seed: one particle at a time.
    Seeded(u32),
}

/// How an effect is told to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// What lives plays out, and what waits for the end begins: how the game ends what lasts.
    Full,
    /// What lives plays out, and what waits for the end never starts.
    Plain,
    /// All of it is gone at once: how the game ends beams and previews of targets.
    Gone,
}

/// A running effect. A clone runs on as the original does.
#[derive(Clone)]
pub(crate) struct Play(engine::Sim);

/// What a cable renderer draws with: its surface, and the hashes of the names of its numbers and of its vectors.
#[derive(Clone)]
pub(crate) struct Cable {
    pub surface: usize,
    pub floats: Vec<u32>,
    pub vectors: Vec<u32>,
}

/// What the renderers of a system draw with, by their position.
#[derive(Clone, Default)]
pub(crate) struct Props {
    pub sheets: Sheets,
    /// What runs the sheet, for those where it is not the age.
    pub clocks: BTreeMap<usize, Animation>,
    /// Strips that fade near the camera, as sprites do.
    pub fading: BTreeSet<usize>,
    /// How far sprites move towards the camera, where they do.
    pub pulls: BTreeMap<usize, f32>,
    pub troupes: BTreeMap<usize, Troupe>,
    pub cables: BTreeMap<usize, Cable>,
    pub lights: BTreeMap<usize, LightSettings>,
    pub marks: BTreeMap<usize, Marks>,
    /// Those of the whole effect, for surfaces and for decals.
    pub paints: Paints,
    pub stamps: Paints,
}

/// One frame as the simulation gives it; its buffers are reused.
#[derive(Default)]
pub(crate) struct Drawn {
    list: DrawList,
    props: Props,
    /// The pieces of each model renderer.
    pieces: Vec<(usize, Shown)>,
    /// The numbers of each cable's surface.
    values: Vec<[f32; SURFACE_VALUES]>,
    lamps: Vec<(usize, Vec<[f32; LAMP]>)>,
    marks: Vec<(usize, Vec<Mark>)>,
    broken: usize,
}

/// For renderers whose texture has a sheet: the row of each sequence number.
pub(crate) type Sheets = BTreeMap<usize, Vec<i32>>;

impl Play {
    pub fn new(source: &Source, tables: &Tables, cast: Cast, scene: &Arc<Scene>) -> Result<Play, String> {
        let options = match cast {
            Cast::Game(n) => engine::Options::unseeded(n),
            Cast::Seeded(n) => engine::Options::seeded(n),
        };
        let (sim, sizes) = match source {
            Source::One { program, sizes, .. } => (engine::Sim::new(program.0.clone(), tables.tables.clone(), options).map(|sim| program.bind(sim)), sizes),
            Source::All(whole, sizes) => (whole.effect.play(tables.tables.clone(), options), sizes),
        };
        let mut sim = sim.map_err(|e| e.to_string())?;
        for (name, size) in sizes.iter() {
            sim.set_model_box(name, size.corners);
            sim.set_model_translucent(name, size.translucent);
            if !size.sequences.is_empty() {
                sim.set_model_sequences(name, size.sequences.clone());
            }
        }
        let flickers = |s: &engine::Sim| s.program().renderers().any(|(_, r)| matches!(r, RendererSettings::Omni(o) if o.style.is_some()));
        if sim.systems().into_iter().any(flickers) {
            scene.light_styles().iter().for_each(|(name, style)| sim.set_light_style(name, style.clone()));
        }
        sim.set_world(Arc::<Scene>::clone(scene));
        Ok(Play(sim))
    }

    /// `drawn` is what draws each system: control points can go with its models.
    pub fn step(&mut self, dt: f32, drawn: &[Drawn]) {
        self.0.step_with(dt, &mut |h| drawn.get(h.system)?.props.troupes.get(&h.renderer)?.stands(&h.record, h.attachment));
    }

    /// What it met so far that differs from the game. The parts say on their own which model cannot be followed, and
    /// [`Self::unnumbered`] what models leave open.
    pub fn remarks(&self) -> Vec<String> {
        let told = [engine::Reason::DrawnModel, engine::Reason::Unnumbered];
        self.0.systems().into_iter().flat_map(engine::Sim::remarks).filter(|r| !told.contains(r)).map(|r| reason(&r)).collect()
    }

    /// Says so when particles can be put on a model that has no hitboxes for them; known before it plays.
    pub fn unnumbered(&self) -> Option<String> {
        let points: BTreeSet<usize> = self.0.systems().into_iter().flat_map(engine::Sim::unnumbered_points).collect();
        let named: Vec<String> = points.iter().map(usize::to_string).collect();
        let at = named.join(", ");
        (!points.is_empty())
            .then(|| format!("without a model that has hitboxes at control point {at}, the game can leave behind particles that follow it here"))
    }

    pub fn seconds(&self) -> f32 {
        self.0.time().target
    }

    /// Particles alive in each system.
    pub fn alive(&self) -> Vec<usize> {
        self.0.systems().into_iter().map(engine::Sim::count).collect()
    }

    /// Where the whole effect counts as being among others, and what is added to how far that is.
    pub fn sort(&self) -> [f32; 4] {
        let [x, y, z] = self.0.sort_place();
        [x, y, z, self.0.program().definition().sort_bias]
    }

    pub fn is_finished(&self) -> bool {
        self.0.is_finished()
    }

    pub fn place(&mut self, p: &Start) {
        self.0.set_point(p.point, p.place);
    }

    /// Puts a hero at a control point; the point stays where it is.
    pub fn stand(&mut self, point: usize, hero: &Body) {
        self.0.set_model(point, Some(Arc::clone(&hero.limbs.shape)));
        self.pose(point, hero);
    }

    /// Moves the hero that stands there.
    pub fn pose(&mut self, point: usize, hero: &Body) {
        self.0.set_pose(point, Arc::clone(&hero.pose));
    }

    /// Tells it to end; what it started hears of it as in the game.
    pub fn stop(&mut self, how: Ending) {
        let (wake_on_stop, play_endcap, remove_all) = (how != Ending::Plain, how == Ending::Full, how == Ending::Gone);
        self.0.stop_now(engine::Stop { infinite_only: false, remove_all, wake_on_stop, play_endcap });
    }

    /// Draws each system into its own list.
    pub fn draw(&self, out: &mut [Drawn]) {
        self.0.systems().into_iter().zip(out).for_each(|(s, out)| draw(s, out));
    }
}

fn draw(sim: &engine::Sim, out: &mut Drawn) {
    sim.draw(&mut out.list);
    out.broken = 0;
    let time = sim.time().target;
    let Drawn { list, props, pieces, values, lamps, marks, broken } = out;
    marks.clear();
    for b in &list.projected {
        if let Some(m) = props.marks.get(&b.renderer) {
            let (all, lost) = m.play(b, &props.stamps, time);
            marks.push((b.renderer, all));
            *broken += lost;
        }
    }
    lamps.clear();
    for b in &list.lights {
        let Some(s) = props.lights.get(&b.renderer) else { continue };
        let mut all: Vec<_> = b.records.iter().map(|r| lamp(s, &b.params, r)).collect();
        all.retain(|l| l.iter().all(|v| v.is_finite()));
        *broken += b.records.len() - all.len();
        lamps.push((b.renderer, all));
    }
    for b in &list.omni {
        let mut all: Vec<_> = b.records.iter().map(round_lamp).collect();
        all.retain(|l| l.iter().all(|v| v.is_finite()));
        *broken += b.records.len() - all.len();
        lamps.push((b.renderer, all));
    }
    for b in &list.beams {
        let mut all: Vec<_> = b.records.iter().map(long_lamp).collect();
        all.retain(|l| l.iter().all(|v| v.is_finite()));
        *broken += b.records.len() - all.len();
        lamps.push((b.renderer, all));
    }
    pieces.clear();
    for b in &list.models {
        if let Some(t) = props.troupes.get(&b.renderer) {
            let shown = t.play(b, &props.paints, time);
            *broken += shown.broken;
            pieces.push((b.renderer, shown));
        }
    }
    list.cables.retain(|b| props.cables.contains_key(&b.renderer));
    values.clear();
    for b in &mut list.cables {
        let of = props.cables.get(&b.renderer).and_then(|c| Some(props.paints.get(c.surface)?.values(&given(c, b), time)));
        let of = of.unwrap_or([f32::NAN; SURFACE_VALUES]);
        values.push(of);
        *broken += drop_broken_cables(b, &of);
    }
    let particles = sim.particles();
    for b in &mut out.list.sprites {
        let known = b.records.len() == particles.len();
        if let Some(clock) = out.props.clocks.get(&b.renderer).filter(|_| known) {
            b.records.iter_mut().enumerate().for_each(|(i, r)| r.age = on_clock(*clock, particles, i, r.age));
        }
        out.broken += drop_broken(b, |i| if known { particles.vector(engine::Attribute::TINT, i) } else { [0.0; 3] });
        if let Some(rows) = out.props.sheets.get(&b.renderer) {
            b.map_sequences(rows);
        }
    }
    for b in &mut out.list.strips {
        if let Some(clock) = out.props.clocks.get(&b.renderer).filter(|_| b.records.len() == particles.len()) {
            b.records.iter_mut().enumerate().for_each(|(i, r)| r.age = on_clock(*clock, particles, i, r.age));
        }
        out.broken += drop_broken_strips(b);
        if let Some(rows) = out.props.sheets.get(&b.renderer) {
            b.map_sequences(rows);
        }
    }
}

/// What the game sends in place of the age (`2D4710`).
fn on_clock(clock: Animation, particles: &engine::Particles, i: usize, age: f32) -> f32 {
    match clock {
        Animation::FitLifetime => {
            let life = particles.float(engine::Attribute::LIFETIME, i);
            if life > 0.0 {
                age / life
            } else {
                0.0
            }
        }
        Animation::ManualFrames => particles.float(engine::Attribute::MANUAL_ANIMATION_FRAME, i),
        _ => age,
    }
}

/// Whether [`lamp`] has a rule for how it gets weaker.
pub(crate) fn knows_falloff(s: &LightSettings) -> bool {
    matches!(s.falloff, Falloff::Old | Falloff::New)
}

/// Both falloffs as one: 1 / (c + l * d + q * d * d).
fn lamp(s: &LightSettings, p: &LightParams, r: &LightRecord) -> [f32; LAMP] {
    let [c, l, q] = match s.falloff {
        Falloff::Old => {
            let far = 10_000.0 * (1.0 - p.linearity) + 100.0 * p.linearity;
            [0.0, p.linearity / far, (1.0 - p.linearity) / far]
        }
        _ => falloff_curve(p.half * r.range, p.zero * r.range),
    };
    let [inner, outer] = if s.kind == LightKind::Spot { p.cone.map(|a| a.to_radians().cos()) } else { [-2.0; 2] };
    let ([x, y, z], [red, green, blue], [a, b, e]) = (r.position, r.color, if s.kind == LightKind::Spot { r.to } else { [0.0; 3] });
    [x, y, z, r.range, red, green, blue, c, l, q, a, b, e, inner, outer, r.range, 0.0, 0.0, 0.0]
}

/// One that fades with the square of the distance.
fn round_lamp(r: &OmniRecord) -> [f32; LAMP] {
    let [inner, outer] = if r.cone[1] < 180.0 { r.cone.map(|a| a.to_radians().cos()) } else { [-2.0; 2] };
    let ([x, y, z], [red, green, blue], [a, b, e]) = (r.position, r.color, r.direction);
    [x, y, z, r.range, red, green, blue, 0.0, 0.0, 1.0, a, b, e, inner, outer, r.fade, 0.0, 0.0, 0.0]
}

/// One along a line, as bright as a round one with the same colour when seen from afar.
fn long_lamp(r: &BeamRecord) -> [f32; LAMP] {
    let [ahead, along, _] = math::to_axes(r.rotation);
    let mut round = OmniRecord::default();
    (round.position, round.range, round.color) = (r.center, r.range, r.color);
    (round.direction, round.fade, round.cone) = (ahead, r.fade, r.cone);
    let mut out = round_lamp(&round);
    out[16..].copy_from_slice(&along.map(|v| v * r.half_length));
    out
}

/// The numbers and vectors of a cable by the names its material reads them by.
fn given(c: &Cable, b: &CableBatch) -> Vec<(u32, [f32; 4])> {
    let floats = c.floats.iter().zip(&b.floats).map(|(n, v)| (*n, [*v; 4]));
    floats.chain(c.vectors.iter().zip(&b.vectors).map(|(n, [x, y, z])| (*n, [*x, *y, *z, 0.0]))).collect()
}

fn cable_params(b: &CableBatch) -> [f32; 4] {
    let ([round, along], [u, v]) = (b.params.repeats, b.params.color_offset);
    [round, along, u, v]
}

fn drop_broken_cables(b: &mut CableBatch, values: &[f32]) -> usize {
    let whole = values.iter().chain(&cable_params(b)).all(|v| v.is_finite());
    let all = b.records.len();
    b.records.retain(|r| whole && is_placed(r));
    all - b.records.len()
}

fn is_placed(r: &StripRecord) -> bool {
    let places = r.points.iter().flat_map(|p| p.position.into_iter().chain([p.radius]));
    places.chain(r.normals.into_iter().flatten()).chain(r.v).chain([r.roll, r.yaw, r.pitch]).all(f32::is_finite)
}

fn is_whole(params: &SpriteParams, textures: &[TextureParams]) -> bool {
    self::params(params).into_iter().chain(textures.iter().flat_map(texture_values)).all(f32::is_finite)
}

fn drop_broken_strips(b: &mut StripBatch) -> usize {
    let whole = is_whole(&b.params, &b.textures) && b.v.iter().all(|v| v.is_finite());
    let all = b.records.len();
    b.records.retain(|r| whole && is_placed(r));
    all - b.records.len()
}

/// Leaves out what holds a value that is no number, and says how many: the game's own rules can give one, such as the
/// direction of a vector without length. A record's colour is in bytes, so `color` gives the one it was made of.
fn drop_broken(b: &mut SpriteBatch, color: impl Fn(usize) -> [f32; 3]) -> usize {
    let whole = is_whole(&b.params, &b.textures);
    let all = b.records.len();
    let mut i = 0;
    b.records.retain(|r| {
        i += 1;
        whole && color(i - 1).into_iter().chain(r.position).chain(r.normal).chain([r.radius, r.roll, r.yaw]).all(f32::is_finite)
    });
    all - b.records.len()
}

impl Drawn {
    pub fn new(props: Props) -> Drawn {
        Drawn { props, ..Drawn::default() }
    }

    /// Appends every batch, its renderer's number `first` higher, and returns how many.
    pub fn write(&self, first: usize, out: &mut Vec<u8>) -> usize {
        for b in &self.list.sprites {
            write_head(out, [0, first + b.renderer, b.textures.len(), b.records.len()], &b.params, &[], &b.textures);
            b.write(out);
        }
        for b in &self.list.strips {
            write_head(out, [1, first + b.renderer, b.textures.len(), b.records.len()], &b.params, &[b.particles as f32, b.v[0], b.v[1]], &b.textures);
            b.write(out);
        }
        for (renderer, Shown { items, bones, .. }) in &self.pieces {
            [2, first + renderer, bones.len(), items.len()].into_iter().for_each(|v| put_u32(out, v as u32));
            put_f32s(out, bones.as_flattened());
            for i in items {
                [i.model, i.piece, i.surface, usize::from(i.in_turn), i.bones.map_or(0, |b| b + 1)].into_iter().for_each(|v| put_u32(out, v as u32));
                put_f32s(out, &i.matrix);
                put_f32s(out, &i.tint);
                put_f32s(out, &i.around);
                put_f32s(out, &i.values);
            }
        }
        for (b, values) in self.list.cables.iter().zip(&self.values) {
            [3, first + b.renderer, 0, b.records.len()].into_iter().for_each(|v| put_u32(out, v as u32));
            put_f32s(out, &cable_params(b));
            put_f32s(out, values);
            b.records.iter().for_each(|r| r.write(out));
        }
        for (renderer, lamps) in &self.lamps {
            [4, first + renderer, 0, lamps.len()].into_iter().for_each(|v| put_u32(out, v as u32));
            lamps.iter().for_each(|l| put_f32s(out, l));
        }
        for (renderer, marks) in &self.marks {
            [5, first + renderer, 0, marks.len()].into_iter().for_each(|v| put_u32(out, v as u32));
            for m in marks {
                put_u32(out, m.decal as u32);
                put_f32s(out, &m.values);
            }
        }
        self.list.sprites.len() + self.list.strips.len() + self.pieces.len() + self.list.cables.len() + self.lamps.len() + self.marks.len()
    }

    /// Calls `each` with the distance of everything drawn from the centre to its far edge, its radius, its opacity, and what
    /// happens to it near the camera.
    pub fn measure(&self, mut each: impl FnMut(f32, f32, f32, Near)) {
        let near = |p: &SpriteParams| Near { start: p.start_fade_size, end: p.end_fade_size, bias: p.depth_bias };
        for b in &self.list.sprites {
            let pull = self.props.pulls.get(&b.renderer).copied().unwrap_or(0.0);
            for r in b.records.iter().filter(|r| r.color[3] > 0 && (r.radius > 0.0 || b.params.min_size > 0.0)) {
                let [x, y, z] = r.position;
                each(
                    (x * x + y * y + z * z).sqrt() + r.radius,
                    r.radius,
                    f32::from(r.color[3]) / 255.0,
                    Near { bias: b.params.depth_bias + pull, ..near(&b.params) },
                );
            }
        }
        for i in self.pieces.iter().flat_map(|(_, s)| &s.items).filter(|i| i.tint[3] > 0.0) {
            let [x, y, z, reach] = i.around;
            each((x * x + y * y + z * z).sqrt() + reach, reach, i.tint[3], Near::default());
        }
        for [x, y, z, reach, ..] in self.marks.iter().flat_map(|(_, m)| m).map(|m| m.values) {
            // Off the floor it is not seen.
            if z.abs() < reach {
                each((x * x + y * y).sqrt() + reach / 2.0_f32.sqrt(), reach / 2.0, 1.0, Near::default());
            }
        }
        let fades =
            |b: &StripBatch| if self.props.fading.contains(&b.renderer) { near(&b.params) } else { Near { bias: b.params.depth_bias, ..Near::default() } };
        let strips = self.list.strips.iter().map(|b| (&b.records, fades(b)));
        for (records, near) in strips.chain(self.list.cables.iter().map(|b| (&b.records, Near::default()))) {
            for r in records {
                for (p, color) in r.points[1..3].iter().zip(r.colors).filter(|(p, c)| c[3] > 0 && p.radius > 0.0) {
                    let [x, y, z] = p.position;
                    each((x * x + y * y + z * z).sqrt() + p.radius, p.radius, f32::from(color[3]) / 255.0, near);
                }
            }
        }
    }

    #[cfg(test)]
    pub fn sequences(&self) -> Vec<f32> {
        self.list.sprites.iter().flat_map(|b| b.records.iter().map(|r| r.sequence)).collect()
    }

    /// How many records were left out for a value that is no number.
    pub fn broken(&self) -> usize {
        self.broken
    }
}

fn write_head(out: &mut Vec<u8>, head: [usize; 4], p: &SpriteParams, strip: &[f32], textures: &[TextureParams]) {
    head.into_iter().for_each(|v| put_u32(out, v as u32));
    put_f32s(out, &params(p));
    put_f32s(out, strip);
    textures.iter().for_each(|t| put_f32s(out, &texture_values(t)));
}

fn texture_values(t: &TextureParams) -> [f32; TEXTURE_PARAMS] {
    [t.blend, t.scale[0], t.scale[1], t.offset[0], t.offset[1], t.rotation, t.zoom, t.distortion]
}

fn params(p: &SpriteParams) -> [f32; PARAMS] {
    [
        p.self_illum,
        p.diffuse,
        p.overbright,
        p.add_self,
        p.desaturation,
        p.min_size,
        p.max_size,
        p.start_fade_size,
        p.end_fade_size,
        p.center_offset[0],
        p.center_offset[1],
        p.depth_bias,
        p.feather_min,
        p.feather_max,
        p.feather_filter,
        p.alpha_to_zero,
        p.alpha_to_one,
        p.alpha_softness,
        p.hsv_shift[0],
        p.hsv_shift[1],
        p.hsv_shift[2],
        p.refract_amount,
    ]
}

#[cfg(test)]
mod tests {
    use s2_particle_sim::draw::{SpriteRecord, StripPoint};

    use super::*;
    use crate::figure::Item;
    use crate::packet::{Frames, Head};

    #[test]
    fn another_library_of_the_same_size_is_not_the_traced_one() {
        assert!(!is_traced(&vec![0; TRACED.0]) && !is_traced(b"MZ"));
    }

    #[test]
    fn what_holds_no_number_is_left_out() {
        let batch = |change: fn(&mut SpriteBatch)| {
            let mut b = SpriteBatch::default();
            (b.textures, b.records) = (vec![TextureParams::default()], vec![SpriteRecord::default(); 3]);
            change(&mut b);
            let gone = drop_broken(&mut b, |i| [if i == 2 { f32::NAN } else { 1.0 }, 0.0, 0.0]);
            (gone, b.records.len())
        };
        assert_eq!(batch(|_| ()), (1, 2), "a colour");
        assert_eq!(batch(|b| b.records[0].yaw = f32::NAN), (2, 1));
        assert_eq!(batch(|b| b.records[1].radius = f32::INFINITY), (2, 1));
        assert_eq!(batch(|b| b.params.overbright = f32::NAN), (3, 0), "all share it");
        assert_eq!(batch(|b| b.textures[0].offset[1] = f32::NAN), (3, 0));
    }

    #[test]
    fn points_stand_on_the_models_it_draws() {
        use crate::testutil::{arr, burst, class, effect, int, num, obj, res, s, yes, GLOW};
        let mut m = burst(2, GLOW);
        let put = |first: i64, more: Vec<_>| {
            let all = [("m_nFirstControlPoint", int(first)), ("m_nNumControlPoints", int(2))].into_iter().chain(more);
            class("C_OP_SetControlPointsToModelParticles", all.collect())
        };
        let on = |name| vec![("m_bAttachment", yes()), ("m_AttachmentName", s(name))];
        m.iter_mut().filter(|m| m.0 == "m_Operators").for_each(|m| m.1 = arr(vec![put(5, on("Hand")), put(8, vec![]), put(11, on("tail"))]));
        let radius = class("C_INIT_InitFloat", vec![("m_nOutputField", int(3)), ("m_InputValue", num(2.0))]);
        m.iter_mut().filter(|m| m.0 == "m_Initializers").for_each(|m| m.1 = arr(vec![radius.clone()]));
        m.retain(|(k, _)| *k != "m_Renderers");
        m.push(("m_Renderers", arr(vec![class("C_OP_RenderModels", vec![("m_ModelList", arr(vec![obj(vec![("m_model", res("a.vmdl"))])]))])])));
        let file = Box::new(ParticleFile::read(&effect(m)).unwrap());
        let source = Source::One { program: Program::build(&file).unwrap(), file, sizes: Sizes::default() };
        let scene = Scene::new(Arc::new(crate::testutil::Memory::default()));
        let begin = |source: &Source| Play::new(source, &Tables::stand_in(), Cast::Game(1), &scene).unwrap();
        let hero = crate::body::made("head", [10.0, 0.0, 70.0], 5.0);
        let troupe = crate::figure::made(&hero, [0.0, 0.0, 30.0]);
        assert!(troupe.can_all_be_followed(false) && !troupe.can_all_be_followed(true), "no hero is chosen");
        let props = Props { troupes: BTreeMap::from([(0, troupe)]), ..Props::default() };
        let mut drawn = [Drawn::new(props)];
        let mut play = begin(&source);
        play.step(0.1, &drawn);
        play.draw(&mut drawn);
        // The renderer turns and scales the model; its middle is on the particle.
        let hand = drawn[0].list.models[0].records[0].transform.map(|[a, b, c, d]| a * 10.0 + b * 0.0 + c * (70.0 - 30.0) + d);
        let at = |p| play.0.points().get(p).position;
        let near = |p: usize| (0..3).all(|k| (at(p)[k] - hand[k]).abs() < 1e-3);
        assert!(near(5) && near(6) && at(7) == [0.0; 3] && hand != [0.0; 3], "one point for each particle: {:?} {hand:?}", at(5));
        assert_eq!((at(8), at(11)), ([0.0; 3], [0.0; 3]), "it stays with its particle, or where it was");
        assert!(!play.0.remarks().contains(&engine::Reason::DrawnModel));
        let mut off = begin(&source.without(&[(0, List::Operators, 0)]).unwrap());
        off.step(0.1, &drawn);
        assert_eq!(off.0.points().get(5).position, [0.0; 3], "it is turned off");
    }

    #[test]
    fn what_a_system_below_meets_is_told_too() {
        use crate::testutil::{arr, burst, class, effect, obj, res, GLOW};
        let mut kid = burst(1, GLOW);
        kid.iter_mut().filter(|m| m.0 == "m_Initializers").for_each(|m| m.1 = arr(vec![class("C_INIT_SequenceLifeTime", vec![])]));
        let mut parent = burst(1, GLOW);
        parent.push(("m_Children", arr(vec![obj(vec![("m_ChildRef", res("particles/kid.vpcf"))])])));
        let read = |path: &str| ParticleFile::read(&effect(if path.contains("kid") { kid.clone() } else { parent.clone() })).ok();
        let source = Source::All(Whole::load("particles/a.vpcf_c", read, |_| None).unwrap(), Sizes::default());
        let played = |files: crate::testutil::Memory| {
            let mut play = Play::new(&source, &Tables::stand_in(), Cast::Game(1), &Scene::new(Arc::new(files))).unwrap();
            play.step(0.1, &[]);
            play
        };
        let glow = [(format!("{GLOW}_c"), crate::testutil::texture())];
        assert!(played(crate::testutil::Memory(glow.into())).remarks().is_empty(), "read, and without a sheet");
        let play = played(crate::testutil::Memory::default());
        assert!(play.0.remarks().is_empty(), "the one above knows nothing of it");
        assert!(matches!(&play.remarks()[..], [r] if r.contains("could not be read")), "{:?}", play.remarks());
    }

    #[test]
    fn a_light_flickers_by_the_style_it_names() {
        use crate::testutil::{arr, burst, class, effect, num, obj, s, vdata, Memory, GLOW};
        let of = |fields| {
            let mut m = burst(1, GLOW);
            m.retain(|(k, _)| *k != "m_Renderers");
            m.push(("m_Renderers", arr(vec![class("C_OP_RenderOmni2Light", fields)])));
            let file = Box::new(ParticleFile::read(&effect(m)).unwrap());
            Source::One { program: Program::build(&file).unwrap(), file, sizes: Sizes::default() }
        };
        let key = |x, y| obj(vec![("x", num(x)), ("y", num(y))]);
        let line = || obj(vec![("m_nIncomingTangent", s("CURVE_TANGENT_LINEAR")), ("m_nOutgoingTangent", s("CURVE_TANGENT_LINEAR"))]);
        let dimmer = obj(vec![
            ("m_spline", arr(vec![key(0.0, 0.0), key(1.0, 1.0)])),
            ("m_tangents", arr(vec![line(), line()])),
            ("m_vDomainMins", arr(vec![num(0.0), num(0.0)])),
            ("m_vDomainMaxs", arr(vec![num(1.0), num(1.0)])),
        ]);
        let styles = vdata(vec![("generic_data_type", s("light_styles")), ("ramp", obj(vec![("dimmer", dimmer)])), ("events", obj(vec![]))]);
        let there = Memory([("scripts/light_styles.vdata_c".to_owned(), styles)].into());
        let shine = |fields, files: Memory| {
            let mut play = Play::new(&of(fields), &Tables::stand_in(), Cast::Game(1), &Scene::new(Arc::new(files))).unwrap();
            play.step(0.1, &[]);
            let mut drawn = [Drawn::new(Props::default())];
            play.draw(&mut drawn);
            (drawn[0].list.omni[0].records[0].color[0], play.remarks())
        };
        let named = |name| vec![("m_strLightStyle", s(name)), ("m_flLightStyleTime", num(2.25))];
        let (even, _) = shine(vec![], Memory::default());
        assert_eq!(shine(named("ramp"), there), (even * 0.25, vec![]));
        let (lost, said) = shine(named("ramp"), Memory::default());
        assert!(lost == even && matches!(&said[..], [r] if r.contains("shines evenly")), "{said:?}");
    }

    #[test]
    fn a_strip_without_numbers_is_left_out() {
        let batch = |change: fn(&mut StripBatch)| {
            let mut b = StripBatch::default();
            b.records = vec![StripRecord::default(); 3];
            change(&mut b);
            (drop_broken_strips(&mut b), b.records.len())
        };
        assert_eq!(batch(|_| ()), (0, 3));
        assert_eq!(batch(|b| b.records[1].points[3].radius = f32::NAN), (1, 2));
        assert_eq!(batch(|b| b.records[0].normals[1][2] = f32::NAN), (1, 2));
        assert_eq!(batch(|b| b.v[1] = f32::INFINITY), (3, 0), "all share it");
    }

    #[test]
    fn trails_are_always_sorted_and_ropes_never() {
        let of = |texture| {
            let mut s = StripSettings::default();
            (s.texture, s.sort) = (texture, Sort::CreationTime);
            Drawer::of_strip(0, s)
        };
        assert!(!of(StripTexture::Along).is_sorted() && of(StripTexture::HeadToTail).is_sorted());
    }

    #[test]
    fn a_light_has_its_colour_at_a_hundred_inches() {
        let mut r = LightRecord::default();
        (r.range, r.color) = (500.0, [1.0; 3]);
        for linearity in [0.0, 0.25, 1.0] {
            let s = LightSettings::default();
            let mut p = LightParams::default();
            p.linearity = linearity;
            let [c, l, q, _, _, _, inner] = lamp(&s, &p, &r)[7..14] else { panic!() };
            assert!((1.0 / (c + 100.0 * l + 10_000.0 * q) - 1.0).abs() < 1e-5 && inner < -1.0);
        }
    }

    /// The page's test reads the same file. `DL_EFFECT_WRITE=1` writes it anew.
    #[test]
    fn the_layout_is_the_one_the_page_reads() {
        let mut params = SpriteParams::default();
        params.self_illum = 1.0;
        params.diffuse = 2.0;
        params.overbright = 3.0;
        params.add_self = 4.0;
        params.desaturation = 5.0;
        params.min_size = 6.0;
        params.max_size = 7.0;
        params.start_fade_size = 8.0;
        params.end_fade_size = 9.0;
        params.center_offset = [10.0, 11.0];
        params.depth_bias = 12.0;
        params.feather_min = 13.0;
        params.feather_max = 14.0;
        params.feather_filter = 15.0;
        params.alpha_to_zero = 16.0;
        params.alpha_to_one = 17.0;
        params.alpha_softness = 18.0;
        params.hsv_shift = [19.0, 20.0, 21.0];
        params.refract_amount = 22.0;
        let mut texture = TextureParams::default();
        (texture.blend, texture.scale, texture.offset) = (1.0, [2.0, 3.0], [4.0, 5.0]);
        (texture.rotation, texture.zoom, texture.distortion) = (6.0, 7.0, 8.0);
        let record = |i: u8| {
            let mut r = SpriteRecord::default();
            (r.random, r.age, r.sequence, r.color) = (0.5, 0.25, 2.0, [i, 20, 30, 255]);
            (r.position, r.roll, r.radius, r.normal) = ([f32::from(i), 100.0, -200.0], 1.5, 12.0, [0.0, 0.0, 1.0]);
            r
        };
        let mut batch = SpriteBatch::default();
        (batch.renderer, batch.params, batch.lit) = (3, params, true);
        (batch.textures, batch.records) = (vec![texture], vec![record(1), record(2)]);
        let piece = |at: [f32; 4]| {
            let mut r = StripRecord::default();
            r.points = at.map(|n| {
                let mut p = StripPoint::default();
                (p.position, p.radius) = ([n, n + 1.0, n + 2.0], n + 3.0);
                p
            });
            r
        };
        let mut strip = StripBatch::default();
        (strip.renderer, strip.params, strip.particles, strip.v) = (1, params, 9, [0.25, 2.0]);
        strip.textures = vec![texture];
        strip.records = vec![piece([10.0, 20.0, 30.0, 40.0])];
        strip.records[0].colors = [[1, 2, 3, 4], [5, 6, 7, 8]];
        let mut cable = CableBatch::default();
        cable.renderer = 5;
        (cable.params.repeats, cable.params.color_offset) = ([2.0, 0.5], [0.25, 0.75]);
        cable.records = vec![piece([1.0, 2.0, 3.0, 4.0])];
        let values = std::array::from_fn(|i| i as f32);
        let matrix = std::array::from_fn(|i| 100.0 + i as f32);
        let lamp = std::array::from_fn(|i| 200.0 + i as f32);
        let mark = Mark { decal: 4, values: std::array::from_fn(|i| 300.0 + i as f32) };
        let item = Item {
            model: 1,
            piece: 2,
            surface: 3,
            matrix,
            in_turn: true,
            bones: Some(1),
            tint: [0.25, 0.5, 0.75, 1.0],
            around: [50.0, 60.0, 70.0, 8.0],
            values,
        };
        let bones = vec![[0.5; 8], std::array::from_fn(|i| 400.0 + i as f32)];
        let mut list = DrawList::default();
        (list.sprites, list.strips, list.cables) = (vec![batch], vec![strip], vec![cable]);
        let drawn = Drawn {
            list,
            pieces: vec![(4, Shown { items: vec![item], bones, broken: 0 })],
            values: vec![values],
            lamps: vec![(6, vec![lamp])],
            marks: vec![(7, vec![mark])],
            ..Drawn::default()
        };
        let mut f = Frames::new(7);
        f.add(&Head { tick: 0, seconds: 0.0, alive: &[0], ended: false, broken: 0, sort: [0.0; 4] }, |_| 0);
        f.add(&Head { tick: 1, seconds: 0.5, alive: &[1, 2], ended: true, broken: 5, sort: [1.0, 2.0, 3.0, -4.0] }, |o| drawn.write(4, o));
        let bytes = f.finish(false);
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/packet-v13.bin");
        if std::env::var_os("DL_EFFECT_WRITE").is_some() {
            std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures")).unwrap();
            std::fs::write(path, &bytes).unwrap();
        }
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn a_beam_shines_from_a_line_across_the_way_it_faces() {
        let mut r = BeamRecord::default();
        (r.center, r.half_length, r.range, r.fade, r.cone) = ([1.0, 2.0, 3.0], 20.0, 50.0, 45.0, [180.0; 2]);
        let l = long_lamp(&r);
        assert_eq!((&l[..4], &l[7..13], &l[14..]), (&[1.0, 2.0, 3.0, 50.0][..], &[0.0, 0.0, 1.0, 1.0, 0.0, 0.0][..], &[-2.0, 45.0, 0.0, 20.0, 0.0][..]));
        // A quarter turn about the vertical.
        r.rotation = math::from_angles([0.0, 90.0, 0.0]);
        let l = long_lamp(&r);
        assert!((l[11] - 1.0).abs() < 1e-5 && (l[16] + 20.0).abs() < 1e-4 && l[17].abs() < 1e-4, "{l:?}");
        assert_eq!(round_lamp(&OmniRecord::default())[16..], [0.0; 3]);
    }

    #[test]
    fn a_round_light_carries_its_fade() {
        let mut r = OmniRecord::default();
        (r.range, r.fade, r.cone) = (10.0, 4.0, [180.0; 2]);
        let l = round_lamp(&r);
        assert_eq!((l[3], &l[7..10], l[14], l[15]), (10.0, &[0.0, 0.0, 1.0][..], -2.0, 4.0));
        r.cone = [0.0, 90.0];
        let spot = round_lamp(&r);
        assert!(spot[13] == 1.0 && spot[14].abs() < 1e-6);
    }
}
