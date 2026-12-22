//! Opening an effect: what it is made of, and what the preview can show of it.

use std::sync::Arc;

use s2_particle::ParticleFile;

use crate::info::{Child, EffectInfo, Part, PartState, Renderer, Table, TableState, Texture, TextureUse};
use crate::session::Session;
use crate::sim::{Drawer, Program, Sheets, Tables};
use crate::{compiled, points, texture, Files};

/// What the engine draws for an entry that names no texture.
const PLAIN_SPRITE: &str = "materials/particle/base_sprite.vtex";
/// The base and four layers.
const MAX_TEXTURES: usize = 5;

/// An opened effect; [`Effect::play`] runs it.
pub struct Effect {
    pub info: EffectInfo,
    program: Program,
    tables: Option<Tables>,
    sheets: Sheets,
    files: Arc<dyn Files>,
}

impl Effect {
    /// Reads `path`. Without `tables` the effect is only described; `why` says why there are none.
    pub fn open(path: &str, files: Arc<dyn Files>, tables: Option<Tables>, why: Option<String>) -> Result<Effect, String> {
        let bytes = files.read(path)?;
        let file = ParticleFile::read(&bytes).map_err(|e| format!("{path} cannot be read: {e}"))?;
        let program = Program::build(&file).map_err(|e| format!("{path} cannot be run: {e}"))?;
        let mut textures = Textures { files: &*files, list: Vec::new(), rows: Vec::new() };
        let mut lists = program.lists();
        let mut renderers = Vec::new();
        let mut sheets = Sheets::new();
        for d in program.drawers() {
            let mut reasons = Vec::new();
            let r = renderer(&d, &mut textures, &mut reasons);
            let rows = r.textures.first().and_then(|t| textures.rows.get(t.texture?)).copied().unwrap_or(0);
            if rows > 0 {
                sheets.insert(d.index, (0..rows).collect());
            }
            renderers.push(r);
            // The renderers are the last list.
            if let Some(p) = lists.last_mut().and_then(|l| l.parts.get_mut(d.index)) {
                add_reasons(p, reasons);
            }
        }
        if let Some(l) = lists.last_mut() {
            mark_undrawn(&mut l.parts, |i| renderers.iter().any(|r| r.index == i));
        }
        let children: Vec<Child> = file.system().children().iter().map(|c| child(c, &*files)).collect();
        let state = tables.as_ref().map_or(TableState::Missing, Tables::state);
        let active = || lists.iter().flat_map(|l| &l.parts).filter(|p| p.state != PartState::Off);
        let whole = children.iter().all(|c| c.disabled);
        let system = program.system();
        let points = points::read(&file);
        let exact = state == TableState::Verified && whole && points.is_empty() && system.is_empty() && active().all(|p| p.state == PartState::Exact);
        let info = EffectInfo {
            path: path.to_owned(),
            table: Table { state, why },
            exact,
            lists,
            system,
            children,
            points,
            textures: textures.list,
            renderers,
            max_particles: program.max_particles(),
            probe: None,
        };
        Ok(Effect { info, program, tables, sheets, files })
    }

    /// Starts it on its own thread and notes what its first seconds show. `None` without random numbers.
    pub fn play(&mut self) -> Result<Option<Session>, String> {
        let Some(tables) = self.tables.clone() else { return Ok(None) };
        let names = self.info.textures.iter().map(|t| t.name.clone()).collect();
        let (session, probe) = Session::start(self.program.clone(), tables, self.sheets.clone(), Arc::clone(&self.files), names)?;
        // The light of a map is not there.
        self.info.exact &= !probe.lit;
        self.info.probe = Some(probe);
        Ok(Some(session))
    }
}

/// A renderer that runs is still not seen when the page has no way to draw it.
pub(crate) fn mark_undrawn(parts: &mut [Part], drawn: impl Fn(usize) -> bool) {
    for (_, p) in parts.iter_mut().enumerate().filter(|(i, _)| !drawn(*i)) {
        if matches!(p.state, PartState::Exact | PartState::About) {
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

fn child(c: &s2_particle::Child<'_>, files: &dyn Files) -> Child {
    let path = c.name().filter(|n| !n.is_empty()).map(compiled).unwrap_or_default();
    Child {
        found: !path.is_empty() && files.has(&path),
        path,
        disabled: c.get("m_bDisableChild").and_then(|n| n.as_bool()).unwrap_or(false),
        end_cap: c.end_cap(),
        delay: c.delay(),
    }
}

/// Every texture of the effect, once each.
struct Textures<'a> {
    files: &'a dyn Files,
    list: Vec<Texture>,
    /// Sequences in the sheet of each.
    rows: Vec<i32>,
}

impl Textures<'_> {
    fn index(&mut self, name: &str) -> usize {
        let name = compiled(name);
        if let Some(i) = self.list.iter().position(|t| t.name == name) {
            return i;
        }
        let read = self.files.read(&name).and_then(|b| texture::check(&b));
        self.rows.push(*read.as_ref().unwrap_or(&0));
        let error = read.err();
        self.list.push(Texture { name, error });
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
        let name = match &t.name {
            _ if t.kind > 1 => None,
            None if d.gradient => None,
            None => Some(PLAIN_SPRITE),
            Some(n) => Some(n.as_str()),
        };
        let mut texture = name.map(|n| textures.index(n));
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
