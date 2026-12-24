//! The simulation crate behind the few calls the rest needs; nothing else names it.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;

use s2_kv3::Seg;
use s2_particle::snapshot::Snapshot;
use s2_particle::typed::Value;
use s2_particle::{Entry, Function, List, ParticleFile};
use s2_particle_sim as engine;
use s2_particle_sim::draw::{
    AlphaReference, BlendMode, DrawList, Feathering, Orientation, RendererSettings, Sort, SpriteBatch, SpriteParams, SpriteSettings, SpriteTexture, StripBatch,
    StripRecord, StripSettings, StripTexture, TextureParams,
};

use crate::body::Body;
use crate::compiled;
use crate::info::{Cut, Part, PartList, PartState, Runs, Strip, TableState};
use crate::packet::{put_f32s, put_u32, PARAMS, TEXTURE_PARAMS};
use crate::points;

/// The `particles.dll` the rules were worked out from: its length and hash.
const TRACED: (usize, &str) = (6_125_720, "6b5fc218b59281c028a17bdce96c0199e0cf1c97d6b5664804de428cc41f8302");

fn is_traced(dll: &[u8]) -> bool {
    dll.len() == TRACED.0 && blake3::hash(dll).to_hex().as_str() == TRACED.1
}

/// The engine's random numbers and noise.
#[derive(Clone)]
pub struct Tables {
    tables: Arc<engine::Tables>,
    state: TableState,
}

impl Tables {
    /// From the bytes of the installed game's `particles.dll`. The rules count as checked for the traced file alone: an
    /// update can change them and leave the numbers as they are.
    pub fn from_game(dll: &[u8]) -> Result<Tables, String> {
        let tables = engine::Tables::from_particles_dll(dll).map_err(|e| e.to_string())?;
        let known = [tables.random_source(), tables.noise_source()].iter().all(|s| *s == engine::Source::Verified);
        let checked = known && is_traced(dll);
        Ok(Tables { tables: Arc::new(tables), state: if checked { TableState::Verified } else { TableState::NewBuild } })
    }

    /// Other numbers with the same spread, for a creator who wants to play without the game's.
    pub fn stand_in() -> Tables {
        Tables { tables: Arc::new(engine::Tables::substitute()), state: TableState::Missing }
    }

    /// The same, taken for the game's in a test.
    #[cfg(test)]
    pub fn as_if_checked() -> Tables {
        Tables { state: TableState::Verified, ..Tables::stand_in() }
    }

    pub fn state(&self) -> TableState {
        self.state
    }
}

/// A file ready to run, with the snapshot it starts from.
#[derive(Clone)]
pub(crate) struct Program(Arc<engine::Program>, Option<Arc<Snapshot>>);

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
    One { file: Box<ParticleFile>, program: Program },
    All(Whole),
}

impl Source {
    /// The same without some functions. The files that hold them are not changed, and a file that plays twice loses them
    /// only in the systems named.
    pub fn without(&self, off: &[Off]) -> Result<Source, String> {
        if off.is_empty() {
            return Ok(self.clone());
        }
        match self {
            Source::One { file, program: Program(_, snapshot) } => {
                let own = off.iter().map(|(system, list, index)| (*system == 0).then_some((*list, *index)));
                let own: Vec<(List, usize)> = own.collect::<Option<_>>().ok_or("The effect has no such system.")?;
                let program = engine::Program::build_without(file, &own).map_err(|e| e.to_string())?;
                Ok(Source::One { file: file.clone(), program: Program(Arc::new(program), snapshot.clone()) })
            }
            Source::All(whole) => {
                let load = |name: &str| whole.files.get(&compiled(name)).cloned();
                let effect = engine::Effect::load_without(&whole.path, load, engine::EffectLimits::default(), off).map_err(|e| e.to_string())?;
                let effect = effect.with_snapshots(|name| whole.snapshots.get(name).cloned());
                Ok(Source::All(Whole { effect: Arc::new(effect), ..whole.clone() }))
            }
        }
    }

    pub fn max_particles(&self) -> usize {
        match self {
            Source::One { program, .. } => program.max_particles(),
            Source::All(whole) => whole.effect.systems().iter().map(|s| s.program.definition().max_particles).sum(),
        }
    }
}

impl Program {
    pub fn build(file: &ParticleFile) -> Result<Program, String> {
        engine::Program::build(file).map(|p| Program(Arc::new(p), None)).map_err(|e| e.to_string())
    }

    /// `load` gives the snapshot of a path.
    pub fn with_snapshot(mut self, load: impl FnOnce(&str) -> Option<Snapshot>) -> Program {
        self.1 = self.0.definition().snapshot.as_ref().and_then(|(name, _)| load(&compiled(name))).map(Arc::new);
        self
    }

    pub fn report(&self) -> &engine::SystemReport {
        self.0.report()
    }

    fn bind(&self, mut sim: engine::Sim) -> engine::Sim {
        if let (Some(snapshot), Some((_, point))) = (&self.1, &self.0.definition().snapshot) {
            sim.set_snapshot(*point, Some(Arc::clone(snapshot)));
        }
        sim
    }

    pub fn max_particles(&self) -> usize {
        self.0.definition().max_particles
    }

    pub fn starts(&self, configuration: Option<&str>, on: Option<&Body>) -> Vec<Start> {
        Start::all(self.0.start(Some(configuration.unwrap_or(CONFIGURATION))), on)
    }

    /// The seven lists of `file`, which it was built from, with how each function runs.
    pub fn lists(&self, file: &ParticleFile) -> Vec<PartList> {
        let functions = &self.0.report().functions;
        let part = |f: &engine::FunctionReport| {
            let (state, reasons) = match &f.state {
                engine::State::Implemented => (PartState::Exact, Vec::new()),
                engine::State::Approximate(r) if r.iter().all(is_open) => (PartState::Unsure, r.iter().map(reason).collect()),
                engine::State::Approximate(r) => (PartState::About, r.iter().map(reason).collect()),
                engine::State::Missing(r @ engine::Reason::Dropped) => (PartState::Off, vec![reason(r)]),
                engine::State::Missing(r) => (PartState::Missing, vec![reason(r)]),
            };
            let (state, reasons) = if f.disabled { (PartState::Off, vec!["it is turned off in the file".into()]) } else { (state, reasons) };
            let index = f.path.segs().iter().find_map(|s| if let Seg::Index(i) = s { Some(*i) } else { None }).unwrap_or(0);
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

/// It runs by a rule that nobody proved, rather than differently.
fn is_open(r: &engine::Reason) -> bool {
    matches!(r, engine::Reason::Unproven(_) | engine::Reason::UnprovenInput { .. } | engine::Reason::Unstored(_))
}

fn reason(r: &engine::Reason) -> String {
    match r {
        engine::Reason::Class => "the preview does not run this class yet".into(),
        engine::Reason::Dropped => "the game drops it when it loads the file".into(),
        r => r.to_string(),
    }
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

/// Which value of the particle multiplies a texture's strength, scale, offset u and v, rotation, zoom and bend; 0 is none.
pub(crate) fn factors(t: &SpriteTexture) -> [u8; 7] {
    let f = &t.factors;
    [f.blend, f.scale, f.offset[0], f.offset[1], f.rotation, f.zoom, f.distortion].map(|f| f.0)
}

impl Drawer {
    fn of_strip(index: usize, s: StripSettings) -> Drawer {
        let strip = Strip { limited: s.limits_size, clamp_v: s.clamp_v, along: s.texture == StripTexture::Along, steps: s.steps, step_scale: s.step_scale };
        let settings = SpriteSettings {
            blend: s.blend,
            orientation: s.orientation,
            sort: s.sort,
            textures: s.textures,
            gamma_correct_colors: s.gamma_correct_colors,
            animation: s.animation,
            animation_rate: s.animation_rate,
            animate_in_fps: s.animate_in_fps,
            blend_frames: s.blend_frames,
            start_fade_dot: s.start_fade_dot,
            end_fade_dot: s.end_fade_dot,
            feathering: s.feathering,
            disable_depth_test: s.disable_depth_test,
            alpha_reference: s.alpha_reference,
        };
        Drawer { index, settings, strip: Some(strip) }
    }

    pub fn cut(&self) -> Option<Cut> {
        let of = |a: AlphaReference| Cut { by: a.reference.0, window: a.window.0, opaque_texture: a.opaque_texture, opaque_particle: a.opaque_particle };
        self.settings.alpha_reference.map(of)
    }

    pub fn is_rope(&self) -> bool {
        self.strip.is_some_and(|s| s.along)
    }

    pub fn blend(&self) -> &'static str {
        match self.settings.blend {
            BlendMode::Alpha => "alpha",
            BlendMode::Add => "add",
            BlendMode::BlendAdd => "blend_add",
            BlendMode::HalfBlendAdd => "half_blend_add",
            BlendMode::NegHalfBlendAdd => "neg_half_blend_add",
            BlendMode::Mod2x => "mod2x",
            BlendMode::Lighten => "lighten",
        }
    }

    /// `m_nOrientationType`.
    pub fn orientation(&self) -> u8 {
        match self.settings.orientation {
            Orientation::ScreenAligned => 0,
            Orientation::ScreenZAligned => 1,
            Orientation::WorldZAligned => 2,
            Orientation::ParticleNormal => 3,
            Orientation::ScreenAlignToNormal => 4,
            Orientation::Full3Axis => 5,
        }
    }

    pub fn is_sorted(&self) -> bool {
        self.settings.sort == Sort::Nearest && !self.is_rope()
    }

    pub fn is_feathered(&self) -> bool {
        self.settings.feathering != Feathering::Off
    }
}

/// The set of control points that the game takes when an ability names none.
const CONFIGURATION: &str = "game";

/// A control point at the begin. Without a hero, what is attached to one stands as if it were at the origin.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Start {
    pub point: usize,
    place: engine::ControlPoint,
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
        Start { point, place: engine::ControlPoint::at(at), filed: false, attach: None, follows: false, on_hero: false, fixed: false }
    }

    /// Those that are somewhere, by what the file or the game's habit says.
    fn all(start: engine::Start, on: Option<&Body>) -> Vec<Start> {
        let known = start.points.into_iter().filter(|p| p.origin != engine::Origin::Unknown);
        let one = |p: engine::StartPoint| Start {
            point: p.point,
            place: p.at(&on.map(|b| b.anchor(&p.anchor)).unwrap_or_default()),
            filed: p.origin == engine::Origin::File,
            attach: attached(&p),
            follows: p.follows && p.anchor != engine::Anchor::Scene,
            on_hero: matches!(p.anchor, engine::Anchor::RootBone | engine::Anchor::Attachment(_)),
            fixed: matches!(p.anchor, engine::Anchor::Scene | engine::Anchor::Camera),
        };
        known.map(one).collect()
    }

    pub fn at(&self) -> [f32; 3] {
        self.place.position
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

/// One frame as the simulation gives it; its buffers are reused.
#[derive(Default)]
pub(crate) struct Drawn {
    list: DrawList,
    sheets: Sheets,
    broken: usize,
}

/// For renderers whose texture has a sheet: the row of each sequence number.
pub(crate) type Sheets = BTreeMap<usize, Vec<i32>>;

impl Play {
    pub fn new(source: &Source, tables: &Tables, cast: Cast) -> Result<Play, String> {
        let options = match cast {
            Cast::Game(n) => engine::Options::unseeded(n),
            Cast::Seeded(n) => engine::Options::seeded(n),
        };
        let sim = match source {
            Source::One { program, .. } => engine::Sim::new(program.0.clone(), tables.tables.clone(), options).map(|sim| program.bind(sim)),
            Source::All(whole) => whole.effect.play(tables.tables.clone(), options),
        };
        sim.map(Play).map_err(|e| e.to_string())
    }

    pub fn step(&mut self, dt: f32) {
        self.0.step(dt);
    }

    pub fn seconds(&self) -> f32 {
        self.0.time().target
    }

    /// Particles alive in each system.
    pub fn alive(&self) -> Vec<usize> {
        self.0.systems().into_iter().map(engine::Sim::count).collect()
    }

    pub fn is_finished(&self) -> bool {
        self.0.is_finished()
    }

    pub fn place(&mut self, p: &Start) {
        self.0.set_point(p.point, p.place);
    }

    /// Puts a hero at a control point; the point stays where it is.
    pub fn stand(&mut self, point: usize, hero: &Body) {
        self.0.set_model(point, Some(Arc::clone(&hero.shape)));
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
    let particles = sim.particles();
    for b in &mut out.list.sprites {
        let known = b.records.len() == particles.len();
        out.broken += drop_broken(b, |i| if known { particles.vector(engine::Attribute::TINT, i) } else { [0.0; 3] });
        if let Some(rows) = out.sheets.get(&b.renderer) {
            b.map_sequences(rows);
        }
    }
    for b in &mut out.list.strips {
        out.broken += drop_broken_strips(b);
        if let Some(rows) = out.sheets.get(&b.renderer) {
            b.map_sequences(rows);
        }
    }
}

fn is_whole(params: &SpriteParams, textures: &[TextureParams]) -> bool {
    self::params(params).into_iter().chain(textures.iter().flat_map(texture_values)).all(f32::is_finite)
}

fn drop_broken_strips(b: &mut StripBatch) -> usize {
    let whole = is_whole(&b.params, &b.textures) && b.v.iter().all(|v| v.is_finite());
    let place = |r: &StripRecord| r.points.iter().all(|p| p.position.into_iter().chain([p.radius]).all(f32::is_finite));
    let all = b.records.len();
    b.records.retain(|r| whole && place(r) && r.normals.into_iter().flatten().chain(r.v).chain([r.roll, r.yaw, r.pitch]).all(f32::is_finite));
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
    pub fn new(sheets: Sheets) -> Drawn {
        Drawn { list: DrawList::default(), sheets, broken: 0 }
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
        self.list.sprites.len() + self.list.strips.len()
    }

    /// Calls `each` with every sprite's and strip's distance from the centre to its far edge, its radius, its opacity, and its batch's
    /// start fade size.
    pub fn measure(&self, mut each: impl FnMut(f32, f32, f32, f32)) {
        for b in &self.list.sprites {
            for r in b.records.iter().filter(|r| r.color[3] > 0 && (r.radius > 0.0 || b.params.min_size > 0.0)) {
                let [x, y, z] = r.position;
                each((x * x + y * y + z * z).sqrt() + r.radius, r.radius, f32::from(r.color[3]) / 255.0, b.params.start_fade_size);
            }
        }
        for b in &self.list.strips {
            for r in &b.records {
                for (p, color) in r.points[1..3].iter().zip(r.colors).filter(|(p, c)| c[3] > 0 && p.radius > 0.0) {
                    let [x, y, z] = p.position;
                    // The renderer alone knows whether it fades near the camera.
                    each((x * x + y * y + z * z).sqrt() + p.radius, p.radius, f32::from(color[3]) / 255.0, 0.0);
                }
            }
        }
    }

    #[cfg(test)]
    pub fn sequences(&self) -> Vec<f32> {
        self.list.sprites.iter().flat_map(|b| b.records.iter().map(|r| r.sequence)).collect()
    }

    /// How many sprites were left out for a value that is no number.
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
    ]
}

#[cfg(test)]
mod tests {
    use s2_particle_sim::draw::{SpriteRecord, StripPoint};

    use super::*;
    use crate::packet::{Frames, Head};

    #[test]
    fn another_library_of_the_same_size_is_not_the_traced_one() {
        assert!(!is_traced(&vec![0; TRACED.0]) && !is_traced(b"MZ"));
    }

    #[test]
    fn what_holds_no_number_is_left_out() {
        let batch = |change: fn(&mut SpriteBatch)| {
            let mut b = SpriteBatch { textures: vec![TextureParams::default()], records: vec![SpriteRecord::default(); 3], ..SpriteBatch::default() };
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
    fn a_strip_without_numbers_is_left_out() {
        let batch = |change: fn(&mut StripBatch)| {
            let mut b = StripBatch { records: vec![StripRecord::default(); 3], ..StripBatch::default() };
            change(&mut b);
            (drop_broken_strips(&mut b), b.records.len())
        };
        assert_eq!(batch(|_| ()), (0, 3));
        assert_eq!(batch(|b| b.records[1].points[3].radius = f32::NAN), (1, 2));
        assert_eq!(batch(|b| b.records[0].normals[1][2] = f32::NAN), (1, 2));
        assert_eq!(batch(|b| b.v[1] = f32::INFINITY), (3, 0), "all share it");
    }

    #[test]
    fn a_rope_is_never_sorted() {
        let of = |texture| {
            Drawer::of_strip(
                0,
                StripSettings {
                    blend: BlendMode::Add,
                    orientation: Orientation::ScreenAligned,
                    sort: Sort::Nearest,
                    textures: Vec::new(),
                    gamma_correct_colors: true,
                    animation: s2_particle_sim::draw::Animation::FixedRate,
                    animation_rate: 1.0,
                    animate_in_fps: false,
                    blend_frames: false,
                    start_fade_dot: 1.0,
                    end_fade_dot: 2.0,
                    feathering: Feathering::Off,
                    disable_depth_test: false,
                    alpha_reference: None,
                    limits_size: true,
                    clamp_v: false,
                    texture,
                    steps: [1, 128],
                    step_scale: 1.0,
                },
            )
        };
        assert!(!of(StripTexture::Along).is_sorted() && of(StripTexture::HeadToTail).is_sorted());
    }

    /// The page's test reads the same file. `DL_EFFECT_WRITE=1` writes it anew.
    #[test]
    fn the_layout_is_the_one_the_page_reads() {
        let params = SpriteParams {
            self_illum: 1.0,
            diffuse: 2.0,
            overbright: 3.0,
            add_self: 4.0,
            desaturation: 5.0,
            min_size: 6.0,
            max_size: 7.0,
            start_fade_size: 8.0,
            end_fade_size: 9.0,
            center_offset: [10.0, 11.0],
            depth_bias: 12.0,
            feather_min: 13.0,
            feather_max: 14.0,
            feather_filter: 15.0,
            alpha_to_zero: 16.0,
            alpha_to_one: 17.0,
            alpha_softness: 18.0,
        };
        let texture = TextureParams { blend: 1.0, scale: [2.0, 3.0], offset: [4.0, 5.0], rotation: 6.0, zoom: 7.0, distortion: 8.0 };
        let record = |i: u8| SpriteRecord {
            random: 0.5,
            age: 0.25,
            sequence: 2.0,
            color: [i, 20, 30, 255],
            position: [f32::from(i), 100.0, -200.0],
            roll: 1.5,
            radius: 12.0,
            normal: [0.0, 0.0, 1.0],
            ..SpriteRecord::default()
        };
        let batch = SpriteBatch { renderer: 3, params, lit: true, textures: vec![texture], records: vec![record(1), record(2)] };
        let point = |n: f32| StripPoint { position: [n, n + 1.0, n + 2.0], radius: n + 3.0 };
        let strip = StripBatch {
            renderer: 1,
            params,
            particles: 9,
            v: [0.25, 2.0],
            textures: vec![texture],
            records: vec![StripRecord { colors: [[1, 2, 3, 4], [5, 6, 7, 8]], points: [10.0, 20.0, 30.0, 40.0].map(point), ..StripRecord::default() }],
            ..StripBatch::default()
        };
        let list = DrawList { sprites: vec![batch], strips: vec![strip], ..DrawList::default() };
        let drawn = Drawn { list, ..Drawn::default() };
        let mut f = Frames::new(7);
        f.add(&Head { tick: 0, seconds: 0.0, alive: &[0], ended: false, broken: 0 }, |_| 0);
        f.add(&Head { tick: 1, seconds: 0.5, alive: &[1, 2], ended: true, broken: 5 }, |o| drawn.write(4, o));
        let bytes = f.finish();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/packet-v4.bin");
        if std::env::var_os("DL_EFFECT_WRITE").is_some() {
            std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures")).unwrap();
            std::fs::write(path, &bytes).unwrap();
        }
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
