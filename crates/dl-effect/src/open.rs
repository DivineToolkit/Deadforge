//! Opening an effect: what it is made of, and what the preview can show of it.

use std::collections::BTreeMap;
use std::sync::Arc;

use s2_particle::snapshot::Snapshot;
use s2_particle::typed::{FloatSource, Value};
use s2_particle::{Entry, Format, List, ParticleFile};
use s2_particle_sim::draw::{CableSettings, Feathering, LightKind, ModelSettings};
use s2_particle_sim::model::ModelSequence;
use s2_particle_sim::SimError;

use crate::body::Body;
use crate::clips::Clips;
use crate::decal::{self, Marks};
use crate::driving::Use;
use crate::figure::{Dressed, Figure, Figures, Paints, Troupe};
use crate::info::{
    Blend, Child, Counts, Decal, Draws, EffectInfo, JointInfo, Lowered, Member, Motion, Origin, Outline, Part, PartList, PartState, PointUse, Probe, Refract,
    Relief, Renderer, SoftEdges, Surface, Table, TableState, Texture, TextureUse,
};
use crate::order::{Features, Flags, MEASURED_IN, SHADERS_BEFORE};
use crate::paint::{is_translucent, named, Paint};
use crate::session::{Session, Stand, System};
use crate::sim::{factors, fades_by_sight, knows_falloff, seeds, Cable, Drawer, Program, Props, Row, Size, Sizes, Source, Start, Tables, Whole, CONFIGURATION};
use crate::{compiled, figure, motion, points, scene, settings, texture, Files};

/// What the engine draws for an entry that names no texture.
const PLAIN_SPRITE: &str = "materials/particle/base_sprite.vtex";
const OUTLINE: &str = "its outline is read from the game's code and was not compared with the game";
const FIRST_SKIN: &str = "it always wears its first skin";
const SOLID_OUTLINE: &str = "its solid outline is read from the game's code and was not compared with the game, where it can be darker";
const OUTLINE_IN_TURN: &str = "its outline is left out while it is put in order with sprites, and whether the game keeps it is not proven";
const DETAILS: &str = "its texture of details is read from the game's shader and was not compared with the game";
const SHAKES: &str = "how its surface shakes is read from the game's shader and was not compared with the game";
/// The base and four layers.
const MAX_TEXTURES: usize = 5;

/// How and on whom an effect plays.
#[derive(Clone, Copy, Default)]
pub struct Role<'a> {
    /// The way the game plays it, if one is meant.
    pub by: Option<&'a Use>,
    /// Whoever stands at the points that take a hero.
    pub on: Option<&'a Body>,
}

impl Role<'_> {
    fn configuration(&self) -> Option<&str> {
        self.by.and_then(|u| u.configuration.as_deref())
    }

    /// The hero and the points it stands at. `points` are those whose hero the effect looks at.
    fn stand(&self, points: impl Iterator<Item = usize>, begins: &[Start]) -> Stand {
        let fixed = |p: &usize| begins.iter().any(|s| s.point == *p && s.fixed);
        Stand { points: points.filter(|p| !fixed(p)).collect(), hero: self.on.cloned() }
    }
}

const LEFT_BEHIND: &str = "It plays on a hero and leaves particles behind. Here the hero stays in one place; in the game they are drawn out behind the hero.";

/// Whether a hero makes a difference, and what is then not as in the game.
/// `left`: the points at which particles stay behind.
fn on_hero(stand: &Stand, begins: &[Start], points: &[PointUse], left: &[i64], asks: &mut Vec<String>) -> bool {
    let read = |s: &Start| s.point == 0 || points.iter().any(|p| p.point == s.point as i64);
    let looks = !stand.points.is_empty();
    let on = looks || begins.iter().any(|s| s.on_hero && read(s));
    let moves = |p: i64| stand.points.iter().any(|s| *s as i64 == p) || begins.iter().any(|s| s.follows && s.point as i64 == p);
    match &stand.hero {
        Some(_) if on && left.iter().any(|p| moves(*p)) => asks.push(LEFT_BEHIND.into()),
        Some(h) if on && h.shown().is_some() => asks.push(format!(
            "It plays on a hero. Here the hero is in the pose the author of the effect looked at it in ({}); in the game the hero also runs, turns and casts.",
            h.shown().unwrap_or_default()
        )),
        Some(h) if on && h.idles() => asks.push("It plays on a hero. Here the hero stands idle; in the game the hero also runs, turns and casts.".into()),
        Some(_) if on => asks.push("It plays on a hero, who moves in the game. Here the hero stands still, as the model was built.".into()),
        None if looks => asks.push("It plays on a hero, and none is chosen.".into()),
        _ => {}
    }
    on
}

/// An opened effect; [`Effect::play`] runs it.
pub struct Effect {
    pub info: EffectInfo,
    source: Option<(Source, System)>,
    begins: Vec<Start>,
    stand: Stand,
    tables: Option<Tables>,
    files: Arc<dyn Files>,
    goods: Goods,
}

/// What a system is made of, and what the page draws it with.
struct Opened {
    system: System,
    lists: Vec<PartList>,
    renderers: Vec<Renderer>,
}

fn read(path: &str, files: &dyn Files) -> Result<ParticleFile, String> {
    ParticleFile::read(&files.read(path)?).map_err(|e| format!("{path} cannot be read: {e}"))
}

/// Why the effect does not run.
pub(crate) fn unrun(path: &str, e: SimError) -> String {
    match e {
        SimError::File(s2_particle::Error::Unconvertible(Format::Unknown(_))) => {
            format!("{path} was made by a newer version of the game than this version of the app knows. Look for an update of the app.")
        }
        e => format!("{path} cannot be run: {e}"),
    }
}

fn snapshot(path: &str, files: &dyn Files) -> Option<Snapshot> {
    Snapshot::read(&files.read(path).ok()?).ok()
}

/// The skin of a model, and whether it changes. A renderer that may keep pieces puts the first one back.
fn skin_of(stored: &Option<Value>, replaces_all: bool) -> (usize, bool) {
    let (skin, changes) = match stored {
        Some(Value::Int(v)) => (usize::try_from(*v).unwrap_or(0), false),
        Some(Value::FloatInput(i)) => match i.source {
            FloatSource::Literal(v) => (v as usize, false),
            _ => (0, true),
        },
        _ => (0, false),
    };
    (if replaces_all { skin } else { 0 }, changes)
}

/// What a skin that changes leaves out for a piece, unless its renderer's material replaces the piece's own.
fn skin_left(changes: bool, replaced: bool) -> Option<&'static str> {
    (changes && !replaced).then_some(FIRST_SKIN)
}

/// What of these surfaces was never seen beside the game.
fn uncompared<'a, S: Iterator<Item = &'a Surface>>(surfaces: impl Fn() -> S, in_turn: bool) -> impl Iterator<Item = &'static str> {
    let there = [
        (surfaces().any(|s| s.outline.as_ref().is_some_and(|o| in_turn || !o.solid)), if in_turn { OUTLINE_IN_TURN } else { OUTLINE }),
        (!in_turn && surfaces().any(|s| s.outline.as_ref().is_some_and(|o| o.solid)), SOLID_OUTLINE),
        (surfaces().any(|s| s.details.is_some()), DETAILS),
        (surfaces().any(|s| s.jitter.is_some()), SHAKES),
    ];
    there.into_iter().filter(|(there, _)| *there).map(|(_, why)| why)
}

/// Of a texture that is left out.
pub(crate) const MOVES_NOT: &str = "a texture that moves its pictures or holds light worked out before is not used";

/// `number` is the system's place among those that play together, `first` what its renderers' numbers begin with.
fn open(file: &ParticleFile, program: &Program, stock: &mut Stock<'_>, number: usize, first: usize) -> Opened {
    let clothless: Vec<usize> = program.models().into_iter().filter(|(_, s)| s.cloth && !stock.may_have_cloth(s)).map(|(i, _)| i).collect();
    let mut lists = program.lists(file, &clothless);
    let now = up_to_date(file);
    let mut renderers = Vec::new();
    let mut props = Props::default();
    for d in program.drawers() {
        let mut faults = Vec::new();
        let r = renderer(&d, &mut stock.textures, &mut faults);
        let rows = r.textures.first().and_then(|t| stock.textures.list.get(t.texture?)).map_or(0, |t| t.sequences as i32);
        if rows > 0 {
            props.sheets.insert(d.index, (0..rows).collect());
        }
        props.clocks.extend(d.clock().map(|c| (d.index, c)));
        props.fading.extend(d.strip.filter(|s| s.limited).map(|_| d.index));
        let relief = d.settings.normal_map.as_ref().and_then(|m| {
            let texture = match &m.gradient {
                Some(row) => stock.textures.gradient(row),
                None => stock.textures.usable(&m.texture, &mut faults)?,
            };
            Some(Relief { texture, strength: m.strength })
        });
        // It moves the first two that have a sheet; here only plain ones.
        let sheeted = |t: &TextureUse| t.texture.and_then(|i| stock.textures.list.get(i)).is_some_and(|t| t.sequences > 0);
        let is_plain = !r.textures.iter().take(2).any(|t| t.kind != 0 && sheeted(t));
        let motion = d.settings.motion.as_ref().filter(|_| rows > 0 && is_plain).and_then(|m| stock.textures.motion(&m.texture, &r, &mut faults));
        let features = Features::of(&now, d.index, d.strip.is_some(), d.blend());
        let flags = Flags::of(&now, d.index, d.settings.crops, d.settings.feathering != Feathering::Off);
        let refraction = d.settings.refraction;
        let refract = refraction.map(|r| Refract { solid: r.solid });
        let as_stored = matches!(stored(&now, d.index, "m_bRefract"), Some(Value::Bool(true)));
        let lit = refract.is_none() && (r.blend != Blend::Mod2x || relief.is_some()) && is_lit(&now, d.index);
        let whole = relief.and_then(|m| stock.textures.list.get(m.texture)).is_some_and(|t| t.sequences == 0);
        // The renderers are the last list.
        if let Some(p) = lists.last_mut().and_then(|l| l.parts.iter_mut().find(|p| p.index == d.index)) {
            faults.into_iter().for_each(|f| lower(p, PartState::About, f));
            judge_drawing(p, &d, program);
            if relief.is_some() && lit {
                lower(p, PartState::About, "how the light falls on its relief is only about right".into());
            }
            if d.settings.motion.is_some() && rows > 0 && !is_plain {
                lower(p, PartState::About, MOVES_NOT.into());
            }
            if d.settings.motion.is_some() {
                lower(p, PartState::Unsure, "how its texture of motion moves its pictures between two frames was not compared with the game".into());
            }
            if d.settings.reverse_depth_test {
                lower(p, PartState::Unsure, "it shows only where something solid stands before it".into());
            }
            if d.strip.is_none() && fades_by_sight(&now, d.index) {
                lower(p, PartState::About, "it goes by how much of a control point is seen, and here nothing hides that point".into());
            }
            if refraction.is_some() {
                judge_refract(p, r.blend == Blend::Add);
            }
            if times_all(&r, refract.is_some()) {
                lower(p, PartState::Unsure, UNDER_ALL.into());
                lower(p, PartState::Unsure, UNDER_BENT.into());
            }
            if r.blend == Blend::Lighten {
                lower(p, PartState::Unsure, HIDES_AS_USUAL.into());
            }
            if whole && lit {
                lower(p, PartState::Unsure, "that all of its map of normals lies on each sprite is likely, not proven".into());
            }
        }
        let glow = d.settings.only_in_glow;
        let pull = d.settings.camera_bias;
        if pull != 0.0 {
            props.pulls.insert(d.index, pull);
        }
        renderers.push(Renderer { index: first + r.index, system: number, features, flags, lit, glow, relief, motion, refract, as_stored, pull, ..r });
    }
    let waits = renderers.len() == 1 || renderers.iter().all(|r| r.blend == Blend::Add);
    renderers.iter_mut().for_each(|r| r.late = waits && !r.strip.is_some_and(|s| s.along));
    let mut solid = |index: usize, own: Renderer, surfaces: Vec<usize>, faults: Vec<(PartState, String)>, stock: &Stock<'_>| {
        let surfaces = || surfaces.iter().filter_map(|s| stock.surfaces.get(*s));
        let (lit, glow) = (surfaces().any(|s| s.lit), own.glow);
        if let Some(p) = lists.last_mut().and_then(|l| l.parts.iter_mut().find(|p| p.index == index)) {
            faults.into_iter().for_each(|(to, why)| lower(p, to, why));
            judge_glow(p, glow);
            let mut left: Vec<&String> = surfaces().flat_map(|s| &s.left_out).collect();
            left.sort_unstable();
            left.dedup();
            left.into_iter().for_each(|why| lower(p, PartState::About, why.clone()));
            uncompared(surfaces, own.in_turn).for_each(|why| lower(p, PartState::Unsure, why.into()));
            if lit {
                lower(p, PartState::About, "the light on it is only about right, without highlights, relief and shadows".into());
            }
        }
        if surfaces().next().is_some() {
            renderers.push(Renderer { index: first + index, system: number, lit, ..own });
        }
    };
    let (mut animated, mut lost) = (false, None);
    for (index, s) in program.models() {
        let mut faults = Vec::new();
        let troupe = stock.troupe(&s, &stored(&now, index, "m_nSkin"), &mut faults);
        let mut surfaces: Vec<usize> = troupe.models.iter().flatten().chain(&troupe.own).flat_map(|d| d.paints.iter().copied().flatten()).collect();
        surfaces.sort_unstable();
        surfaces.dedup();
        lost = lost.max(match (troupe.can_all_be_followed(false), troupe.can_all_be_followed(s.point.is_some())) {
            (true, true) => None,
            (true, false) if stock.hero.is_none() => Some(Lost::NoHero),
            _ => Some(Lost::Unread),
        });
        let [in_turn, plays] = stock.turn(&s);
        if plays {
            let (all, whole) = troupe.plays(s.point.is_some());
            if !all {
                faults.push((PartState::About, "its animation does not play: it stands as it was built".into()));
            }
            if !whole {
                faults.push((PartState::About, "its animation moves only its bones: what it does to shapes and materials is left out".into()));
            }
            if troupe.moves_bones() {
                faults.push((PartState::Unsure, "which frame of its animation the game shows at a moment is likely, not proven".into()));
                if !in_turn {
                    let why = "where it is seen through or fades, it is put in order by the box of the model as it was built, not as it moves";
                    faults.push((PartState::About, why.into()));
                }
            }
            animated |= !all;
        }
        solid(index, Renderer { in_turn, glow: s.only_in_glow, ..PLAIN }, surfaces, faults, stock);
        props.troupes.insert(index, troupe);
    }
    for (index, s) in program.cables() {
        let mut faults = Vec::new();
        let surface = stock.cable(&s, &mut faults);
        let own = Renderer { draws: Draws::Cables, surface, sides: s.sides, ..PLAIN };
        solid(index, own, surface.into_iter().collect(), faults, stock);
        let hash = |names: &[String]| names.iter().map(|n| named(n)).collect();
        if let Some(surface) = surface {
            props.cables.insert(index, Cable { surface, floats: hash(&s.floats), vectors: hash(&s.vectors) });
        }
    }
    for (index, s) in program.lights() {
        if let Some(p) = lists.last_mut().and_then(|l| l.parts.iter_mut().find(|p| p.index == index)) {
            if p.class == DARK {
                continue;
            }
            lower(p, PartState::About, "it lights the floor, the hero and models; how bright those are is only about right, without highlights".into());
            if s.kind == LightKind::Capsule {
                lower(p, PartState::About, "a light that is a line shines from one point".into());
            }
            if !knows_falloff(&s) {
                lower(p, PartState::About, "how its light gets weaker is not known to the preview yet".into());
            }
            if s.shadows {
                lower(p, PartState::About, "its shadows are not drawn".into());
            }
        }
        renderers.push(Renderer { index: first + index, system: number, draws: Draws::Lights, ..PLAIN });
        props.lights.insert(index, s);
    }
    for (index, s) in program.round_lights() {
        if let Some(p) = lists.last_mut().and_then(|l| l.parts.iter_mut().find(|p| p.index == index)) {
            lower(p, PartState::About, "it lights the floor, the hero and models; how bright those are is only about right, without highlights".into());
            if s.shadows {
                lower(p, PartState::About, "its shadows are not drawn".into());
            }
        }
        renderers.push(Renderer { index: first + index, system: number, draws: Draws::Lights, ..PLAIN });
    }
    for (index, s) in program.decals() {
        let read = s.materials.iter().map(|m| stock.decal(m.as_deref().ok_or("it names no material")?));
        let decals: Vec<Result<usize, String>> = read.collect();
        let any = decals.iter().any(Result::is_ok);
        if let Some(p) = lists.last_mut().and_then(|l| l.parts.iter_mut().find(|p| p.index == index)) {
            for d in &decals {
                match d {
                    Ok(d) => stock.decals.get(*d).iter().flat_map(|d| &d.left_out).for_each(|why| lower(p, PartState::About, why.clone())),
                    Err(why) => lower(p, if any { PartState::About } else { PartState::Missing }, why.clone()),
                }
            }
            let sheet = |d: &usize| stock.decals.get(*d).and_then(|d| stock.textures.list.get(d.textures[0]?)).is_some_and(|t| t.sequences > 0);
            if decals.iter().flatten().any(sheet) {
                lower(p, PartState::About, "its picture is a sheet, and all of it is drawn at once".into());
            }
            lower(p, PartState::About, "it lies on the flat floor alone, and how brightly that is lit is only about right".into());
        }
        if any {
            renderers.push(Renderer { index: first + index, system: number, draws: Draws::Decals, ..PLAIN });
            let decals = decals.into_iter().map(Result::ok).collect();
            props.marks.insert(index, Marks { decals, names: s.variables.iter().map(|n| named(n)).collect(), flip: s.flip });
        }
    }
    for (index, s) in program.beams() {
        if let Some(p) = lists.last_mut().and_then(|l| l.parts.iter_mut().find(|p| p.index == index)) {
            lower(p, PartState::About, "it lights the floor, the hero and models; how bright those are is only about right, without highlights".into());
            lower(p, PartState::Unsure, "how the light of a line falls on what is near it is likely, not proven".into());
            if s.shadows {
                lower(p, PartState::About, "its shadows are not drawn".into());
            }
        }
        renderers.push(Renderer { index: first + index, system: number, draws: Draws::Lights, ..PLAIN });
    }
    judge_following(&mut lists, animated, lost);
    renderers.sort_by_key(|r| r.index);
    if let Some(l) = lists.last_mut() {
        mark_unseen(&mut l.parts, program);
        mark_undrawn(&mut l.parts, |i| program.unseen().any(|(u, _)| u == i) || renderers.iter().any(|r| r.index == first + i));
    }
    Opened { system: System { props, first, seen: true }, lists, renderers }
}

/// Whether models have their turn among the sprites (particles `2E91F0`, `2E8BC0`): some always, others when they ask for it or
/// one is seen through, and one moves.
pub(crate) fn has_turn(s: &ModelSettings, moves: bool, clear: bool) -> bool {
    !s.apart && (s.always_in_turn || moves && (s.interleaved || clear))
}

/// A renderer without textures of its own.
pub(crate) const PLAIN: Renderer = Renderer {
    index: 0,
    system: 0,
    turn: 0,
    late: false,
    entry: None,
    features: None,
    flags: Flags { crops: false, feathers: false, lit: false },
    in_turn: false,
    blend: Blend::Alpha,
    orientation: 0,
    sorted: false,
    pull: 0.0,
    gamma_colors: true,
    lit: false,
    glow: false,
    draws: Draws::Models,
    depth_test: true,
    behind: false,
    surface: None,
    sides: None,
    cut: None,
    strip: None,
    animation_rate: 0.0,
    animate_in_fps: false,
    blend_frames: false,
    crops: false,
    fade_dot: [1.0, 2.0],
    textures: Vec::new(),
    relief: None,
    motion: None,
    refract: None,
    as_stored: false,
    outline: None,
    soft_edges: None,
};

impl Effect {
    /// Reads `path`. Without `tables` the effect is only described; `why` says why there are none.
    pub fn open(path: &str, files: Arc<dyn Files>, tables: Option<Tables>, why: Option<String>, role: Role<'_>) -> Result<Effect, String> {
        let file = read(path, &*files)?;
        let program = Program::build(&file).map_err(|e| unrun(path, e))?.with_snapshot(|path| snapshot(path, &*files));
        let shown = role.on.and_then(|h| h.as_shown(program.configurations(), role.configuration().unwrap_or(CONFIGURATION)));
        let role = Role { on: shown.as_ref().or(role.on), ..role };
        let mut stock = Stock::new(&*files, role.on);
        let Opened { mut system, mut lists, mut renderers } = open(&file, &program, &mut stock, 0, 0);
        take_turns(&mut renderers, |_| 0, SHADERS_BEFORE);
        add_settings(&file, &mut lists);
        let children: Vec<Child> = file.system().children().iter().map(|c| child(c, &*files)).collect();
        let state = tables.as_ref().map_or(TableState::Missing, Tables::state);
        let mut active = lists.iter().flat_map(|l| &l.parts).filter(|p| p.state != PartState::Off);
        let whole = children.iter().all(|c| c.disabled);
        let mut asks = program.system();
        let mut begins = program.starts(role.configuration(), role.on);
        let uses = points::of(&file, &program);
        let set = uses.places.clone();
        let left = points::leaves(&file, &program);
        let mut points = uses.begin(&begins, Origin::File).needed();
        let mut stand = points::stand(&begins, points::followers(&program));
        if let Some(by) = role.by {
            points::drive(points.iter_mut().chain([&mut stand]), &mut begins, by, role.on);
        }
        let hero = role.stand(points::heroes(&program, &set), &begins);
        let on_hero = on_hero(&hero, &begins, &points, &left, &mut asks);
        let exact = state == TableState::Verified && whole && points.is_empty() && asks.is_empty() && active.all(|p| p.state == PartState::Exact);
        if program.measures() {
            stock.measure();
        }
        let (mut goods, list, models, surfaces, decals) = stock.done();
        goods.lend(&mut system.props);
        let info = EffectInfo {
            path: path.to_owned(),
            watches: program.watches(&file),
            unstarted: role.by.is_none() && crate::driving::unstarted(path),
            table: Table { state, why },
            exact,
            lists,
            system: asks,
            children,
            points,
            stand,
            pose: shown.as_ref().filter(|_| on_hero).and_then(Body::shown).map(str::to_owned),
            on_hero,
            textures: list,
            models,
            surfaces,
            decals,
            renderers,
            max_particles: program.max_particles(),
            probe: None,
        };
        let source = Source::One { file: Box::new(file), program, sizes: std::mem::take(&mut goods.sizes) };
        Ok(Effect { info, source: Some((source, system)), begins, stand: hero, tables, files, goods })
    }

    /// Whether it looks at a hero, and nobody stands there.
    pub fn wants_hero(&self) -> bool {
        self.stand.hero.is_none() && !self.stand.points.is_empty()
    }

    /// Gives the points that nothing places numbers that may show something, for a small picture.
    pub fn take_hints(&mut self) {
        let hinted = self.info.points.iter().filter_map(|p| Some(Start::new(usize::try_from(p.point).ok()?, p.hint?)));
        self.begins.extend(hinted);
    }

    /// Starts it on its own thread and notes what its first seconds show. `None` without random numbers, or the second
    /// time.
    pub fn play(&mut self) -> Result<Option<Session>, String> {
        let (Some(tables), Some((source, system))) = (self.tables.clone(), self.source.take()) else { return Ok(None) };
        let Goods { pictures, statues, .. } = std::mem::take(&mut self.goods);
        let (session, mut probe) = Session::start(
            source,
            vec![system],
            tables,
            std::mem::take(&mut self.begins),
            std::mem::take(&mut self.stand),
            Arc::clone(&self.files),
            (pictures, statues),
        )?;
        settle((&mut self.info.exact, &mut self.info.system), &mut probe, &self.info.renderers);
        self.info.probe = Some(probe);
        Ok(Some(session))
    }
}

/// An effect that plays with everything it starts, as one simulation.
pub struct Joint {
    pub info: JointInfo,
    source: Option<(Source, Vec<System>)>,
    begins: Vec<Start>,
    stand: Stand,
    tables: Option<Tables>,
    files: Arc<dyn Files>,
    goods: Goods,
}

impl Joint {
    pub fn open(path: &str, files: Arc<dyn Files>, tables: Option<Tables>, why: Option<String>, role: Role<'_>) -> Result<Joint, String> {
        Self::open_part(path, &[], files, tables, why, role)
    }

    /// Plays all of the effect at `path`, but shows and judges only the system at `part`, a [`Member::place`], and what that
    /// one starts. So it stands and moves as the game has it.
    pub fn open_part(path: &str, part: &[usize], files: Arc<dyn Files>, tables: Option<Tables>, why: Option<String>, role: Role<'_>) -> Result<Joint, String> {
        // Says why, when the effect itself cannot be read.
        read(path, &*files)?;
        let whole = Whole::load(path, |path| read(path, &*files).ok(), |path| snapshot(path, &*files))?;
        let own = whole.systems().into_iter().next();
        let shown = role.on.zip(own).and_then(|(h, s)| h.as_shown(s.program.configurations(), role.configuration().unwrap_or(CONFIGURATION)));
        let role = Role { on: shown.as_ref().or(role.on), ..role };
        let mut stock = Stock::new(&*files, role.on);
        let mut points = points::Points::default();
        let (mut systems, mut members, mut renderers) = (Vec::new(), Vec::<Member>::new(), Vec::<Renderer>::new());
        let (mut counts, mut asks, mut lowered) = (Counts::default(), Vec::new(), Vec::new());
        // What each system or one above it sets of points.
        let mut placed = Vec::<points::Parts>::new();
        let mut begins = whole.starts(role.configuration(), role.on);
        let mut watches = false;
        let (mut followers, mut heroes, mut left) = (Vec::new(), Vec::new(), Vec::new());
        for (i, s) in whole.systems().into_iter().enumerate() {
            let file = whole.file(&s.path).ok_or("A system of this effect has no file.")?;
            // A renderer's number is its place in the file, so a list with holes needs more room.
            let first = renderers.iter().map(|r| r.index + 1).max().unwrap_or(0);
            let mut o = open(file, &s.program, &mut stock, i, first);
            let same = members.iter().position(|m| m.path == s.path).unwrap_or(i);
            o.renderers.iter_mut().for_each(|r| r.entry = Some((same, r.index - first)));
            add_settings(file, &mut o.lists);
            // The game places points as the first file says and looks into no other.
            let own = points::of(file, &s.program).begin(&s.program.starts(role.configuration(), role.on), Origin::Child);
            watches |= s.program.watches(file);
            followers.extend(points::followers(&s.program));
            let above = s.parent.and_then(|p| Some((placed.get(p)?, members.get(p)?)));
            let mut known = above.map(|(p, _)| p.clone()).unwrap_or_default();
            points::add_parts(&mut known, own.places.clone().into_iter().chain(whole.given(i)));
            let place: Vec<usize> = above.map(|(_, m)| m.place.iter().copied().chain([s.child]).collect()).unwrap_or_default();
            let seen = place.starts_with(part);
            // What those above it do moves it too; how they are drawn does not.
            let counts_too = seen || part.starts_with(&place);
            if counts_too {
                own.beyond(&known).into_iter().for_each(|p| points.merge(p));
            }
            heroes.extend(points::heroes(&s.program, &known));
            if seen {
                left.extend(points::leaves(file, &s.program));
            }
            placed.push(known);
            if counts_too {
                let judged = if seen { &o.lists[..] } else { o.lists.split_last().map_or(&[][..], |(_, rest)| rest) };
                counts.add(&Counts::of(judged));
                why_lowered(judged, &mut lowered);
                asks.extend(s.asks);
            }
            o.system.seen = seen;
            members.push(Member { path: s.path, place, delay: s.delay, at_end: s.at_end, lists: o.lists });
            renderers.extend(o.renderers);
            systems.push(o.system);
        }
        asks.sort();
        asks.dedup();
        heroes.sort_unstable();
        heroes.dedup();
        followers.sort();
        followers.dedup();
        let mut points: Vec<PointUse> = points.begin(&begins, Origin::File).reads.into_values().collect();
        let mut stand = points::stand(&begins, followers);
        if let Some(by) = role.by {
            points::drive(points.iter_mut().chain([&mut stand]), &mut begins, by, role.on);
        }
        let hero = role.stand(heroes.into_iter(), &begins);
        let on_hero = on_hero(&hero, &begins, &points, &left, &mut asks);
        if !part.is_empty() {
            if !members.iter().any(|m| m.place == part) {
                return Err("The effect has no such system.".into());
            }
            renderers.retain(|r| systems.get(r.system).is_some_and(|s| s.seen));
        }
        let state = tables.as_ref().map_or(TableState::Missing, Tables::state);
        let checked = counts.about + counts.unsure + counts.missing == 0;
        let depth = |s: usize| members.get(s).map_or(0, |m| m.place.len());
        take_turns(&mut renderers, depth, SHADERS_BEFORE);
        let mut unproven = order_of_systems(&renderers, depth, SHADERS_BEFORE);
        if tables.as_ref().is_some_and(|t| t.build() != Some(MEASURED_IN)) && rests_on_number(&renderers, depth, SHADERS_BEFORE) {
            unproven.push(OTHER_BUILD.into());
        }
        if renderers.iter().any(|r| r.refract.is_some()) && renderers.iter().any(|r| matches!(r.draws, Draws::Models | Draws::Cables)) {
            unproven.push(SPLIT_TOO.into());
        }
        if whole.systems().iter().any(|s| s.program.measures()) {
            stock.measure();
        }
        let (mut goods, textures, models, surfaces, decals) = stock.done();
        systems.iter_mut().for_each(|s| goods.lend(&mut s.props));
        let missing = whole.missing();
        let info = JointInfo {
            watches,
            unstarted: role.by.is_none() && crate::driving::part_unstarted(path, members.iter().find(|m| m.place == part).map(|m| m.path.as_str())),
            table: Table { state, why },
            part: part.to_vec(),
            exact: (whole.is_exact() || !part.is_empty() && missing.is_empty())
                && asks.is_empty()
                && checked
                && unproven.is_empty()
                && state == TableState::Verified
                && points.is_empty(),
            members,
            counts,
            lowered,
            unproven,
            missing,
            system: asks,
            stand,
            pose: shown.as_ref().filter(|_| on_hero).and_then(Body::shown).map(str::to_owned),
            on_hero,
            textures,
            models,
            surfaces,
            decals,
            renderers,
            probe: None,
            points,
        };
        Ok(Joint { info, source: Some((Source::All(whole, std::mem::take(&mut goods.sizes)), systems)), begins, stand: hero, tables, files, goods })
    }

    /// Whether it looks at a hero, and nobody stands there.
    pub fn wants_hero(&self) -> bool {
        self.stand.hero.is_none() && !self.stand.points.is_empty()
    }

    /// Like [`Effect::play`].
    pub fn play(&mut self) -> Result<Option<Session>, String> {
        let (Some(tables), Some((source, systems))) = (self.tables.clone(), self.source.take()) else { return Ok(None) };
        let Goods { pictures, statues, .. } = std::mem::take(&mut self.goods);
        let (session, mut probe) = Session::start(
            source,
            systems,
            tables,
            std::mem::take(&mut self.begins),
            std::mem::take(&mut self.stand),
            Arc::clone(&self.files),
            (pictures, statues),
        )?;
        settle((&mut self.info.exact, &mut self.info.system), &mut probe, &self.info.renderers);
        self.info.probe = Some(probe);
        Ok(Some(session))
    }
}

/// Adds the reasons of one system, each once for a class.
fn why_lowered(lists: &[PartList], out: &mut Vec<Lowered>) {
    let of_page = |p: &&Part| !matches!(p.state, PartState::Exact | PartState::Off);
    for p in lists.iter().flat_map(|l| &l.parts).filter(of_page) {
        for reason in &p.reasons {
            match out.iter_mut().find(|l| l.class == p.class && l.state == p.state && l.reason == *reason) {
                Some(l) => l.parts += 1,
                None => out.push(Lowered { class: p.class.clone(), state: p.state, reason: reason.clone(), parts: 1 }),
            }
        }
    }
}

fn key(r: &Renderer, shaders: Option<u64>) -> Option<u64> {
    Some(r.features?.key(shaders?) << 16 | r.flags.low())
}

/// Whether only the last part of their numbers tells them apart.
fn by_flags(a: &Renderer, b: &Renderer, shaders: Option<u64>) -> bool {
    differ(a, b, shaders) && a.features == b.features
}

/// Whether their numbers tell which comes first.
fn differ(a: &Renderer, b: &Renderer, shaders: Option<u64>) -> bool {
    matches!((key(a, shaders), key(b, shaders)), (Some(a), Some(b)) if a != b)
}

/// The game keeps one entry for the same renderer of the same file, and draws what is in it as it was added.
fn share_entry(a: &Renderer, b: &Renderer) -> bool {
    a.entry.is_some() && a.entry == b.entry
}

/// The game sets sprites and trails aside where that looks safe to it, and draws them last: parents before children,
/// those of one depth by a number of their material. One with a shader of its own has none that is known.
pub(crate) fn take_turns(renderers: &mut [Renderer], depth: impl Fn(usize) -> usize, shaders: Option<u64>) {
    let mut order: Vec<&mut Renderer> = renderers.iter_mut().collect();
    order.sort_by_key(|r| (r.late, if r.late { (depth(r.system), key(r, shaders).unwrap_or(u64::MAX)) } else { (0, 0) }));
    order.into_iter().enumerate().for_each(|(turn, r)| r.turn = turn);
}

/// The game draws particles into the scene and into a layer that it lays over the scene later. One that multiplies changes only
/// the scene, so it is under all others; one that bends the picture has no such rule.
fn times_all(r: &Renderer, bends: bool) -> bool {
    r.blend == Blend::Mod2x && !bends
}

const UNDER_ALL: &str = "it changes only what is under all other particles: in the game that holds while refraction is on, and for models that are seen through it is likely, not proven";
const UNDER_BENT: &str = "where a sprite that bends the picture lies before it, it takes its turn among the others: that is read from the game's code, and no picture of the game shows it";

const HIDES_AS_USUAL: &str = "the brighter of it and the particles under it shows; how much it then hides of the scene is likely, not proven";

/// Whether two look the same whichever comes first: sums, maxima and products do among their own kind. What bends the picture takes
/// it once, before the first that does, so all that bend agree too, but not with one that does not.
fn commute(a: &Renderer, b: &Renderer) -> bool {
    let (a_bends, b_bends) = (a.refract.is_some(), b.refract.is_some());
    a.blend == b.blend && a_bends == b_bends && (ANY_ORDER.contains(&a.blend) || times_all(a, a_bends))
}

const SPLIT_TOO: &str = "Where a sprite bends the picture, models that are seen through or fade lie before or behind it as sprites do, and cables always behind it: both are likely, not proven.";
const OTHER_BUILD: &str = "The order of some of its sprites was measured in another build of the game than the one that is installed, so it can be wrong.";

/// Whether the measured number decides which of two systems lies over the other.
pub(crate) fn rests_on_number(renderers: &[Renderer], depth: impl Fn(usize) -> usize, shaders: Option<u64>) -> bool {
    let late: Vec<(usize, &Renderer)> =
        renderers.iter().filter(|r| r.late && matches!(r.draws, Draws::Sprites | Draws::Strips)).map(|r| (depth(r.system), r)).collect();
    let under = |r: &Renderer| times_all(r, r.refract.is_some());
    let decides =
        |a: &Renderer, b: &Renderer| a.system != b.system && !commute(a, b) && under(a) == under(b) && differ(a, b, shaders) && !by_flags(a, b, shaders);
    late.iter().any(|(d, a)| late.iter().any(|(e, b)| d == e && decides(a, b)))
}

/// Said until a picture of the game shows it.
pub(crate) const BY_FLAGS: &str = " For some the last part of the number they are sorted by decides, and that was not checked in the game.";

/// Several systems over each other: the trace says which begins, not that it holds in the main view.
pub(crate) fn order_of_systems(renderers: &[Renderer], depth: impl Fn(usize) -> usize, shaders: Option<u64>) -> Vec<String> {
    let flat = || renderers.iter().filter(|r| matches!(r.draws, Draws::Sprites | Draws::Strips));
    let matter = |a: &Renderer, b: &Renderer| a.system != b.system && !commute(a, b);
    if !flat().any(|a| flat().any(|b| matter(a, b))) {
        return Vec::new();
    }
    let late: Vec<(usize, &Renderer)> = flat().filter(|r| r.late).map(|r| (depth(r.system), r)).collect();
    let under = |r: &Renderer| times_all(r, r.refract.is_some());
    let among = |of: &dyn Fn(&Renderer, &Renderer) -> bool| {
        late.iter().any(|(d, r)| late.iter().any(|(e, o)| d == e && matter(r, o) && under(r) == under(o) && of(r, o)))
    };
    let guessed = among(&|r, o| !differ(r, o, shaders) && !share_entry(r, o))
        // The rule is that of the sprites' own shader.
        || flat().any(|r| under(r) && r.features.is_none() && flat().any(|o| matter(r, o)));
    let reason = "Several of its systems draw, and which one lies over the others is worked out from the game's code, not proven.";
    let guess = " For some it is a guess: they start at the same depth and their materials count the same, or one has a shader of its own.";
    let flags = among(&|r, o| by_flags(r, o, shaders));
    vec![format!("{reason}{}{}", if guessed { guess } else { "" }, if flags { BY_FLAGS } else { "" })]
}

/// The light of a map is not there, and what the game draws without a number was not looked at.
pub(crate) fn settle((exact, system): (&mut bool, &mut Vec<String>), probe: &mut Probe, renderers: &[Renderer]) {
    probe.lit = renderers.iter().any(|r| r.lit);
    *exact &= !probe.lit && !probe.broken && probe.remarks.is_empty();
    system.append(&mut probe.remarks);
    system.sort();
    system.dedup();
}

/// `file` as the engine reads it.
pub(crate) fn up_to_date(file: &ParticleFile) -> ParticleFile {
    let mut now = file.clone();
    if now.upgrade().is_ok() {
        now
    } else {
        file.clone()
    }
}

/// Whether the light of the map falls on a renderer at some time; without a stored amount it does.
fn is_lit(file: &ParticleFile, index: usize) -> bool {
    !matches!(stored(file, index, "m_flDiffuseAmount"), Some(Value::FloatInput(i)) if i.source == FloatSource::Literal(0.0))
}

/// What a renderer stores for a field.
pub(crate) fn stored(file: &ParticleFile, index: usize, field: &str) -> Option<Value> {
    let renderer = file.system().functions(List::Renderers).into_iter().filter_map(Entry::function).find(|f| f.index == index);
    renderer.and_then(|f| f.typed().ok()?.get(field).ok()?)
}

fn add_settings(file: &ParticleFile, lists: &mut [PartList]) {
    let file = &up_to_date(file);
    for l in lists {
        let Some(list) = List::from_key(l.key) else { continue };
        for f in file.system().functions(list).into_iter().filter_map(Entry::function) {
            if let Some(p) = l.parts.iter_mut().find(|p| p.index == f.index) {
                p.settings = settings::of(&f);
            }
        }
    }
}

/// Makes no light in this game: nothing of it is missing.
pub(crate) const DARK: &str = "C_OP_RenderDeferredLight";

/// These draw nothing in the game either, and say what they do.
const UNSEEN: [&str; 2] = ["C_OP_RenderSound", "C_OP_ClientPhysics"];

/// Says what of the renderers that do not draw themselves is left out.
pub(crate) fn mark_unseen(parts: &mut [Part], program: &Program) {
    for (index, why) in program.unseen() {
        if let (Some(p), Some(why)) = (parts.iter_mut().find(|p| p.index == index && p.state != PartState::Off), why) {
            p.state = PartState::Missing;
            p.reasons = vec![why.into()];
        }
    }
}

/// A renderer that runs is still not seen when the page has no way to draw it.
pub(crate) fn mark_undrawn(parts: &mut [Part], drawn: impl Fn(usize) -> bool) {
    for p in parts.iter_mut().filter(|p| p.class != DARK && !UNSEEN.contains(&p.class.as_str()) && !drawn(p.index)) {
        if matches!(p.state, PartState::Exact | PartState::About | PartState::Unsure) {
            p.state = PartState::Missing;
            p.reasons = vec!["the preview does not draw this yet".into()];
        }
    }
}

pub(crate) fn lower(p: &mut Part, to: PartState, reason: String) {
    let order = |s| [PartState::Exact, PartState::Unsure, PartState::About, PartState::Missing].iter().position(|o| *o == s);
    if order(p.state) < order(to) && p.state != PartState::Off {
        p.state = to;
    }
    p.reasons.push(reason);
}

/// Puts control points on the models that a system draws.
const FOLLOWS: &str = "C_OP_SetControlPointsToModelParticles";

/// Why a model that a system draws cannot be followed; the worse is greater.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Lost {
    NoHero,
    Unread,
}

/// What follows a model is no better than how that is drawn.
fn judge_following(lists: &mut [PartList], animated: bool, lost: Option<Lost>) {
    let runs = |p: &&mut Part| p.class == FOLLOWS && !matches!(p.state, PartState::Off | PartState::Missing);
    for p in lists.iter_mut().flat_map(|l| &mut l.parts).filter(runs) {
        if animated {
            lower(p, PartState::About, "it follows the model as it was built, not as it moves".into());
        }
        if let Some(lost) = lost {
            let why = match lost {
                Lost::NoHero => "what should follow a model it draws stays behind: it is the hero, and none is chosen",
                Lost::Unread => "what should follow a model it draws stays behind: that model cannot be read",
            };
            lower(p, PartState::About, why.into());
        }
    }
}

/// Blends whose result does not depend on what is drawn first, among their own kind.
const ANY_ORDER: [Blend; 2] = [Blend::Add, Blend::Lighten];

/// Drawn into the glow round bright things and nowhere else.
fn judge_glow(p: &mut Part, glow: bool) {
    if glow {
        lower(p, PartState::Unsure, "it is seen only as a glow: how the game brings it there is likely, not proven".into());
    }
}

fn judge_refract(p: &mut Part, adds: bool) {
    lower(p, PartState::About, "where it is half clear only some of its pixels are drawn, as in the game, but by another pattern than the game's".into());
    lower(p, PartState::Unsure, "that a sprite at the very same place lies over it, and is not bent, is likely, not proven".into());
    lower(p, PartState::Unsure, "that it bends nothing where the solid world hides it is likely, not proven".into());
    if adds {
        lower(p, PartState::Unsure, "that one that only adds shows nothing is read from the game's code, and seen in the game for one effect".into());
    }
    lower(p, PartState::About, "some of the game's programs for it only darken: when it uses them is not known, so that is left out".into());
}

/// Names what the page's own drawing does otherwise than the game, or by a rule that is not proven.
pub(crate) fn judge_drawing(p: &mut Part, d: &Drawer, program: &Program) {
    judge_glow(p, d.settings.only_in_glow);
    for what in d.unknown() {
        lower(p, PartState::About, format!("{what} is not known to the preview yet"));
    }
    if d.is_feathered() {
        lower(p, PartState::About, "soft edges where it touches the world are not drawn".into());
    }
    let textures = &d.settings.textures;
    if textures.len() > MAX_TEXTURES {
        lower(p, PartState::About, format!("only the first {MAX_TEXTURES} of its {} textures are drawn", textures.len()));
    }
    if !d.is_rope() && !d.is_sorted() && !ANY_ORDER.contains(&d.blend()) && program.max_particles() > 1 {
        lower(p, PartState::Unsure, "it does not sort its sprites, and that the last one is drawn first is likely, not proven".into());
    }
}

pub(crate) fn child(c: &s2_particle::Child<'_>, files: &dyn Files) -> Child {
    let path = c.name().filter(|n| !n.is_empty()).map(compiled).unwrap_or_default();
    Child {
        found: !path.is_empty() && files.has(&path),
        path,
        disabled: c.get("m_bDisableChild").and_then(|n| n.as_bool()).unwrap_or(false),
        end_cap: c.end_cap(),
        delay: c.delay(),
    }
}

/// Where a texture's pixels are.
#[derive(Clone, PartialEq)]
pub(crate) enum Picture {
    File(String),
    Gradient(Row),
}

/// Where a model is.
pub(crate) enum Statue {
    File(String),
    /// The one the effect plays on.
    Hero(Arc<[u8]>),
}

/// What the page asks for later, and what the simulation draws with.
#[derive(Default)]
struct Goods {
    pictures: Vec<Picture>,
    statues: Vec<Statue>,
    paints: Paints,
    stamps: Paints,
    sizes: Sizes,
}

impl Goods {
    fn lend(&self, props: &mut Props) {
        (props.paints, props.stamps) = (Arc::clone(&self.paints), Arc::clone(&self.stamps));
    }
}

/// Textures, models and surfaces of the effect, once each.
struct Stock<'a> {
    files: &'a dyn Files,
    hero: Option<&'a Body>,
    textures: Textures<'a>,
    figures: Figures,
    /// What the models play, by name; `None` when it cannot be read.
    clips: BTreeMap<String, Option<Arc<Clips>>>,
    sizes: BTreeMap<String, Size>,
    models: Vec<String>,
    statues: Vec<Statue>,
    surfaces: Vec<Surface>,
    paints: Vec<Paint>,
    /// By material, or why it is not drawn.
    known: BTreeMap<String, Result<usize, String>>,
    decals: Vec<Decal>,
    stamps: Vec<Paint>,
}

/// The name of the hero among the models.
const HERO: &str = "the hero";

impl<'a> Stock<'a> {
    fn new(files: &'a dyn Files, hero: Option<&'a Body>) -> Stock<'a> {
        let textures = Textures { files, list: Vec::new(), pictures: Vec::new() };
        Stock {
            files,
            hero,
            textures,
            figures: Figures::default(),
            clips: BTreeMap::new(),
            sizes: BTreeMap::new(),
            models: Vec::new(),
            statues: Vec::new(),
            surfaces: Vec::new(),
            paints: Vec::new(),
            known: BTreeMap::new(),
            decals: Vec::new(),
            stamps: Vec::new(),
        }
    }

    /// Reads how large the models are in each sequence, for a system that asks.
    fn measure(&mut self) {
        for (name, size) in self.sizes.iter_mut().filter(|(_, s)| !s.sequences.is_empty()) {
            size.sequences = self.files.read(&compiled(name)).map(|b| motion::read(&b, size.corners)).unwrap_or_default();
        }
    }

    fn size(&self, name: &str, figure: &Figure) -> Size {
        let names = || self.files.read(&compiled(name)).ok().and_then(|b| scene::names(&b)).unwrap_or_default();
        let sequences = if figure.moves { names() } else { Vec::new() };
        let sequences = sequences.into_iter().map(|n| ModelSequence::new(n, figure.corners)).collect();
        let translucent = figure.worn.iter().any(|m| self.files.read(&compiled(m)).is_ok_and(|b| is_translucent(&b)));
        Size { corners: figure.corners, sequences, translucent }
    }

    /// Whether a renderer has a turn among the sprites, and whether its models play sequences.
    fn turn(&self, s: &ModelSettings) -> [bool; 2] {
        let moves = s.point.is_some() || self.listed(s).any(|m| !m.sequences.is_empty());
        let turn = has_turn(s, moves, self.listed(s).any(|m| m.translucent));
        [turn, turn || s.animated && moves]
    }

    /// The models of a renderer's list that could be read.
    fn listed<'s>(&'s self, s: &'s ModelSettings) -> impl Iterator<Item = &'s Size> {
        s.models.iter().flatten().filter_map(|m| self.sizes.get(m))
    }

    fn done(self) -> (Goods, Vec<Texture>, Vec<String>, Vec<Surface>, Vec<Decal>) {
        let goods = Goods {
            pictures: self.textures.pictures,
            statues: self.statues,
            paints: Arc::new(self.paints),
            stamps: Arc::new(self.stamps),
            sizes: Arc::new(self.sizes),
        };
        (goods, self.textures.list, self.models, self.surfaces, self.decals)
    }

    fn surface(&mut self, material: &str) -> Result<usize, String> {
        let name = compiled(material);
        if let Some(known) = self.known.get(&name) {
            return known.clone();
        }
        let read = self.read_surface(&name).map_err(|e| format!("its material {name} is not drawn: {e}"));
        self.known.insert(name, read.clone());
        read
    }

    fn read_surface(&mut self, name: &str) -> Result<usize, String> {
        let mut gone = Vec::new();
        let (paint, mut surface) = Paint::read(name, &self.files.read(name)?, |t| self.textures.usable(t, &mut gone))?;
        surface.left_out.extend(gone);
        if let Some(t) = surface.textures[0].filter(|_| surface.levels).and_then(|i| self.textures.list.get(i)) {
            surface.mean = self.files.read(&t.name).ok().and_then(|b| texture::mean(&b)).unwrap_or(surface.mean);
        }
        self.surfaces.push(surface);
        self.paints.push(paint);
        Ok(self.surfaces.len() - 1)
    }

    /// Whether a material takes no other in its place unless told to.
    fn refuses(&self, material: &str) -> bool {
        let has = |b: Vec<u8>| s2_material::Material::parse(&b).is_ok_and(|m| m.get(s2_material::Kind::IntAttribute, "IgnoreMaterialOverride").is_some());
        self.files.read(&compiled(material)).is_ok_and(has)
    }

    fn dressed(&mut self, name: &str, s: &ModelSettings, (skin, changes): (usize, bool), faults: &mut Vec<(PartState, String)>) -> Option<Dressed> {
        let hero = self.hero.filter(|_| name == HERO);
        let (files, models, statues) = (self.files, &mut self.models, &mut self.statues);
        let number = || {
            models.push(name.to_owned());
            statues.push(hero.map_or_else(|| Statue::File(name.to_owned()), |h| Statue::Hero(Arc::clone(&h.file))));
            models.len() - 1
        };
        let read = || match hero {
            Some(h) => Figure::read(&h.file),
            None => Figure::read(&files.read(name)?),
        };
        let (number, figure) = match self.figures.get(name, number, read) {
            Ok(known) => known,
            Err(e) => {
                faults.push((PartState::About, format!("its model {name} is not drawn: {e}")));
                return None;
            }
        };
        let mut paints = Vec::new();
        for i in 0..figure.pieces.len() {
            let own = figure.material(i, skin).unwrap_or_default();
            let other = s.material.as_deref().filter(|_| {
                s.replaces_all || {
                    let surface = self.surface(own).ok();
                    figure::replaces(surface.and_then(|i| self.surfaces.get(i)), self.refuses(own))
                }
            });
            faults.extend(skin_left(changes, other.is_some()).map(|why| (PartState::About, why.into())));
            let surface = self.surface(other.unwrap_or(own));
            paints.push(surface.map_err(|e| faults.push((PartState::About, e))).ok());
        }
        Some(Dressed { number, figure, paints, clips: None })
    }

    /// Whether a model that it may draw has cloth, or cannot be read.
    fn may_have_cloth(&self, s: &ModelSettings) -> bool {
        let has = |m: &String| self.files.read(&compiled(m)).map_or(true, |b| figure::has_cloth(&b));
        s.point.is_some() || s.models.iter().flatten().any(has)
    }

    /// What a model renderer draws with; `skin` is what its file has for that.
    fn troupe(&mut self, s: &ModelSettings, skin: &Option<Value>, faults: &mut Vec<(PartState, String)>) -> Troupe {
        let skin = skin_of(skin, s.replaces_all);
        let mut models: Vec<Option<Dressed>> = s.models.iter().map(|m| self.dressed(&compiled(m.as_deref()?), s, skin, faults)).collect();
        for (name, d) in s.models.iter().zip(&models).filter_map(|(name, d)| Some((name.as_ref()?, d.as_ref()?))) {
            if !self.sizes.contains_key(name) {
                let size = self.size(name, &d.figure);
                self.sizes.insert(name.clone(), size);
            }
        }
        if let [_, true] = self.turn(s) {
            for (name, d) in s.models.iter().zip(&mut models).filter_map(|(name, d)| Some((name.as_ref()?, d.as_mut()?))).filter(|(_, d)| d.figure.moves) {
                let read = || self.files.read(&compiled(name)).and_then(|b| Clips::read(&b)).ok().map(Arc::new);
                d.clips = self.clips.entry(name.clone()).or_insert_with(read).clone();
            }
        }
        // Looked up in the first model for all of them.
        let sequence = models.first().and_then(|d| d.as_ref()?.clips.as_ref()?.named(&s.sequence, &s.activity));
        let own = self.hero.filter(|_| s.point.is_some()).and_then(|_| self.dressed(HERO, s, skin, faults));
        if !figure::knows(s.meshes) {
            faults.push((PartState::About, "how it picks the parts of its model is not known to the preview yet".into()));
        }
        faults.sort_by(|a, b| a.1.cmp(&b.1));
        faults.dedup();
        let none = !models.iter().flatten().chain(&own).any(|d| d.paints.iter().any(Option::is_some));
        if none {
            let why = if s.point.is_some() && self.hero.is_none() { "it is drawn as the hero, and none is chosen" } else { "nothing of it is drawn" };
            faults.push((PartState::Missing, why.into()));
        }
        Troupe { models, own, center: s.center, meshes: s.meshes, names: s.variables.iter().map(|n| named(n)).collect(), sequence, looping: s.looping }
    }

    /// The number of a material on the floor.
    fn decal(&mut self, material: &str) -> Result<usize, String> {
        let name = compiled(material);
        if let Some(known) = self.decals.iter().position(|d| d.name == name) {
            return Ok(known);
        }
        let mut gone = Vec::new();
        let read = self.files.read(&name).and_then(|b| decal::read(&name, &b, |t| self.textures.usable(t, &mut gone)));
        let (paint, mut decal) = read.map_err(|e| format!("its material {name} is not drawn: {e}"))?;
        decal.left_out.extend(gone);
        self.stamps.push(paint);
        self.decals.push(decal);
        Ok(self.decals.len() - 1)
    }

    fn cable(&mut self, s: &CableSettings, faults: &mut Vec<(PartState, String)>) -> Option<usize> {
        let surface = s.material.as_deref().ok_or("it names no material".to_owned()).and_then(|m| self.surface(m));
        surface.map_err(|e| faults.push((PartState::Missing, e))).ok()
    }
}

/// Every texture of the effect, once each.
struct Textures<'a> {
    files: &'a dyn Files,
    list: Vec<Texture>,
    pictures: Vec<Picture>,
}

impl Textures<'_> {
    fn index(&mut self, name: &str) -> usize {
        let name = compiled(name);
        if let Some(i) = self.list.iter().position(|t| t.name == name) {
            return i;
        }
        let read = self.files.read(&name).and_then(|b| texture::check(&b));
        let look = read.as_ref().copied().unwrap_or_default();
        let error = read.err();
        self.pictures.push(Picture::File(name.clone()));
        self.list.push(Texture { name, error, width: look.width, height: look.height, sequences: look.sequences, frames: look.frames });
        self.list.len() - 1
    }

    /// The number of a texture that can be drawn with; `gone` takes why another cannot.
    fn usable(&mut self, name: &str, gone: &mut Vec<String>) -> Option<usize> {
        let i = self.index(name);
        let t = self.list.get(i)?;
        match &t.error {
            None => return Some(i),
            Some(e) => gone.push(t.lost(e)),
        }
        None
    }

    fn motion(&mut self, name: &str, drawn: &Renderer, gone: &mut Vec<String>) -> Option<Motion> {
        let texture = self.usable(name, gone)?;
        let base = self.list.get(drawn.textures.first()?.texture?)?;
        let far = self.files.read(&compiled(name)).and_then(|b| texture::reach(&b)).unwrap_or(0.0);
        Some(Motion { texture, reach: [base.width, base.height].map(|v| far / v.max(1) as f32) })
    }

    fn gradient(&mut self, row: &Row) -> usize {
        let picture = Picture::Gradient(row.clone());
        if let Some(i) = self.pictures.iter().position(|p| *p == picture) {
            return i;
        }
        self.pictures.push(picture);
        self.list.push(Texture { name: "a gradient of the file".into(), error: None, width: row.len() as u32, height: 1, sequences: 0, frames: 0 });
        self.list.len() - 1
    }
}

impl Texture {
    fn lost(&self, why: &str) -> String {
        format!("its texture {} is not drawn: {why}", self.name)
    }
}

fn renderer(d: &Drawer, textures: &mut Textures<'_>, faults: &mut Vec<String>) -> Renderer {
    let s = &d.settings;
    let uses = s.textures.iter().map(|t| {
        let mut texture = match (&t.gradient, &t.name) {
            (Some(row), _) => Some(textures.gradient(row)),
            (None, name) => Some(textures.index(name.as_deref().unwrap_or(PLAIN_SPRITE))),
        };
        if let Some(t) = texture.and_then(|i| textures.list.get(i)) {
            if let Some(e) = &t.error {
                faults.push(t.lost(e));
                texture = None;
            }
        }
        TextureUse {
            texture,
            kind: t.kind,
            channels: t.channels,
            blend_mode: t.blend_mode,
            scatter: t.randomize_offsets,
            clamp: t.clamp_uvs,
            by: factors(t),
            seeds: [0.0; 10],
        }
    });
    let mut uses: Vec<TextureUse> = uses.collect();
    let sheets = uses.iter().any(|t| t.texture.and_then(|i| textures.list.get(i)).is_some_and(|t| t.sequences > 0));
    uses.iter_mut().enumerate().for_each(|(i, t)| t.seeds = seeds(i, sheets));
    Renderer {
        index: d.index,
        system: 0,
        turn: 0,
        late: false,
        entry: None,
        features: None,
        flags: Flags::default(),
        in_turn: false,
        blend: d.blend(),
        orientation: d.orientation(),
        sorted: d.is_sorted(),
        pull: 0.0,
        gamma_colors: s.gamma_correct_colors,
        lit: false,
        glow: false,
        draws: if d.strip.is_some() { Draws::Strips } else { Draws::Sprites },
        depth_test: !s.disable_depth_test,
        behind: s.reverse_depth_test,
        surface: None,
        sides: None,
        cut: d.cut(),
        strip: d.strip,
        animation_rate: d.sheet_rate(),
        animate_in_fps: s.animate_in_fps,
        blend_frames: s.blend_frames,
        crops: s.crops,
        fade_dot: [s.start_fade_dot, s.end_fade_dot],
        textures: uses,
        relief: None,
        motion: None,
        refract: None,
        as_stored: false,
        outline: s.outline.map(|o| Outline { color: o.color, alpha: o.alpha, start0: o.start0, start1: o.start1, end0: o.end0, end1: o.end1 }),
        soft_edges: s.soft_edges.map(|e| SoftEdges { start: e.start, end: e.end }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{arr, burst, class, effect, files, int, material, num, obj, res, s, GLOW, PATH};

    /// A parent that sets point 1 for its two children, of which only the first reads it.
    fn family() -> Arc<dyn Files> {
        let sized = |point: i64| {
            let mut m = burst(point, GLOW);
            m.retain(|(k, _)| *k != "m_Initializers");
            let by = obj(vec![("m_nType", s("PF_TYPE_CONTROL_POINT_COMPONENT")), ("m_nControlPoint", int(point)), ("m_nVectorComponent", int(0))]);
            let life = class("C_INIT_InitFloat", vec![("m_nOutputField", int(1)), ("m_InputValue", num(0.5))]);
            m.push(("m_Initializers", arr(vec![life, class("C_INIT_InitFloat", vec![("m_nOutputField", int(3)), ("m_InputValue", by)])])));
            m
        };
        let mut parent = burst(7, GLOW);
        let at = obj(vec![("m_iControlPoint", int(1)), ("m_iAttachType", s("PATTACH_WORLDORIGIN")), ("m_vecOffset", arr(vec![num(12.0), num(0.0), num(0.0)]))]);
        parent.push(("m_controlPointConfigurations", arr(vec![obj(vec![("m_name", s("game")), ("m_drivers", arr(vec![at]))])])));
        parent.push(("m_Children", arr(["particles/one.vpcf", "particles/two.vpcf"].map(|p| obj(vec![("m_ChildRef", res(p))])).to_vec())));
        let mut all = Arc::try_unwrap(files(parent)).ok().unwrap();
        for (name, point) in [("one", 1), ("two", 2)] {
            all.0.insert(format!("particles/{name}.vpcf_c"), effect(sized(point)));
        }
        Arc::new(all)
    }

    #[test]
    fn a_skin_counts_only_for_what_keeps_its_own_material() {
        assert_eq!([skin_left(true, false), skin_left(true, true), skin_left(false, false)], [Some(FIRST_SKIN), None, None]);
    }

    #[test]
    fn a_model_that_may_keep_its_materials_wears_the_first_skin() {
        let (number, literal) = (Some(Value::Int(2)), Some(Value::FloatInput(s2_particle::typed::FloatInput::literal(2.0))));
        assert_eq!([&number, &literal, &None].map(|s| skin_of(s, true)), [(2, false), (2, false), (0, false)]);
        assert_eq!([&number, &literal, &None].map(|s| skin_of(s, false)), [(0, false); 3]);
    }

    #[test]
    fn a_surface_says_what_was_not_compared() {
        let of = |ints: &[(&str, i64)], in_turn| {
            let m = material("pbr.vfx", ints, &[("g_tDetail", GLOW)]);
            let surface = Paint::read("m", &m, |_| Some(0)).unwrap().1;
            uncompared(|| [&surface].into_iter(), in_turn).collect::<Vec<_>>()
        };
        let npr = ("F_USE_NPR_LIGHTING", 1);
        assert_eq!(of(&[], false), Vec::<&str>::new());
        assert_eq!([of(&[npr], false), of(&[npr], true)], [vec![OUTLINE], vec![OUTLINE_IN_TURN]]);
        let solid = ("F_SOLID_COLOR_OUTLINE", 1);
        assert_eq!([of(&[npr, solid], false), of(&[npr, solid], true)], [vec![SOLID_OUTLINE], vec![OUTLINE_IN_TURN]]);
        assert_eq!(of(&[("F_DETAIL", 1), ("F_JITTER_VERTICES", 1)], false), [DETAILS, SHAKES]);
    }

    #[test]
    fn a_part_plays_where_the_one_above_puts_it() {
        let open = |path: &str, part: &[usize]| Joint::open_part(path, part, family(), Some(Tables::stand_in()), None, Role::default());
        let known = |i: &JointInfo| i.points.iter().map(|p| (p.point, p.from)).collect::<Vec<_>>();
        assert_eq!(known(&open("particles/one.vpcf_c", &[]).unwrap().info), [(1, Origin::Open)]);
        assert_eq!(known(&open(PATH, &[]).unwrap().info), [(1, Origin::File), (2, Origin::Open)]);
        let mut j = open(PATH, &[0]).unwrap();
        assert_eq!((known(&j.info), j.info.members.len()), (vec![(1, Origin::File)], 3), "what only its brother reads does not count");
        assert_eq!(j.info.renderers.iter().map(|r| r.system).collect::<Vec<_>>(), [1]);
        let session = j.play().unwrap().unwrap();
        let p = j.info.probe.as_ref().unwrap();
        assert_eq!((p.most_alive, p.most_drawn), (1, 1), "the others play unseen");
        let frame = &crate::testutil::read(&session.frames(3, 1).unwrap()).1[0];
        assert_eq!((&frame.batches[..], &frame.sizes[..]), (&[(j.info.renderers[0].index as u32, 1)][..], &[12.0][..]));
        assert!(open(PATH, &[4]).is_err());
    }
}
