//! Opening an effect: what it is made of, and what the preview can show of it.

use std::collections::BTreeSet;
use std::sync::Arc;

use s2_particle::{Entry, List, ParticleFile};

use crate::info::{Child, EffectInfo, JointInfo, Member, Origin, Part, PartList, PartState, PointUse, Renderer, Table, TableState, Texture, TextureUse};
use crate::session::{Session, System};
use crate::sim::{Drawer, Program, Row, Sheets, Tables};
use crate::starts::{self, Start};
use crate::tree::{tree, Node};
use crate::{compiled, points, settings, texture, Files};

/// What the engine draws for an entry that names no texture.
const PLAIN_SPRITE: &str = "materials/particle/base_sprite.vtex";
/// The base and four layers.
const MAX_TEXTURES: usize = 5;

/// An opened effect; [`Effect::play`] runs it.
pub struct Effect {
    pub info: EffectInfo,
    system: Option<System>,
    begins: Vec<Start>,
    tables: Option<Tables>,
    files: Arc<dyn Files>,
    pictures: Vec<Picture>,
}

/// A file with its program and what the page draws it with.
struct Opened {
    system: System,
    lists: Vec<PartList>,
    renderers: Vec<Renderer>,
}

/// `number` is the system's place among those that play together, `first` what its renderers' numbers begin with.
fn open(path: &str, files: &dyn Files, textures: &mut Textures<'_>, number: usize, first: usize) -> Result<Opened, String> {
    let file = ParticleFile::read(&files.read(path)?).map_err(|e| format!("{path} cannot be read: {e}"))?;
    let program = Program::build(&file).map_err(|e| format!("{path} cannot be run: {e}"))?;
    let mut lists = program.lists(&file);
    let mut renderers = Vec::new();
    let mut sheets = Sheets::new();
    for d in program.drawers() {
        let mut reasons = Vec::new();
        let r = renderer(&d, textures, &mut reasons);
        let rows = r.textures.first().and_then(|t| textures.list.get(t.texture?)).map_or(0, |t| t.sequences as i32);
        if rows > 0 {
            sheets.insert(d.index, (0..rows).collect());
        }
        // The renderers are the last list.
        if let Some(p) = lists.last_mut().and_then(|l| l.parts.iter_mut().find(|p| p.index == d.index)) {
            add_reasons(p, reasons);
        }
        renderers.push(Renderer { index: first + r.index, system: number, ..r });
    }
    if let Some(l) = lists.last_mut() {
        mark_undrawn(&mut l.parts, |i| renderers.iter().any(|r| r.index == first + i));
    }
    Ok(Opened { system: System { file, program, sheets, parent: None, delay: 0.0, at_end: false, first }, lists, renderers })
}

impl Effect {
    /// Reads `path`. Without `tables` the effect is only described; `why` says why there are none.
    pub fn open(path: &str, files: Arc<dyn Files>, tables: Option<Tables>, why: Option<String>) -> Result<Effect, String> {
        let mut textures = Textures { files: &*files, list: Vec::new(), pictures: Vec::new() };
        let Opened { system, mut lists, renderers } = open(path, &*files, &mut textures, 0, 0)?;
        add_settings(&system.file, &mut lists);
        let children: Vec<Child> = system.file.system().children().iter().map(|c| child(c, &*files)).collect();
        let state = tables.as_ref().map_or(TableState::Missing, Tables::state);
        let mut active = lists.iter().flat_map(|l| &l.parts).filter(|p| p.state != PartState::Off);
        let whole = children.iter().all(|c| c.disabled);
        let asks = system.program.system();
        let begins = starts::of(&system.file);
        let points = points::of(&system.file).begin(&begins, Origin::File).needed();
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
            stand: points::stand(&begins),
            textures: list,
            renderers,
            max_particles: system.program.max_particles(),
            probe: None,
        };
        let begins = all_starts(begins, &info.points);
        Ok(Effect { info, system: Some(system), begins, tables, files, pictures })
    }

    /// Starts it on its own thread and notes what its first seconds show. `None` without random numbers, or the second
    /// time.
    pub fn play(&mut self) -> Result<Option<Session>, String> {
        let (Some(tables), Some(system)) = (self.tables.clone(), self.system.take()) else { return Ok(None) };
        let pictures = std::mem::take(&mut self.pictures);
        let (session, probe) = Session::start(vec![system], tables, std::mem::take(&mut self.begins), Arc::clone(&self.files), pictures)?;
        // The light of a map is not there, and what the game draws without a number was not looked at.
        self.info.exact &= !probe.lit && !probe.broken;
        self.info.probe = Some(probe);
        Ok(Some(session))
    }
}

/// An effect that plays with everything it starts. The toolkit does not run children inside their parent, so each system
/// is simulated on its own, begins at its delay and gets the control points of the one that started it.
pub struct Joint {
    pub info: JointInfo,
    systems: Vec<System>,
    begins: Vec<Start>,
    tables: Option<Tables>,
    files: Arc<dyn Files>,
    pictures: Vec<Picture>,
}

impl Joint {
    pub fn open(path: &str, files: Arc<dyn Files>, tables: Option<Tables>, why: Option<String>) -> Result<Joint, String> {
        let root = tree(path, &*files)?;
        let mut b = Joined {
            files: &*files,
            textures: Textures { files: &*files, list: Vec::new(), pictures: Vec::new() },
            systems: Vec::new(),
            members: Vec::new(),
            renderers: Vec::new(),
            points: points::Points::default(),
        };
        b.add(&root, None, &[], Begin { delay: 0.0, at_end: false }, &BTreeSet::new());
        let Joined { textures: Textures { list, pictures, .. }, systems, members, renderers, points, .. } = b;
        // The game places points as the first file says and looks into no other.
        let begins = systems.first().map(|s| starts::of(&s.file)).unwrap_or_default();
        let points = points.begin(&begins, Origin::File);
        let info = JointInfo {
            table: Table { state: tables.as_ref().map_or(TableState::Missing, Tables::state), why },
            members,
            points: points.reads.into_values().collect(),
            stand: points::stand(&begins),
            textures: list,
            renderers,
            probe: None,
        };
        let begins = all_starts(begins, &info.points);
        Ok(Joint { info, systems, begins, tables, files, pictures })
    }

    /// Like [`Effect::play`].
    pub fn play(&mut self) -> Result<Option<Session>, String> {
        let (Some(tables), false) = (self.tables.clone(), self.systems.is_empty()) else { return Ok(None) };
        let systems = std::mem::take(&mut self.systems);
        let pictures = std::mem::take(&mut self.pictures);
        let (session, probe) = Session::start(systems, tables, std::mem::take(&mut self.begins), Arc::clone(&self.files), pictures)?;
        self.info.probe = Some(probe);
        Ok(Some(session))
    }
}

struct Joined<'a> {
    files: &'a dyn Files,
    textures: Textures<'a>,
    systems: Vec<System>,
    members: Vec<Member>,
    renderers: Vec<Renderer>,
    /// What the systems read that neither they nor those above them place.
    points: points::Points,
}

/// When a system begins: seconds after the effect does, or after it is told to end.
#[derive(Clone, Copy)]
struct Begin {
    delay: f32,
    at_end: bool,
}

impl Joined<'_> {
    fn add(&mut self, node: &Node, parent: Option<usize>, place: &[usize], begin: Begin, placed: &BTreeSet<i64>) {
        let number = self.systems.len();
        // A renderer's number is its place in the file, so a list with holes needs more room.
        let first = self.renderers.iter().map(|r| r.index + 1).max().unwrap_or(0);
        let Ok(o) = open(&node.at.path, self.files, &mut self.textures, number, first) else { return };
        let own = points::of(&o.system.file).begin(&starts::of(&o.system.file), Origin::Child);
        let placed: BTreeSet<i64> = placed.union(&own.places).copied().collect();
        for p in own.reads.into_values().filter(|p| !placed.contains(&p.point)) {
            self.points.merge(p);
        }
        let at_end = node.at.end_cap && parent.is_some();
        self.systems.push(System { parent, delay: begin.delay, at_end, ..o.system });
        self.members.push(Member { path: node.at.path.clone(), place: place.to_vec(), delay: begin.delay, at_end: begin.at_end });
        self.renderers.extend(o.renderers);
        for (i, c) in node.children.iter().enumerate() {
            // One for the end below another one never starts.
            if !c.at.found || c.at.disabled || (c.at.end_cap && begin.at_end) {
                continue;
            }
            let place: Vec<usize> = place.iter().copied().chain([i]).collect();
            // The end sets its clock to 0, whatever its delay.
            let delay = if c.at.end_cap { 0.0 } else { begin.delay + c.at.delay.max(0.0) as f32 };
            self.add(c, Some(number), &place, Begin { delay, at_end: begin.at_end || c.at.end_cap }, &placed);
        }
    }
}

/// The points the file places, and a place for those it reads without.
fn all_starts(mut begins: Vec<Start>, points: &[PointUse]) -> Vec<Start> {
    for p in points.iter().filter(|p| p.from != Origin::File) {
        begins.extend(usize::try_from(p.point).map(|point| Start { point, at: p.start, angles: [0.0; 3], attach: None }));
    }
    begins
}

/// Reads the fields as the engine does: after it has brought the file up to date.
fn add_settings(file: &ParticleFile, lists: &mut [PartList]) {
    let mut now = file.clone();
    let file = if now.upgrade().is_ok() { &now } else { file };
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

fn add_reasons(p: &mut Part, reasons: Vec<String>) {
    if !reasons.is_empty() && p.state == PartState::Exact {
        p.state = PartState::About;
    }
    p.reasons.extend(reasons);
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

fn renderer(d: &Drawer, textures: &mut Textures<'_>, reasons: &mut Vec<String>) -> Renderer {
    let s = &d.settings;
    if d.is_feathered() {
        reasons.push("soft edges where it touches the world are not drawn".into());
    }
    if s.textures.len() > MAX_TEXTURES {
        reasons.push(format!("only the first {MAX_TEXTURES} of its {} textures are drawn", s.textures.len()));
    }
    let uses = s.textures.iter().map(|t| {
        // Types past the zoom do not simply lay their picture over the others.
        let mut texture = match (&t.gradient, &t.name) {
            _ if t.kind > 1 => None,
            (Some(row), _) => Some(textures.gradient(row)),
            (None, name) => Some(textures.index(name.as_deref().unwrap_or(PLAIN_SPRITE))),
        };
        if let Some(t) = texture.and_then(|i| textures.list.get(i)) {
            if let Some(e) = &t.error {
                reasons.push(format!("its texture {} is not drawn: {e}", t.name));
                texture = None;
            }
        }
        TextureUse { texture, channels: t.channels, blend_mode: t.blend_mode, scatter: t.randomize_offsets, clamp: t.clamp_uvs }
    });
    let textures = uses.collect();
    Renderer {
        index: d.index,
        system: 0,
        blend: d.blend(),
        orientation: d.orientation(),
        sorted: d.is_sorted(),
        gamma_colors: s.gamma_correct_colors,
        animation_rate: s.animation_rate,
        animate_in_fps: s.animate_in_fps,
        blend_frames: s.blend_frames,
        fade_dot: [s.start_fade_dot, s.end_fade_dot],
        textures,
    }
}
