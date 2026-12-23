//! The simulation crate behind the few calls the rest needs; nothing else names it.

use std::collections::BTreeMap;
use std::sync::Arc;

use s2_kv3::Seg;
use s2_particle::typed::Value;
use s2_particle::{Entry, Function, List, ParticleFile};
use s2_particle_sim as engine;
use s2_particle_sim::draw::{BlendMode, DrawList, Feathering, Orientation, RendererSettings, Sort, SpriteBatch, SpriteSettings, TextureParams};

use crate::compiled;
use crate::info::{Part, PartList, PartState, Runs, TableState};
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

/// A file ready to run.
#[derive(Clone)]
pub(crate) struct Program(Arc<engine::Program>);

/// A renderer that draws, with what the page needs of its settings.
pub(crate) struct Drawer {
    pub index: usize,
    pub settings: SpriteSettings,
}

/// The texels of a gradient that stands for a texture: one row, as stored in a texture.
pub(crate) type Row = Box<[[u8; 4]; 64]>;

/// `file` with the switch of some functions, by list and position, turned off.
fn switched_off(file: &ParticleFile, off: &[(List, usize)]) -> Result<ParticleFile, String> {
    let mut file = file.clone();
    file.upgrade().map_err(|e| e.to_string())?;
    for (list, index) in off {
        let mut f = file.function_mut(*list, *index).map_err(|e| e.to_string())?;
        f.set("m_bDisableOperator", &Value::Bool(true)).map_err(|e| e.to_string())?;
    }
    Ok(file)
}

/// Functions to play without, by the path of their file.
pub(crate) type OffByFile = BTreeMap<String, Vec<(List, usize)>>;

/// An effect with everything it starts, ready to run.
#[derive(Clone)]
pub(crate) struct Whole {
    path: String,
    effect: Arc<engine::Effect>,
    /// Every file that was asked for, by path.
    files: Arc<BTreeMap<String, ParticleFile>>,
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
    pub fn load(path: &str, mut read: impl FnMut(&str) -> Option<ParticleFile>) -> Result<Whole, String> {
        let mut files = BTreeMap::new();
        let load = |name: &str| {
            let path = compiled(name);
            let file = read(&path)?;
            files.insert(path, file.clone());
            Some(file)
        };
        let effect = engine::Effect::load(path, load, engine::EffectLimits::default()).map_err(|e| format!("{path} cannot be run: {e}"))?;
        Ok(Whole { path: path.to_owned(), effect: Arc::new(effect), files: Arc::new(files) })
    }

    pub fn file(&self, path: &str) -> Option<&ParticleFile> {
        self.files.get(path)
    }

    pub fn systems(&self) -> Vec<Below> {
        let below = |(i, s): (usize, &engine::EffectSystem)| Below {
            path: compiled(&s.name),
            program: Program(Arc::clone(&s.program)),
            parent: s.parent,
            child: s.child,
            delay: s.delay,
            at_end: s.endcap_only,
            asks: self.effect.reasons(i).map(reason).collect(),
        };
        self.effect.systems().iter().enumerate().map(below).collect()
    }

    pub fn starts(&self) -> Vec<Start> {
        Start::all(self.effect.start(Some(CONFIGURATION)))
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
    One { path: String, file: Box<ParticleFile>, program: Program },
    All(Whole),
}

impl Source {
    /// The same without some functions. The files that hold them are not changed.
    pub fn without(&self, off: &OffByFile) -> Result<Source, String> {
        if off.is_empty() {
            return Ok(self.clone());
        }
        match self {
            Source::One { path, file, .. } => {
                let program = Program::build(&switched_off(file, off.get(path).map_or(&[], Vec::as_slice))?)?;
                Ok(Source::One { path: path.clone(), file: file.clone(), program })
            }
            Source::All(whole) => {
                let mut files = BTreeMap::clone(&whole.files);
                for (path, off) in off {
                    let file = files.get_mut(path).ok_or("The effect has no such system.")?;
                    *file = switched_off(file, off)?;
                }
                Whole::load(&whole.path, |path| files.get(path).cloned()).map(Source::All)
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
        engine::Program::build(file).map(|p| Program(Arc::new(p))).map_err(|e| e.to_string())
    }

    pub fn report(&self) -> &engine::SystemReport {
        self.0.report()
    }

    pub fn max_particles(&self) -> usize {
        self.0.definition().max_particles
    }

    pub fn starts(&self) -> Vec<Start> {
        Start::all(self.0.start(Some(CONFIGURATION)))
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
        let children = |r: &&engine::Reason| matches!(r, engine::Reason::Field { field } if field == "m_Children");
        self.0.report().system.iter().filter(|r| !children(r)).map(reason).collect()
    }

    pub fn drawers(&self) -> Vec<Drawer> {
        let drawer = |(index, settings)| match settings {
            RendererSettings::Sprite(settings) => Some(Drawer { index, settings }),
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

impl Drawer {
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
        self.settings.sort == Sort::Nearest
    }

    pub fn is_feathered(&self) -> bool {
        self.settings.feathering != Feathering::Off
    }
}

/// The set of control points that the game takes when an ability names none.
const CONFIGURATION: &str = "game";

/// A control point at the begin. There is no hero here: what is attached to one stands as if it were at the origin.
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
}

impl Start {
    pub fn new(point: usize, at: [f32; 3]) -> Start {
        Start { point, place: engine::ControlPoint::at(at), filed: false, attach: None, follows: false }
    }

    /// Those that are somewhere, by what the file or the game's habit says.
    fn all(start: engine::Start) -> Vec<Start> {
        let known = start.points.into_iter().filter(|p| p.origin != engine::Origin::Unknown);
        let one = |p: engine::StartPoint| Start {
            point: p.point,
            place: p.at(&engine::ControlPoint::default()),
            filed: p.origin == engine::Origin::File,
            attach: attached(&p),
            follows: p.follows && p.anchor != engine::Anchor::Scene,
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
            Source::One { program, .. } => engine::Sim::new(program.0.clone(), tables.tables.clone(), options),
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

    /// Tells it to end, as abilities do; what it started hears of it as in the game.
    pub fn stop(&mut self) {
        self.0.stop_now(engine::Stop { wake_on_stop: true, play_endcap: true, ..engine::Stop::default() });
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
}

/// Leaves out what holds a value that is no number, and says how many: the game's own rules can give one, such as the
/// direction of a vector without length. A record's colour is in bytes, so `color` gives the one it was made of.
fn drop_broken(b: &mut SpriteBatch, color: impl Fn(usize) -> [f32; 3]) -> usize {
    let whole = params(b).into_iter().chain(b.textures.iter().flat_map(texture_values)).all(f32::is_finite);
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
        self.list.sprites.iter().for_each(|b| write_batch(b, first, out));
        self.list.sprites.len()
    }

    /// Calls `each` with every sprite's distance from the centre to its far edge, its radius, its opacity, and its batch's
    /// start fade size.
    pub fn measure(&self, mut each: impl FnMut(f32, f32, f32, f32)) {
        for b in &self.list.sprites {
            for r in b.records.iter().filter(|r| r.color[3] > 0 && (r.radius > 0.0 || b.params.min_size > 0.0)) {
                let [x, y, z] = r.position;
                each((x * x + y * y + z * z).sqrt() + r.radius, r.radius, f32::from(r.color[3]) / 255.0, b.params.start_fade_size);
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

fn write_batch(b: &SpriteBatch, first: usize, out: &mut Vec<u8>) {
    [first + b.renderer, b.textures.len(), b.records.len()].into_iter().for_each(|v| put_u32(out, v as u32));
    put_f32s(out, &params(b));
    b.textures.iter().for_each(|t| put_f32s(out, &texture_values(t)));
    b.write(out);
}

fn texture_values(t: &TextureParams) -> [f32; TEXTURE_PARAMS] {
    [t.blend, t.scale[0], t.scale[1], t.offset[0], t.offset[1], t.rotation, t.zoom, t.distortion]
}

fn params(b: &SpriteBatch) -> [f32; PARAMS] {
    let p = &b.params;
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
    ]
}

#[cfg(test)]
mod tests {
    use s2_particle_sim::draw::{SpriteParams, SpriteRecord};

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
        let drawn = Drawn { list: DrawList { sprites: vec![batch] }, ..Drawn::default() };
        let mut f = Frames::new(7);
        f.add(&Head { tick: 0, seconds: 0.0, alive: &[0], ended: false, broken: 0 }, |_| 0);
        f.add(&Head { tick: 1, seconds: 0.5, alive: &[1, 2], ended: true, broken: 5 }, |o| drawn.write(4, o));
        let bytes = f.finish();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/packet-v3.bin");
        if std::env::var_os("DL_EFFECT_WRITE").is_some() {
            std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures")).unwrap();
            std::fs::write(path, &bytes).unwrap();
        }
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
