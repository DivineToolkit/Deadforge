//! The simulation crate behind the few calls the rest needs; nothing else names it.

use std::collections::BTreeMap;
use std::sync::Arc;

use s2_particle::{List, ParticleFile};
use s2_particle_sim as engine;
use s2_particle_sim::draw::{BlendMode, DrawList, Feathering, Orientation, RendererSettings, Sort, SpriteBatch, SpriteSettings};

use crate::info::{Part, PartList, PartState, TableState};
use crate::packet::{put_f32s, put_u32, PARAMS};

/// The engine's random numbers and noise.
#[derive(Clone)]
pub struct Tables {
    tables: Arc<engine::Tables>,
    state: TableState,
}

impl Tables {
    /// From the bytes of the installed game's `particles.dll`.
    pub fn from_game(dll: &[u8]) -> Result<Tables, String> {
        let tables = engine::Tables::from_particles_dll(dll).map_err(|e| e.to_string())?;
        let checked = [tables.random_source(), tables.noise_source()].iter().all(|s| *s == engine::Source::Verified);
        Ok(Tables { tables: Arc::new(tables), state: if checked { TableState::Verified } else { TableState::NewBuild } })
    }

    /// Other numbers with the same spread, for a creator who wants to play without the game's.
    pub fn stand_in() -> Tables {
        Tables { tables: Arc::new(engine::Tables::substitute()), state: TableState::Missing }
    }

    pub(crate) fn state(&self) -> TableState {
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
    /// An empty texture name stands for a gradient.
    pub gradient: bool,
}

impl Program {
    pub fn build(file: &ParticleFile) -> Result<Program, String> {
        engine::Program::build(file).map(|p| Program(Arc::new(p))).map_err(|e| e.to_string())
    }

    pub fn max_particles(&self) -> usize {
        self.0.definition().max_particles
    }

    /// The seven lists of the file with how each function runs.
    pub fn lists(&self) -> Vec<PartList> {
        let functions = &self.0.report().functions;
        let part = |f: &engine::FunctionReport| {
            let (state, reasons) = match &f.state {
                engine::State::Implemented => (PartState::Exact, Vec::new()),
                engine::State::Approximate(r) => (PartState::About, r.iter().map(reason).collect()),
                engine::State::Missing(r @ engine::Reason::Dropped) => (PartState::Off, vec![reason(r)]),
                engine::State::Missing(r) => (PartState::Missing, vec![reason(r)]),
            };
            let (state, reasons) = if f.disabled { (PartState::Off, vec!["it is turned off in the file".into()]) } else { (state, reasons) };
            Part { class: f.class.clone(), state, reasons }
        };
        let of = |l: List| functions.iter().filter(move |f| f.path.to_string().starts_with(&format!("{}[", l.key())));
        List::ALL.into_iter().map(|l| PartList { name: name(l), parts: of(l).map(part).collect() }).collect()
    }

    /// What the system asks for beyond its functions. The page lists children on their own.
    pub fn system(&self) -> Vec<String> {
        let children = |r: &&engine::Reason| matches!(r, engine::Reason::Field { field } if field == "m_Children");
        self.0.report().system.iter().filter(|r| !children(r)).map(reason).collect()
    }

    pub fn drawers(&self) -> Vec<Drawer> {
        let gradient = |index: usize| {
            let path = format!("{}[{index}]", List::Renderers.key());
            self.0.report().functions.iter().any(|f| match &f.state {
                engine::State::Approximate(r) if f.path.to_string() == path => r.iter().any(|r| r.to_string().contains("m_bReplaceTextureWithGradient")),
                _ => false,
            })
        };
        let drawer = |(index, settings)| match settings {
            RendererSettings::Sprite(settings) => Some(Drawer { index, settings, gradient: gradient(index) }),
            _ => None,
        };
        self.0.renderers().filter_map(drawer).collect()
    }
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
}

/// For renderers whose texture has a sheet: the row of each sequence number.
pub(crate) type Sheets = BTreeMap<usize, Vec<i32>>;

impl Play {
    pub fn new(program: &Program, tables: &Tables, cast: Cast) -> Result<Play, String> {
        let options = match cast {
            Cast::Game(n) => engine::Options::unseeded(n),
            Cast::Seeded(n) => engine::Options::seeded(n),
        };
        engine::Sim::new(program.0.clone(), tables.tables.clone(), options).map(Play).map_err(|e| e.to_string())
    }

    pub fn step(&mut self, dt: f32) {
        self.0.step(dt);
    }

    pub fn seconds(&self) -> f32 {
        self.0.time().target
    }

    pub fn alive(&self) -> usize {
        self.0.count()
    }

    pub fn is_finished(&self) -> bool {
        self.0.finished()
    }

    pub fn draw(&self, out: &mut Drawn) {
        self.0.draw(&mut out.list);
        for b in &mut out.list.sprites {
            if let Some(rows) = out.sheets.get(&b.renderer) {
                b.map_sequences(rows);
            }
        }
    }
}

impl Drawn {
    pub fn new(sheets: Sheets) -> Drawn {
        Drawn { list: DrawList::default(), sheets }
    }

    /// Appends every batch and returns how many.
    pub fn write(&self, out: &mut Vec<u8>) -> usize {
        self.list.sprites.iter().for_each(|b| write_batch(b, out));
        self.list.sprites.len()
    }

    /// Calls `each` with every sprite's distance from the centre to its far edge, its radius, and its batch's start fade size.
    pub fn measure(&self, mut each: impl FnMut(f32, f32, f32)) {
        for b in &self.list.sprites {
            for r in b.records.iter().filter(|r| r.color[3] > 0 && (r.radius > 0.0 || b.params.min_size > 0.0)) {
                let [x, y, z] = r.position;
                each((x * x + y * y + z * z).sqrt() + r.radius, r.radius, b.params.start_fade_size);
            }
        }
    }

    #[cfg(test)]
    pub fn sequences(&self) -> Vec<f32> {
        self.list.sprites.iter().flat_map(|b| b.records.iter().map(|r| r.sequence)).collect()
    }

    pub fn is_lit(&self) -> bool {
        self.list.sprites.iter().any(|b| b.params.diffuse != 0.0)
    }
}

fn write_batch(b: &SpriteBatch, out: &mut Vec<u8>) {
    [b.renderer, b.textures.len(), b.records.len()].into_iter().for_each(|v| put_u32(out, v as u32));
    let p = &b.params;
    let values: [f32; PARAMS] = [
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
    ];
    put_f32s(out, &values);
    for t in &b.textures {
        put_f32s(out, &[t.blend, t.scale[0], t.scale[1], t.offset[0], t.offset[1], t.rotation, t.zoom, t.distortion]);
    }
    b.write(out);
}

#[cfg(test)]
mod tests {
    use s2_particle_sim::draw::{SpriteParams, SpriteRecord, TextureParams};

    use super::*;
    use crate::packet::Frames;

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
        let batch = SpriteBatch { renderer: 3, params, textures: vec![texture], records: vec![record(1), record(2)] };
        let drawn = Drawn { list: DrawList { sprites: vec![batch] }, sheets: Sheets::new() };
        let mut f = Frames::new(7);
        f.add(0, 0.0, 0, false, |_| 0);
        f.add(1, 0.5, 2, true, |o| drawn.write(o));
        let bytes = f.finish();
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/packet-v1.bin");
        if std::env::var_os("DL_EFFECT_WRITE").is_some() {
            std::fs::create_dir_all(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures")).unwrap();
            std::fs::write(path, &bytes).unwrap();
        }
        assert_eq!(std::fs::read(path).unwrap(), bytes);
    }
}
