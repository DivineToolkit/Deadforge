//! Models: swapping, animation and physics. Bytes in, bytes out.

pub mod anim;
pub mod anim_clips;
pub mod anim_graphs;
pub mod anim_models;
pub mod anim_slots;
pub mod constraints;
mod error;
pub mod model_swap;
pub mod phys_add;
pub mod phys_joints;
pub mod physics;
pub use error::Error;

/// A checksum for the recorded game readings.
#[cfg(test)]
pub(crate) fn fnv(b: &[u8]) -> u64 {
    b.chunks(8).fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
        let mut w = [0; 8];
        w[..c.len()].copy_from_slice(c);
        let h = (h ^ u64::from_le_bytes(w)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h ^ (h >> 29)
    })
}
