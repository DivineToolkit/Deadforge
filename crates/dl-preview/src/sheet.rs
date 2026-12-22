//! Sprite sheets: the frame rectangles a particle texture is cut into.
//!
//! A `.vtex_c` can carry an extra-data block of kind SHEET.
//! Particles pick a sequence (`C_INIT_RandomSequence`) and play its frames, so
//! a preview that draws the whole texture shows a grid of tiny pictures instead.

/// One sequence of a sprite sheet.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetSequence {
    /// The time one pass takes, in the file's own units.
    pub total_time: f32,
    /// Stops on its last frame instead of starting over.
    pub clamp: bool,
    /// Where in a pass (0..1) each frame starts.
    pub starts: Vec<f32>,
    /// The frames as `[u0, v0, u1, v1]` (0..1).
    pub frames: Vec<[f32; 4]>,
}

/// The sprite sheet of a `.vtex_c`, or `None` when it has none (or it cannot be read).
pub fn sprite_sheet(vtex_c: &[u8]) -> Option<Vec<SheetSequence>> {
    let sheet = s2_texture::Texture::parse(vtex_c).ok()?.sheet()?.ok()?;
    if sheet.sequences.is_empty() || sheet.sequences.len() > 256 {
        return None;
    }
    let mut out = Vec::with_capacity(sheet.sequences.len());
    for s in &sheet.sequences {
        if s.frames.len() > 4096 {
            return None;
        }
        let total_time = if s.total_time.is_finite() { s.total_time } else { 0.0 };
        let pass = if total_time > 0.0 { total_time } else { 1.0 };
        let (mut frames, mut starts, mut at) = (Vec::with_capacity(s.frames.len()), Vec::with_capacity(s.frames.len()), 0.0);
        for f in &s.frames {
            let start = at / pass;
            at += if f.display_time.is_finite() { f.display_time } else { 0.0 };
            // The whole (uncropped) cell of the first image; a frame without one is left out.
            let Some(r) = f.images.first().map(|i| i.uncropped) else { continue };
            if r.iter().any(|v| !v.is_finite() || *v < -0.01 || *v > 1.01) || r[2] <= r[0] || r[3] <= r[1] {
                return None;
            }
            frames.push(r);
            starts.push(start);
        }
        out.push(SheetSequence { total_time, clamp: s.clamps(), starts, frames });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_without_a_sheet_and_garbage_give_none() {
        let img = s2_texture::Image::rgba8(4, 4, vec![255; 64]).unwrap();
        let vtex = s2_texture::png_texture(&img, s2_texture::Flags(0)).unwrap();
        assert_eq!(sprite_sheet(&vtex), None);
        assert_eq!(sprite_sheet(b"not a texture at all"), None);
        assert_eq!(sprite_sheet(&[]), None);
    }

    #[test]
    fn a_sheet_gives_the_cell_and_start_of_each_frame() {
        let words = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        // A clamped sequence at 8 (frames at 40, 2 long): frames of 0.5 (image at 76), 0.5 (none) and 1 (image at 108).
        let mut p = words(&[1, 1, 0, 1, 24, 3, 2f32.to_bits(), 0, 0, 0]);
        p.extend(words(&[0.5f32.to_bits(), 32, 1, 0.5f32.to_bits(), 0, 0, 1f32.to_bits(), 40, 1]));
        p.extend(words(&[0.0f32, 0.0, 0.5, 0.5, 0.0, 0.0, 0.5, 1.0].map(f32::to_bits)));
        p.extend(words(&[0.5f32, 0.0, 1.0, 0.5, 0.5, 0.0, 1.0, 1.0].map(f32::to_bits)));
        let vtex = crate::tests::vtex(4, 0, (4, 4), 1, &[(2, &p)], &[0; 64]);
        let frames = vec![[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 1.0, 1.0]];
        assert_eq!(sprite_sheet(&vtex), Some(vec![SheetSequence { total_time: 2.0, clamp: true, starts: vec![0.0, 0.5], frames }]));
    }
}
