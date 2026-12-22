//! What the page is told about an effect. `src/effects/info.ts` holds the same shapes.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartState {
    /// Runs as in the game.
    Exact,
    /// Runs, with the differences named.
    About,
    /// Does not run; the rest does.
    Missing,
    /// The game does not run it either; the reason says why.
    Off,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    pub class: String,
    pub state: PartState,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartList {
    pub name: &'static str,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Child {
    pub path: String,
    pub found: bool,
    pub disabled: bool,
    pub end_cap: bool,
    pub delay: f64,
}

/// One texture entry of a renderer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextureUse {
    /// Index into [`EffectInfo::textures`]; `None` draws nothing for this entry.
    pub texture: Option<usize>,
    pub channels: i64,
    pub blend_mode: i64,
    pub scatter: bool,
    pub clamp: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Renderer {
    pub index: usize,
    pub blend: &'static str,
    pub orientation: u8,
    /// Far to near, else as stored.
    pub sorted: bool,
    pub gamma_colors: bool,
    pub animation_rate: f32,
    pub animate_in_fps: bool,
    pub blend_frames: bool,
    pub fade_dot: [f32; 2],
    pub textures: Vec<TextureUse>,
}

/// Whether the random numbers are the game's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TableState {
    /// The numbers the rules were checked with.
    Verified,
    /// The game's, after an update changed them.
    NewBuild,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Table {
    pub state: TableState,
    pub why: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Texture {
    pub name: String,
    pub error: Option<String>,
}

/// What the first seconds of an effect show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Probe {
    /// Seconds after which nothing lives or comes any more.
    pub ends: Option<f32>,
    pub most_alive: usize,
    pub most_drawn: usize,
    /// Inches from the centre to the farthest edge of a sprite.
    pub reach: f32,
    /// Inches from which the whole effect is seen and nothing is faded for being near.
    pub distance: f32,
    /// A sprite is lit by the map in the game.
    pub lit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EffectInfo {
    pub path: String,
    pub table: Table,
    /// Every part, picture and child runs as in the game, with the game's checked numbers.
    pub exact: bool,
    pub lists: Vec<PartList>,
    /// What the system itself asks for and does not get.
    pub system: Vec<String>,
    pub children: Vec<Child>,
    /// Control points past 0 it reads. The game sets them; here they are zero.
    pub points: Vec<i64>,
    pub textures: Vec<Texture>,
    pub renderers: Vec<Renderer>,
    pub max_particles: usize,
    /// `None` when it does not play.
    pub probe: Option<Probe>,
}
