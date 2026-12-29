//! The binary replies to the page, little-endian and 4-byte aligned; `src/effects/packet.ts` reads them.
//!
//! Frames: magic, generation, number of frames, plus [`STALE`] while they go by an earlier view; per frame: tick, seconds (f32), particles alive, 1 when ended, sprites and
//! strips left out for a value that is no number, where the whole effect counts as being when the game draws far to near and what
//! it adds to how far that is (four floats), number of systems, particles alive in each, number of batches; per batch:
//! its kind, renderer, number of textures, number of records. Sprites (0) and strips (1): [`PARAMS`] floats, for strips the
//! number of particles and what is added to and multiplies v, [`TEXTURE_PARAMS`] floats a texture, then the records: 76
//! bytes each, 148 for strips. Models (2) have a number of bones in place of the textures: what moves each from where it
//! was built, a turn (x, y, z, w), a place and a size in floats, of each model only those that hold a vertex; then a record
//! for each piece of a model: model, piece, surface, 1 when it is drawn in its turn among the sprites, the place of its
//! first bone counted from 1 (0 when it stands as it was built), then as floats its place (three rows of four), its colour,
//! the middle and reach of the model, [`SURFACE_VALUES`] of the surface. Cables (3): repeats round and along, what is added
//! round and along, `SURFACE_VALUES`, then records as for strips. Lights (4), [`LAMP`] floats a record: place, range,
//! linear colour, c, l and q of the falloff 1 / (c + l d + q d²), direction, cosines of the inner and outer half angle of
//! a spot (-2 for what shines all round), and the distance from which it goes down smoothly to nothing at its range (that
//! range when it does not), and half of the line it shines from (0 for a point). Decals (5): the material as a number, then [`DECAL_VALUES`] floats: middle and reach, three
//! rows from the world into the box of side 1, linear colour and alpha, glow, width of the edge, whether and how softly the
//! alpha cuts, strength of colour and glow, whether only what faces the middle has it, greyness.
//!
//! Model: magic, number of pieces; for each piece: number of vertices and of indices, 1 when bones hold it plus 2 when it has
//! a second set of texture coordinates, places, normals, texture coordinates and the second set as floats, colours in bytes, for each vertex four bones (u16, counted among those that hold a vertex) and how much each holds (u8), indices.
//!
//! Hero: magic, number of bones and of moments, seconds of one round (f32); for each moment and bone, from its parent: a turn (x, y, z, w),
//! a place and a size.
//!
//! Texture: magic, 1 for half floats, width, height, mips, number of sheet sequences; per sequence four rows of 256
//! four-float texels (blend at the slot's start and end, clamp, total time; crop; first rect; second rect); then the mips.

pub const FRAMES: u32 = u32::from_le_bytes(*b"DFXE");
pub const TEXTURE: u32 = u32::from_le_bytes(*b"DFT1");
pub const MODEL: u32 = u32::from_le_bytes(*b"DFM3");
pub const MOTION: u32 = u32::from_le_bytes(*b"DFH1");
/// Floats a batch holds for its renderer.
pub const PARAMS: usize = 24;
/// Floats a batch holds for each texture.
pub const TEXTURE_PARAMS: usize = 8;
/// Floats that a surface has for one piece or one cable.
pub const SURFACE_VALUES: usize = crate::paint::VALUES;

/// Floats of one light.
pub const LAMP: usize = 19;

/// Floats of one decal.
pub const DECAL_VALUES: usize = crate::decal::VALUES;

const COUNT_AT: usize = 8;
/// Added to the number of frames.
pub const STALE: u32 = 1 << 31;

pub(crate) fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend(v.to_le_bytes());
}

pub(crate) fn put_f32s(out: &mut Vec<u8>, v: &[f32]) {
    v.iter().for_each(|v| out.extend(v.to_le_bytes()));
}

/// What a frame says before its batches.
pub(crate) struct Head<'a> {
    pub tick: u32,
    pub seconds: f32,
    /// Particles alive in each system.
    pub alive: &'a [usize],
    pub ended: bool,
    pub broken: usize,
    /// Where the effect counts as being among others, and what is added to how far that is.
    pub sort: [f32; 4],
}

/// Several frames in one reply.
pub(crate) struct Frames {
    out: Vec<u8>,
    count: u32,
}

impl Frames {
    pub fn new(generation: u32) -> Frames {
        let mut out = Vec::new();
        [FRAMES, generation, 0].into_iter().for_each(|v| put_u32(&mut out, v));
        Frames { out, count: 0 }
    }

    pub fn len(&self) -> usize {
        self.out.len()
    }

    /// Adds a frame; `write` appends its batches and returns how many.
    pub fn add(&mut self, h: &Head<'_>, write: impl FnOnce(&mut Vec<u8>) -> usize) {
        put_u32(&mut self.out, h.tick);
        put_f32s(&mut self.out, &[h.seconds]);
        [h.alive.iter().sum(), h.ended.into(), h.broken].into_iter().for_each(|v: usize| put_u32(&mut self.out, v as u32));
        put_f32s(&mut self.out, &h.sort);
        put_u32(&mut self.out, h.alive.len() as u32);
        h.alive.iter().for_each(|n| put_u32(&mut self.out, *n as u32));
        let at = self.out.len();
        put_u32(&mut self.out, 0);
        let batches = write(&mut self.out) as u32;
        self.patch(at, batches);
        self.count += 1;
    }

    pub fn finish(mut self, stale: bool) -> Vec<u8> {
        self.patch(COUNT_AT, self.count | if stale { STALE } else { 0 });
        self.out
    }

    fn patch(&mut self, at: usize, v: u32) {
        if let Some(slot) = self.out.get_mut(at..at + 4) {
            slot.copy_from_slice(&v.to_le_bytes());
        }
    }
}
