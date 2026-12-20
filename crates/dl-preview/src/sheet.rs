//! Sprite sheets: the frame rectangles a particle texture is cut into.
//!
//! A `.vtex_c` can carry a SHEET extra-data block (VRF `VTexExtraData.SHEET`).
//! Particles pick a sequence (`C_INIT_RandomSequence`) and play its frames, so
//! a preview that draws the whole texture shows a grid of tiny pictures instead.

/// One sequence of a sprite sheet: its frames as `[u0, v0, u1, v1]` (0..1).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SheetSequence {
    pub fps: f32,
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
        let mut frames = Vec::with_capacity(s.frames.len());
        // The whole (uncropped) cell of each frame's first image; a frame without one is left out.
        for r in s.frames.iter().filter_map(|f| f.images.first()).map(|i| i.uncropped) {
            if r.iter().any(|v| !v.is_finite() || *v < -0.01 || *v > 1.01) || r[2] <= r[0] || r[3] <= r[1] {
                return None;
            }
            frames.push(r);
        }
        out.push(SheetSequence { fps: if s.fps.is_finite() { s.fps } else { 0.0 }, frames });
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
    fn a_sheet_gives_the_whole_cell_of_each_frame() {
        let words = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        // One sequence at 8 (frames at 40, 10 fps); a frame with one image at 64, then a frame with none.
        let mut p = words(&[1, 1, 0, 0, 24, 2, 10f32.to_bits(), 0, 0, 0]);
        p.extend(words(&[1f32.to_bits(), 20, 1, 1f32.to_bits(), 0, 0]));
        p.extend(words(&[0.0f32, 0.0, 0.5, 0.5, 0.0, 0.0, 0.5, 1.0].map(f32::to_bits)));
        let vtex = crate::tests::vtex(4, 0, (4, 4), 1, &[(2, &p)], &[0; 64]);
        assert_eq!(sprite_sheet(&vtex), Some(vec![SheetSequence { fps: 10.0, frames: vec![[0.0, 0.0, 0.5, 1.0]] }]));
    }
}
