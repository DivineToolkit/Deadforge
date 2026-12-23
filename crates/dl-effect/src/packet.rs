//! The binary replies to the page, little-endian and 4-byte aligned; `src/effects/packet.ts` reads them.
//!
//! Frames: magic, generation, number of frames; per frame: tick, seconds (f32), particles alive, 1 when ended, sprites
//! and strips left out for a value that is no number, number of systems, particles alive in each, number of batches; per
//! batch: 1 for strips, renderer, number of textures, number of records, [`PARAMS`] floats, for strips the number of
//! particles and what is added to and multiplies v, [`TEXTURE_PARAMS`] floats a texture, then the records: 76 bytes each,
//! 148 for strips.
//!
//! Texture: magic, 1 for half floats, width, height, mips, number of sheet sequences; per sequence four rows of 256
//! four-float texels (blend at the slot's start and end, clamp, total time; crop; first rect; second rect); then the mips.

pub const FRAMES: u32 = u32::from_le_bytes(*b"DFX4");
pub const TEXTURE: u32 = u32::from_le_bytes(*b"DFT1");
/// Floats a batch holds for its renderer.
pub const PARAMS: usize = 17;
/// Floats a batch holds for each texture.
pub const TEXTURE_PARAMS: usize = 8;

const COUNT_AT: usize = 8;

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
        [h.alive.iter().sum(), h.ended.into(), h.broken, h.alive.len()].into_iter().for_each(|v: usize| put_u32(&mut self.out, v as u32));
        h.alive.iter().for_each(|n| put_u32(&mut self.out, *n as u32));
        let at = self.out.len();
        put_u32(&mut self.out, 0);
        let batches = write(&mut self.out) as u32;
        self.patch(at, batches);
        self.count += 1;
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.patch(COUNT_AT, self.count);
        self.out
    }

    fn patch(&mut self, at: usize, v: u32) {
        if let Some(slot) = self.out.get_mut(at..at + 4) {
            slot.copy_from_slice(&v.to_le_bytes());
        }
    }
}
