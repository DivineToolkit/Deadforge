//! Opening an effect: what it is made of, and what the preview can show of it.

use std::sync::Arc;

use s2_particle::snapshot::Snapshot;
use s2_particle::typed::{FloatSource, Value};
use s2_particle::{Entry, List, ParticleFile};

use crate::body::Body;
use crate::driving::Use;
use crate::info::{
    Child, Counts, EffectInfo, JointInfo, Lowered, Member, Origin, Part, PartList, PartState, PointUse, Probe, Renderer, Table, TableState, Texture, TextureUse,
};
use crate::session::{Session, Stand, System};
use crate::sim::{factors, Drawer, Program, Row, Sheets, Source, Start, Tables, Whole};
use crate::{compiled, points, settings, texture, Files};

/// What the engine draws for an entry that names no texture.
const PLAIN_SPRITE: &str = "materials/particle/base_sprite.vtex";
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

/// Whether a hero makes a difference, and what is then not as in the game.
fn on_hero(stand: &Stand, begins: &[Start], points: &[PointUse], asks: &mut Vec<String>) -> bool {
    let read = |s: &Start| s.point == 0 || points.iter().any(|p| p.point == s.point as i64);
    let looks = !stand.points.is_empty();
    let on = looks || begins.iter().any(|s| s.on_hero && read(s));
    match &stand.hero {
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
    pictures: Vec<Picture>,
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

fn snapshot(path: &str, files: &dyn Files) -> Option<Snapshot> {
    Snapshot::read(&files.read(path).ok()?).ok()
}

/// `number` is the system's place among those that play together, `first` what its renderers' numbers begin with.
fn open(file: &ParticleFile, program: &Program, textures: &mut Textures<'_>, number: usize, first: usize) -> Opened {
    let mut lists = program.lists(file);
    let now = up_to_date(file);
    let mut renderers = Vec::new();
    let mut sheets = Sheets::new();
    for d in program.drawers() {
        let mut faults = Vec::new();
        let r = renderer(&d, textures, &mut faults);
        let rows = r.textures.first().and_then(|t| textures.list.get(t.texture?)).map_or(0, |t| t.sequences as i32);
        if rows > 0 {
            sheets.insert(d.index, (0..rows).collect());
        }
        // The renderers are the last list.
        if let Some(p) = lists.last_mut().and_then(|l| l.parts.iter_mut().find(|p| p.index == d.index)) {
            faults.into_iter().for_each(|f| lower(p, PartState::About, f));
            judge_drawing(p, &d, program);
        }
        let glow = matches!(stored(&now, d.index, GLOW_ONLY), Some(Value::Bool(true)));
        let lit = r.blend != "mod2x" && is_lit(&now, d.index);
        renderers.push(Renderer { index: first + r.index, system: number, lit, glow, ..r });
    }
    if let Some(l) = lists.last_mut() {
        mark_undrawn(&mut l.parts, |i| renderers.iter().any(|r| r.index == first + i));
    }
    Opened { system: System { sheets, first }, lists, renderers }
}

impl Effect {
    /// Reads `path`. Without `tables` the effect is only described; `why` says why there are none.
    pub fn open(path: &str, files: Arc<dyn Files>, tables: Option<Tables>, why: Option<String>, role: Role<'_>) -> Result<Effect, String> {
        let mut textures = Textures { files: &*files, list: Vec::new(), pictures: Vec::new() };
        let file = read(path, &*files)?;
        let program = Program::build(&file).map_err(|e| format!("{path} cannot be run: {e}"))?.with_snapshot(|path| snapshot(path, &*files));
        let Opened { system, mut lists, renderers } = open(&file, &program, &mut textures, 0, 0);
        add_settings(&file, &mut lists);
        let children: Vec<Child> = file.system().children().iter().map(|c| child(c, &*files)).collect();
        let state = tables.as_ref().map_or(TableState::Missing, Tables::state);
        let mut active = lists.iter().flat_map(|l| &l.parts).filter(|p| p.state != PartState::Off);
        let whole = children.iter().all(|c| c.disabled);
        let mut asks = program.system();
        let mut begins = program.starts(role.configuration(), role.on);
        let mut points = points::of(&file, &program).begin(&begins, Origin::File).needed();
        let mut stand = points::stand(&begins, points::followers(&program));
        if let Some(by) = role.by {
            points::drive(points.iter_mut().chain([&mut stand]), &mut begins, by);
        }
        let hero = role.stand(points::heroes(&program), &begins);
        let on_hero = on_hero(&hero, &begins, &points, &mut asks);
        let exact = state == TableState::Verified && whole && points.is_empty() && asks.is_empty() && active.all(|p| p.state == PartState::Exact);
        let Textures { list, pictures, .. } = textures;
        let info = EffectInfo {
            path: path.to_owned(),
            table: Table { state, why },
            exact,
            lists,
            system: asks,
            children,
            points,
            stand,
            on_hero,
            textures: list,
            renderers,
            max_particles: program.max_particles(),
            probe: None,
        };
        let source = Source::One { file: Box::new(file), program };
        Ok(Effect { info, source: Some((source, system)), begins, stand: hero, tables, files, pictures })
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
        let pictures = std::mem::take(&mut self.pictures);
        let (session, mut probe) =
            Session::start(source, vec![system], tables, std::mem::take(&mut self.begins), std::mem::take(&mut self.stand), Arc::clone(&self.files), pictures)?;
        settle(&mut self.info.exact, &mut probe, &self.info.renderers);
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
    pictures: Vec<Picture>,
}

impl Joint {
    pub fn open(path: &str, files: Arc<dyn Files>, tables: Option<Tables>, why: Option<String>, role: Role<'_>) -> Result<Joint, String> {
        // Says why, when the effect itself cannot be read.
        read(path, &*files)?;
        let whole = Whole::load(path, |path| read(path, &*files).ok(), |path| snapshot(path, &*files))?;
        let mut textures = Textures { files: &*files, list: Vec::new(), pictures: Vec::new() };
        let mut points = points::Points::default();
        let (mut systems, mut members, mut renderers) = (Vec::new(), Vec::<Member>::new(), Vec::<Renderer>::new());
        let (mut counts, mut asks, mut lowered) = (Counts::default(), Vec::new(), Vec::new());
        // What each system or one above it sets of points.
        let mut placed = Vec::<points::Parts>::new();
        let mut begins = whole.starts(role.configuration(), role.on);
        let (mut followers, mut heroes) = (Vec::new(), Vec::new());
        for (i, s) in whole.systems().into_iter().enumerate() {
            let file = whole.file(&s.path).ok_or("A system of this effect has no file.")?;
            // A renderer's number is its place in the file, so a list with holes needs more room.
            let first = renderers.iter().map(|r| r.index + 1).max().unwrap_or(0);
            let o = open(file, &s.program, &mut textures, i, first);
            // The game places points as the first file says and looks into no other.
            let own = points::of(file, &s.program).begin(&s.program.starts(role.configuration(), role.on), Origin::Child);
            followers.extend(points::followers(&s.program));
            heroes.extend(points::heroes(&s.program));
            let above = s.parent.and_then(|p| Some((placed.get(p)?, members.get(p)?)));
            let mut known = above.map(|(p, _)| p.clone()).unwrap_or_default();
            points::add_parts(&mut known, own.places.clone().into_iter().chain(whole.given(i)));
            let place = above.map(|(_, m)| m.place.iter().copied().chain([s.child]).collect()).unwrap_or_default();
            own.beyond(&known).into_iter().for_each(|p| points.merge(p));
            placed.push(known);
            counts.add(&Counts::of(&o.lists));
            why_lowered(&o.lists, &mut lowered);
            asks.extend(s.asks);
            members.push(Member { path: s.path, place, delay: s.delay, at_end: s.at_end });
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
            points::drive(points.iter_mut().chain([&mut stand]), &mut begins, by);
        }
        let hero = role.stand(heroes.into_iter(), &begins);
        let on_hero = on_hero(&hero, &begins, &points, &mut asks);
        let state = tables.as_ref().map_or(TableState::Missing, Tables::state);
        let checked = counts.about + counts.unsure + counts.missing == 0;
        let unproven = order_of_systems(&renderers);
        let info = JointInfo {
            table: Table { state, why },
            exact: whole.is_exact() && asks.is_empty() && checked && unproven.is_empty() && state == TableState::Verified && points.is_empty(),
            members,
            counts,
            lowered,
            unproven,
            missing: whole.missing(),
            system: asks,
            stand,
            on_hero,
            textures: textures.list,
            renderers,
            probe: None,
            points,
        };
        let pictures = textures.pictures;
        Ok(Joint { info, source: Some((Source::All(whole), systems)), begins, stand: hero, tables, files, pictures })
    }

    /// Like [`Effect::play`].
    pub fn play(&mut self) -> Result<Option<Session>, String> {
        let (Some(tables), Some((source, systems))) = (self.tables.clone(), self.source.take()) else { return Ok(None) };
        let pictures = std::mem::take(&mut self.pictures);
        let (session, mut probe) =
            Session::start(source, systems, tables, std::mem::take(&mut self.begins), std::mem::take(&mut self.stand), Arc::clone(&self.files), pictures)?;
        settle(&mut self.info.exact, &mut probe, &self.info.renderers);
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

/// Several systems over each other: the trace says which begins, not that it holds in the main view.
fn order_of_systems(renderers: &[Renderer]) -> Vec<String> {
    let first = renderers.first().map(|r| r.system);
    let several = renderers.iter().any(|r| Some(r.system) != first);
    let matters = several && renderers.iter().any(|r| !ANY_ORDER.contains(&r.blend));
    let reason = "Several of its systems draw, and which one lies over the others is worked out from the game's code, not proven.";
    if matters {
        vec![reason.into()]
    } else {
        Vec::new()
    }
}

/// The light of a map is not there, and what the game draws without a number was not looked at.
pub(crate) fn settle(exact: &mut bool, probe: &mut Probe, renderers: &[Renderer]) {
    probe.lit = renderers.iter().any(|r| r.lit);
    *exact &= !probe.lit && !probe.broken;
}

/// `file` as the engine reads it.
fn up_to_date(file: &ParticleFile) -> ParticleFile {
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
fn stored(file: &ParticleFile, index: usize, field: &str) -> Option<Value> {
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

/// A renderer that runs is still not seen when the page has no way to draw it.
pub(crate) fn mark_undrawn(parts: &mut [Part], drawn: impl Fn(usize) -> bool) {
    for p in parts.iter_mut().filter(|p| !drawn(p.index)) {
        if matches!(p.state, PartState::Exact | PartState::About | PartState::Unsure) {
            p.state = PartState::Missing;
            p.reasons = vec!["the preview does not draw this yet".into()];
        }
    }
}

fn lower(p: &mut Part, to: PartState, reason: String) {
    if matches!((p.state, to), (PartState::Exact, _) | (PartState::Unsure, PartState::About)) {
        p.state = to;
    }
    p.reasons.push(reason);
}

/// Blends whose result does not depend on what is drawn first.
const ANY_ORDER: [&str; 2] = ["add", "lighten"];

/// Drawn into the glow round bright things and nowhere else.
const GLOW_ONLY: &str = "m_bOnlyRenderInEffectsBloomPass";
/// Where the values of a particle begin that are random.
const RANDOM: u8 = 10;

/// Names what the page's own drawing does otherwise than the game, or by a rule that is not proven.
pub(crate) fn judge_drawing(p: &mut Part, d: &Drawer, program: &Program) {
    let all = p.reasons.len();
    p.reasons.retain(|r| !r.contains(GLOW_ONLY));
    if p.reasons.len() < all {
        if p.reasons.is_empty() && p.state == PartState::About {
            p.state = PartState::Exact;
        }
        lower(p, PartState::Unsure, "it is seen only as a glow: how the game brings it there is likely, not proven".into());
    }
    if d.is_feathered() {
        lower(p, PartState::About, "soft edges where it touches the world are not drawn".into());
    }
    let textures = &d.settings.textures;
    if textures.len() > MAX_TEXTURES {
        lower(p, PartState::About, format!("only the first {MAX_TEXTURES} of its {} textures are drawn", textures.len()));
    }
    if textures.iter().skip(1).any(|t| factors(t).iter().any(|by| *by >= RANDOM)) {
        lower(p, PartState::About, "a random value of a texture above the first is dealt otherwise than in the game".into());
    }
    for t in textures.iter().filter(|t| t.kind > LAST_KIND) {
        lower(p, PartState::About, format!("a texture of kind {} is not drawn", t.kind));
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

/// The last kind of texture entry that the page draws.
const LAST_KIND: i64 = 4;

fn renderer(d: &Drawer, textures: &mut Textures<'_>, faults: &mut Vec<String>) -> Renderer {
    let s = &d.settings;
    let uses = s.textures.iter().map(|t| {
        let mut texture = match (&t.gradient, &t.name) {
            _ if t.kind > LAST_KIND => None,
            (Some(row), _) => Some(textures.gradient(row)),
            (None, name) => Some(textures.index(name.as_deref().unwrap_or(PLAIN_SPRITE))),
        };
        if let Some(t) = texture.and_then(|i| textures.list.get(i)) {
            if let Some(e) = &t.error {
                faults.push(format!("its texture {} is not drawn: {e}", t.name));
                texture = None;
            }
        }
        TextureUse { texture, kind: t.kind, channels: t.channels, blend_mode: t.blend_mode, scatter: t.randomize_offsets, clamp: t.clamp_uvs, by: factors(t) }
    });
    let textures = uses.collect();
    Renderer {
        index: d.index,
        system: 0,
        blend: d.blend(),
        orientation: d.orientation(),
        sorted: d.is_sorted(),
        gamma_colors: s.gamma_correct_colors,
        lit: false,
        glow: false,
        cut: d.cut(),
        strip: d.strip,
        animation_rate: s.animation_rate,
        animate_in_fps: s.animate_in_fps,
        blend_frames: s.blend_frames,
        fade_dot: [s.start_fade_dot, s.end_fade_dot],
        textures,
    }
}
