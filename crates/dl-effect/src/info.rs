//! What the page is told about an effect. `src/effects/info.ts` holds the same shapes.

use serde::Serialize;

use crate::order::{Features, Flags};
pub use crate::settings::{Setting, Shown};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartState {
    /// Runs as in the game.
    Exact,
    /// Runs, with the differences named.
    About,
    /// Runs, by a rule that nobody proved.
    Unsure,
    /// Does not run; the rest does.
    Missing,
    /// The game does not run it either; the reason says why.
    Off,
}

/// When a part runs, seen from the moment the effect is told to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Runs {
    Always,
    Before,
    After,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    /// Position in the file's list.
    pub index: usize,
    pub class: String,
    pub state: PartState,
    pub reasons: Vec<String>,
    pub runs: Runs,
    pub settings: Vec<Setting>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartList {
    /// The member of the file that holds the list.
    pub key: &'static str,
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
    /// 1 grows, 2 is a table of colours, 3 bends the entry before it, 4 does both 1 and 3.
    pub kind: i64,
    pub channels: i64,
    pub blend_mode: i64,
    pub scatter: bool,
    pub clamp: bool,
    /// Which value of the particle multiplies strength, scale, offset u and v, rotation, zoom and bend; 0 is none.
    pub by: [u8; 7],
    /// What the particle's random number is multiplied with for each of these, for the rate of a sheet, and for `scatter`.
    pub seeds: [f32; 10],
}

/// A map of normals: it bends the light on a sprite.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Relief {
    /// Index into [`EffectInfo::textures`].
    pub texture: usize,
    pub strength: f32,
}

/// Between two frames of a sheet it moves the first two textures.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Motion {
    /// Index into [`EffectInfo::textures`].
    pub texture: usize,
    /// How far at most, in widths and heights of the first texture, before the values of a frame.
    pub reach: [f32; 2],
}

/// It shows what is behind it, shifted by its textures; they are not seen themselves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Refract {
    /// It covers what is behind it wholly; its alpha weakens the shift.
    pub solid: bool,
}

/// A band of the texture's alpha in one colour; it comes in from `start0` to `start1` and goes from `end0` to `end1`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Outline {
    /// Linear.
    pub color: [f32; 3],
    pub alpha: f32,
    pub start0: f32,
    pub start1: f32,
    pub end0: f32,
    pub end1: f32,
}

/// The texture's alpha becomes a step from `end` up to `start`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct SoftEdges {
    pub start: f32,
    pub end: f32,
}

/// What the alpha of a surface does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Alpha {
    None,
    /// Nothing is drawn below a value.
    Cut,
    Blend,
}

/// A material on models and cables, without the numbers that can change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Surface {
    pub name: String,
    /// Indices into [`EffectInfo::textures`]: colour, second alpha, where the tint takes hold, where it glows, how wide its
    /// outline is, its details, where they show, where it shakes.
    pub textures: [Option<usize>; 8],
    /// Which of them lie by the second set of texture coordinates; of the colour's that is only its alpha.
    pub second_uv: [bool; 8],
    /// The mean of the colour texture, linear; contrast turns about it.
    pub mean: [f32; 3],
    pub alpha: Alpha,
    /// Adds to what lies behind it.
    pub additive: bool,
    pub both_sides: bool,
    /// It hides nothing that is drawn later.
    pub keeps_depth: bool,
    /// Its own front hides its back.
    pub depth_first: bool,
    pub lit: bool,
    pub glows: bool,
    /// How the second alpha is taken: 0 times, 1 plus, 2 minus.
    pub two_alphas: Option<i32>,
    /// The mask holds back the tint, and the colour of the particle.
    pub masks_tint: bool,
    pub masks_particle: bool,
    /// The colour of the particle comes before the tint.
    pub particle_first: bool,
    /// The colours of the vertices count.
    pub painted: bool,
    /// Contrast, saturation or brightness change it.
    pub levels: bool,
    /// How its details are taken: 0 added, 1 added to the glow, 2 times two.
    pub details: Option<i32>,
    pub outline: Option<ModelOutline>,
    pub jitter: Option<Jitter>,
    /// What the preview does not do, and the textures that are not there.
    pub left_out: Vec<String>,
}

/// A line round a model: its back, drawn a little larger.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ModelOutline {
    /// Of one colour, multiplied onto what is behind it; else a darker colour of the model in its light.
    pub solid: bool,
    /// In inches.
    pub width: f32,
    /// Of a solid one, linear.
    pub tint: [f32; 3],
    /// How much the colours of the vertices count for a solid one.
    pub painted: f32,
}

/// How a surface shakes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Jitter {
    /// By its place in the world, else by that in the model.
    pub in_world: bool,
    /// Seconds from one move to the next, and the steps of how far it goes; 0 for none.
    pub every: f32,
    pub steps: f32,
    pub added: [f32; 3],
    pub waves: [Wave; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Wave {
    pub often: [f32; 3],
    pub speed: f32,
    /// How far along x, y and z, by the wave of each axis.
    pub far: [[f32; 3]; 3],
}

/// A material that is laid on the floor.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Decal {
    pub name: String,
    /// Indices into [`EffectInfo::textures`]: colour, and where it glows.
    pub textures: [Option<usize>; 2],
    /// The picture is not turned upside down.
    pub upright: bool,
    /// Its colour is multiplied onto the floor's.
    pub multiplies: bool,
    /// How far the picture goes before it repeats, in the world; 0: as far as its box.
    pub tile: [f32; 2],
    pub left_out: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    Alpha,
    Add,
    BlendAdd,
    HalfBlendAdd,
    NegHalfBlendAdd,
    #[serde(rename = "mod2x")]
    Mod2x,
    Lighten,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Draws {
    Sprites,
    Strips,
    Models,
    Cables,
    Lights,
    Decals,
}

/// What only ropes and trails have.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Strip {
    /// The sizes of a batch bound it.
    pub limited: bool,
    pub clamp_v: bool,
    /// The texture runs over the whole rope; a trail has all of it.
    pub along: bool,
    /// The least and most straight pieces of a segment.
    pub steps: [i32; 2],
    pub step_scale: f32,
}

/// Cuts a texture by its alpha where a value of the particle says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Cut {
    pub by: u8,
    /// Another value, for how much stays above the cut; 0 is all.
    pub window: u8,
    /// What stays has no alpha of the texture, or none of the particle.
    pub opaque_texture: bool,
    pub opaque_particle: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Renderer {
    /// The number its batches carry: the position in the file's list, counted on over the systems that play together.
    pub index: usize,
    /// Which of the systems that play together it belongs to.
    pub system: usize,
    /// When its sprites are drawn among all.
    pub turn: usize,
    /// The game draws it after what cannot wait.
    #[serde(skip)]
    pub late: bool,
    /// The first system of the same file, and the place in that file's list.
    #[serde(skip)]
    pub(crate) entry: Option<(usize, usize)>,
    /// What it turns on in the shader of the sprites.
    #[serde(skip)]
    pub(crate) features: Option<Features>,
    #[serde(skip)]
    pub(crate) flags: Flags,
    /// Of models: they have their turn among the sprites, else they are sorted with the rest of the map.
    #[serde(skip)]
    pub in_turn: bool,
    pub blend: Blend,
    pub orientation: u8,
    /// Far to near, else as stored.
    pub sorted: bool,
    /// How far its sprites move towards the camera.
    pub pull: f32,
    pub gamma_colors: bool,
    /// The light of the map falls on it in the game.
    pub lit: bool,
    /// Seen as a glow alone, never sharp.
    pub glow: bool,
    pub cut: Option<Cut>,
    pub draws: Draws,
    /// Models that stand before it hide it.
    pub depth_test: bool,
    /// It shows only where something solid stands before it.
    pub behind: bool,
    /// Of cables: an index into the surfaces.
    pub surface: Option<usize>,
    /// Of cables: corners round the tube, when they are set.
    pub sides: Option<u32>,
    /// `None` for sprites.
    pub strip: Option<Strip>,
    pub animation_rate: f32,
    pub animate_in_fps: bool,
    pub blend_frames: bool,
    /// The quad is as small as what the first texture's frame holds.
    pub crops: bool,
    pub fade_dot: [f32; 2],
    pub textures: Vec<TextureUse>,
    /// With it no colour is added of the sprite itself.
    pub relief: Option<Relief>,
    /// `None` where the first texture has no sheet or is not a plain one.
    pub motion: Option<Motion>,
    pub refract: Option<Refract>,
    /// Its textures are read as they are stored, never as sRGB.
    pub as_stored: bool,
    pub outline: Option<Outline>,
    pub soft_edges: Option<SoftEdges>,
}

/// Whether the random numbers are the game's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TableState {
    /// The game's, from the file the rules were checked with.
    Verified,
    /// The game's, but an update changed that file.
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
    pub width: u32,
    pub height: u32,
    /// Sequences and pictures of its sprite sheet; 0 without one.
    pub sequences: usize,
    pub frames: usize,
}

/// What the first seconds of an effect show.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Probe {
    /// Seconds after which nothing lives or comes any more.
    pub ends: Option<f32>,
    pub most_alive: usize,
    pub most_drawn: usize,
    /// Inches from the centre to the farthest edge of a sprite.
    pub reach: f32,
    /// Inches that its size asks for.
    pub fits: f32,
    /// Inches from which it is seen: farther when most of it fades or is cut off near the camera.
    pub distance: f32,
    /// A sprite is lit by the map in the game.
    pub lit: bool,
    /// A sprite was left out: its colour or direction is no number.
    pub broken: bool,
    /// The frame that shows the most.
    pub best: u32,
    /// What only playing shows to differ from the game.
    #[serde(skip)]
    pub remarks: Vec<String>,
}

/// A control point an effect reads and does not put anywhere itself: the game sets it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PointUse {
    pub point: i64,
    /// Read as a place, and as a number or colour.
    pub is_place: bool,
    pub is_value: bool,
    /// Who reads it; of point 0 only who does so after a particle is made.
    pub classes: Vec<String>,
    /// Where it is when the effect begins; 0 when nothing says it, as in the game.
    pub start: [f32; 3],
    pub from: Origin,
    /// What the file has, when the code of an ability counts over it.
    pub filed: Option<[f32; 3]>,
    /// What the code of the ability puts there.
    pub code: Option<Code>,
    /// Numbers that may show something, for one that nothing places.
    pub hint: Option<[f32; 3]>,
    /// What the game attaches it to, when its file says so.
    pub attach: Option<String>,
    /// It goes on moving with that.
    pub follows: bool,
    /// The parts of it that nothing in the effect sets, as in [`Parts`](crate::points::Parts).
    #[serde(skip)]
    pub(crate) needs: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Code {
    /// Empty: no code sets it, so it stays at 0.
    pub what: String,
    /// Read in the code of that ability, not the habit of its kind.
    pub sure: bool,
    /// All of its numbers are known here.
    pub known: bool,
    /// Those of its numbers that the effect reads are.
    pub enough: bool,
    /// It changes in play; the page shows one case of it.
    pub chosen: bool,
}

/// Who says where a control point begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// The effect's file, which the game follows too until an ability moves the point.
    File,
    /// The file of a system the effect starts; the game does not look there.
    Child,
    /// The code of the ability it plays for.
    Code,
    /// Nobody: only the code of the game knows.
    Open,
}

/// How many parts run, by how well.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub exact: usize,
    pub about: usize,
    pub unsure: usize,
    pub missing: usize,
    pub off: usize,
    /// Of those the game runs: how many run only before the effect is told to end, and only after.
    pub before_end: usize,
    pub after_end: usize,
}

impl Counts {
    pub(crate) fn add(&mut self, n: &Counts) {
        self.exact += n.exact;
        self.about += n.about;
        self.unsure += n.unsure;
        self.missing += n.missing;
        self.off += n.off;
        self.before_end += n.before_end;
        self.after_end += n.after_end;
    }

    pub(crate) fn of(lists: &[PartList]) -> Counts {
        let mut n = Counts::default();
        for p in lists.iter().flat_map(|l| &l.parts) {
            *match p.state {
                PartState::Exact => &mut n.exact,
                PartState::About => &mut n.about,
                PartState::Unsure => &mut n.unsure,
                PartState::Missing => &mut n.missing,
                PartState::Off => &mut n.off,
            } += 1;
            match p.runs {
                _ if p.state == PartState::Off => {}
                Runs::Always => {}
                Runs::Before => n.before_end += 1,
                Runs::After => n.after_end += 1,
            }
        }
        n
    }
}

/// How much of an effect the preview can play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Plays {
    /// Every part runs as in the game.
    Alike,
    /// No part is missing, but some are only about right.
    Fully,
    Partly,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EffectInfo {
    /// It changes with the place it is looked at from.
    pub watches: bool,
    /// No starter was found for it in the game's data and code, and no ability is chosen.
    pub unstarted: bool,
    /// What the hero plays instead of standing idle, as the author of the effect had it.
    pub pose: Option<String>,
    pub path: String,
    pub table: Table,
    /// Every part, picture and child runs as in the game, with the game's checked numbers.
    pub exact: bool,
    pub lists: Vec<PartList>,
    /// What the system itself asks for and does not get.
    pub system: Vec<String>,
    pub children: Vec<Child>,
    /// Control points past 0 that the game sets.
    pub points: Vec<PointUse>,
    /// Point 0: where the effect stands.
    pub stand: PointUse,
    /// It plays on a hero: on the hitboxes, the bones or an attachment.
    pub on_hero: bool,
    pub textures: Vec<Texture>,
    /// The files of the models that its particles are drawn as.
    pub models: Vec<String>,
    pub surfaces: Vec<Surface>,
    pub decals: Vec<Decal>,
    pub renderers: Vec<Renderer>,
    pub max_particles: usize,
    /// `None` when it does not play.
    pub probe: Option<Probe>,
}

/// One system of an effect that plays with its children.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Member {
    pub path: String,
    /// Positions in the lists of children from the effect down to this system.
    pub place: Vec<usize>,
    /// Seconds after the one above it.
    pub delay: f32,
    /// It begins only when the one above it is told to end.
    pub at_end: bool,
    /// Its own parts, as in [`EffectInfo::lists`].
    pub lists: Vec<PartList>,
}

/// Parts of one class that differ from the game for one reason.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lowered {
    pub class: String,
    pub state: PartState,
    pub reason: String,
    pub parts: usize,
}

/// An effect that plays with everything it starts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JointInfo {
    /// As in [`EffectInfo::watches`], for one of its systems.
    pub watches: bool,
    /// As in [`EffectInfo::unstarted`].
    pub unstarted: bool,
    /// As in [`EffectInfo::pose`].
    pub pose: Option<String>,
    pub table: Table,
    /// The [`Member::place`] of the system that is shown with what it starts; all when empty.
    pub part: Vec<usize>,
    /// Every system runs as in the game, with the game's checked numbers.
    pub exact: bool,
    pub members: Vec<Member>,
    /// The parts of all systems that are shown.
    pub counts: Counts,
    /// Why some of those parts are not as in the game.
    pub lowered: Vec<Lowered>,
    /// Rules nobody proved that decide how the systems look together.
    pub unproven: Vec<String>,
    /// Files it starts that are not there.
    pub missing: Vec<String>,
    /// What its systems ask for and do not get.
    pub system: Vec<String>,
    pub points: Vec<PointUse>,
    /// Point 0: where the effect stands.
    pub stand: PointUse,
    /// It plays on a hero: on the hitboxes, the bones or an attachment.
    pub on_hero: bool,
    pub textures: Vec<Texture>,
    /// The files of the models that its particles are drawn as.
    pub models: Vec<String>,
    pub surfaces: Vec<Surface>,
    pub decals: Vec<Decal>,
    pub renderers: Vec<Renderer>,
    pub probe: Option<Probe>,
}
