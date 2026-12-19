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

const EXTRA_DATA_SHEET: u32 = 2;

/// The sprite sheet of a `.vtex_c`, or `None` when it has none (or it cannot be read).
pub fn sprite_sheet(vtex_c: &[u8]) -> Option<Vec<SheetSequence>> {
    let res = s2_resource::Resource::parse(vtex_c).ok()?;
    let data = res.data().ok()?;
    let u32_at = |o: usize| data.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let f32_at = |o: usize| u32_at(o).map(f32::from_bits);
    let extra_offset = u32_at(32)? as usize;
    let extra_count = u32_at(36)? as usize;
    let table = 32usize.checked_add(extra_offset)?;
    for i in 0..extra_count.min(16) {
        let entry = table.checked_add(i * 12)?;
        if u32_at(entry)? != EXTRA_DATA_SHEET {
            continue;
        }
        // Payload sits at entry + 4 + rel (VRF's `offset - 8` quirk, as for FILL_TO_POWER_OF_TWO).
        let base = entry + 4 + u32_at(entry + 4)? as usize;
        let count = u32_at(base + 4)? as usize;
        if count == 0 || count > 256 {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        for s in 0..count {
            let h = base + 8 + s * 32; // id, 4 flag bytes, frames, count, fps, name, params, params count
            let frames_at = h + 8 + u32_at(h + 8)? as usize;
            let n = u32_at(h + 12)? as usize;
            let fps = f32_at(h + 16)?;
            if n > 4096 {
                return None;
            }
            let mut frames = Vec::with_capacity(n);
            for f in 0..n {
                let fr = frames_at + f * 12; // display time, image offset, image count
                let img = fr + 4 + u32_at(fr + 4)? as usize;
                if u32_at(fr + 8)? == 0 {
                    continue;
                }
                // cropped min/max, then uncropped min/max: use the whole (uncropped) cell.
                let r = [f32_at(img + 16)?, f32_at(img + 20)?, f32_at(img + 24)?, f32_at(img + 28)?];
                if r.iter().any(|v| !v.is_finite() || *v < -0.01 || *v > 1.01) || r[2] <= r[0] || r[3] <= r[1] {
                    return None;
                }
                frames.push(r);
            }
            out.push(SheetSequence { fps: if fps.is_finite() { fps } else { 0.0 }, frames });
        }
        return Some(out);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn textures_without_a_sheet_and_garbage_give_none() {
        let img = morphic::Image { width: 4, height: 4, data: morphic::ImageData::Rgba8(vec![255; 64]) };
        let vtex = morphic::encode_vtex_png_rgba8888(&img, morphic::TextureFlags::empty()).unwrap();
        assert_eq!(sprite_sheet(&vtex), None);
        assert_eq!(sprite_sheet(b"not a texture at all"), None);
        assert_eq!(sprite_sheet(&[]), None);
    }
}
