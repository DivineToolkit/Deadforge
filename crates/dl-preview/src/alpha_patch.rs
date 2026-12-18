//! Put a PNG's transparency into a compiled texture (`.vtex_c`).
//!
//! Some mod build pipelines compile a color texture without its alpha (the material's
//! translucency slot was left empty), so alpha-tested parts such as hair cards render as
//! solid black. This keeps the texture's own colors and only replaces its alpha with the
//! PNG's, scaled to the texture's size, then re-encodes every mip in the original format.

use image::{imageops::FilterType, GrayImage};
use morphic::ImageData;

use crate::PreviewError;

/// The rebuilt texture and how much of it is now see-through.
pub struct AlphaPatch {
    pub vtex_c: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub png_width: u32,
    pub png_height: u32,
    /// Share of pixels with alpha below 50%, 0..1.
    pub transparent: f32,
    /// The new alpha at the texture's size, for [`outline_mask`].
    pub alpha: GrayImage,
}

/// `vtex_c`: the compiled texture. `png`: an image whose alpha channel is the wanted mask
/// (any size; it is scaled to the texture). Fails when the PNG is fully opaque, since that
/// would change nothing.
pub fn patch_alpha(vtex_c: &[u8], png: &[u8]) -> Result<AlphaPatch, PreviewError> {
    // Textures with LZ4-packed mips are unpacked first; the rebuilt file stores them raw.
    let unpacked;
    let vtex_c = match morphic::decode(vtex_c) {
        Ok(_) => vtex_c,
        Err(first) => {
            unpacked = crate::texture_fix::unpack_mips(vtex_c).ok_or_else(|| PreviewError::Decode(first.to_string()))?;
            &unpacked[..]
        }
    };
    let info = morphic::inspect(vtex_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
    let img = morphic::decode(vtex_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
    let (w, h) = (img.width, img.height);
    let mut rgba = match img.data {
        ImageData::Rgba8(d) => d,
        ImageData::Rgba16F(_) => return Err(PreviewError::Decode("HDR textures cannot take a PNG alpha".into())),
    };

    let src = image::load_from_memory(png).map_err(|e| PreviewError::Png(format!("could not read the PNG: {e}")))?;
    if !src.color().has_alpha() {
        return Err(PreviewError::Png("this PNG has no alpha channel (save it as RGBA)".into()));
    }
    let src = src.to_rgba8();
    let (pw, ph) = src.dimensions();
    let mask = GrayImage::from_fn(pw, ph, |x, y| image::Luma([src.get_pixel(x, y).0[3]]));
    if mask.pixels().all(|p| p.0[0] >= 250) {
        return Err(PreviewError::Png("this PNG is fully opaque, so there is no transparency to copy".into()));
    }

    // Non power-of-two textures are padded; the picture fills only the top-left part.
    let aw = (info.actual_width as u32).clamp(1, w);
    let ah = (info.actual_height as u32).clamp(1, h);
    let mask = if (pw, ph) == (aw, ah) { mask } else { image::imageops::resize(&mask, aw, ah, FilterType::Triangle) };

    let mut clear = 0usize;
    for y in 0..ah {
        for x in 0..aw {
            let a = mask.get_pixel(x, y).0[0];
            rgba[((y * w + x) * 4 + 3) as usize] = a;
            if a < 128 {
                clear += 1;
            }
        }
    }

    bleed_colors(&mut rgba, w, h);
    let alpha = GrayImage::from_fn(w, h, |x, y| image::Luma([rgba[((y * w + x) * 4 + 3) as usize]]));

    let mut out = morphic::replace_mip_chain(vtex_c, &morphic::Image { width: w, height: h, data: ImageData::Rgba8(rgba) })
        .map_err(|e| PreviewError::Png(format!("re-encoding the texture failed: {e}")))?;
    // The rebuilt mips are raw. If the file still has an LZ4 size table (from the original),
    // point it at the raw sizes, or the game decompresses raw data and draws garbage.
    if crate::texture_fix::mark_mips_raw(&mut out) == crate::texture_fix::MipTable::Unexpected {
        return Err(PreviewError::Png("could not update the texture's mip size table".into()));
    }
    Ok(AlphaPatch {
        vtex_c: out,
        width: aw,
        height: ah,
        png_width: pw,
        png_height: ph,
        transparent: clear as f32 / (aw * ah) as f32,
        alpha,
    })
}

/// The rebuilt texture after [`replace_image`].
pub struct ImagePatch {
    pub vtex_c: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub png_width: u32,
    pub png_height: u32,
    /// The PNG's own transparency was used (else the texture kept its alpha).
    pub png_alpha: bool,
    /// Share of pixels with alpha below 50%, 0..1.
    pub transparent: f32,
}

/// Replace a compiled texture's picture with a PNG, scaled to the texture's size and
/// re-encoded in its own format. A PNG with transparency brings its alpha; an opaque one
/// keeps the texture's alpha (so cut-outs such as hair keep working).
pub fn replace_image(vtex_c: &[u8], png: &[u8]) -> Result<ImagePatch, PreviewError> {
    replace_image_shaped(vtex_c, png, true)
}

/// [`replace_image`], where `keep_shape` says whether a picture without transparency of its own
/// is cut to the outline the texture had.
pub fn replace_image_shaped(vtex_c: &[u8], png: &[u8], keep_shape: bool) -> Result<ImagePatch, PreviewError> {
    let unpacked;
    let vtex_c = match morphic::decode(vtex_c) {
        Ok(_) => vtex_c,
        Err(first) => {
            unpacked = crate::texture_fix::unpack_mips(vtex_c).ok_or_else(|| PreviewError::Decode(first.to_string()))?;
            &unpacked[..]
        }
    };
    let info = morphic::inspect(vtex_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
    let img = morphic::decode(vtex_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
    let (w, h) = (img.width, img.height);
    let mut rgba = match img.data {
        ImageData::Rgba8(d) => d,
        ImageData::Rgba16F(_) => return Err(PreviewError::Decode("HDR textures cannot take a PNG".into())),
    };
    let src = image::load_from_memory(png).map_err(|e| PreviewError::Png(format!("could not read the image: {e}")))?;
    let has_alpha = src.color().has_alpha();
    let src = src.to_rgba8();
    let (pw, ph) = src.dimensions();
    let png_alpha = has_alpha && src.pixels().any(|p| p.0[3] < 250);
    let aw = (info.actual_width as u32).clamp(1, w);
    let ah = (info.actual_height as u32).clamp(1, h);
    let src = if (pw, ph) == (aw, ah) { src } else { image::imageops::resize(&src, aw, ah, FilterType::Lanczos3) };
    let mut clear = 0usize;
    for y in 0..ah {
        for x in 0..aw {
            let i = ((y * w + x) * 4) as usize;
            let p = src.get_pixel(x, y).0;
            rgba[i..i + 3].copy_from_slice(&p[..3]);
            if png_alpha || !keep_shape {
                rgba[i + 3] = p[3];
            }
            if rgba[i + 3] < 128 {
                clear += 1;
            }
        }
    }
    if clear > 0 {
        bleed_colors(&mut rgba, w, h);
    }
    let new = morphic::Image { width: w, height: h, data: ImageData::Rgba8(rgba) };
    // A few pictures (Vindicta's small portrait) are a PNG inside, which has no mips to replace.
    let png_inside = info.format == morphic::TextureFormat::PngRgba8888;
    let mut out = if png_inside { morphic::encode_vtex_png_rgba8888(&new, info.flags) } else { morphic::replace_mip_chain(vtex_c, &new) }
        .map_err(|e| PreviewError::Png(format!("re-encoding the texture failed: {e}")))?;
    if !png_inside && crate::texture_fix::mark_mips_raw(&mut out) == crate::texture_fix::MipTable::Unexpected {
        return Err(PreviewError::Png("could not update the texture's mip size table".into()));
    }
    Ok(ImagePatch { vtex_c: out, width: aw, height: ah, png_width: pw, png_height: ph, png_alpha, transparent: clear as f32 / (aw * ah) as f32 })
}

/// See-through pixels usually hold black. Mip levels and texture filtering blend that black
/// into the edges of what stays visible (hair strands turn into dark blobs from a distance), so
/// grow the visible colors outward into the see-through area first. Alpha is not touched.
fn bleed_colors(rgba: &mut [u8], w: u32, h: u32) {
    let (w, h) = (w as usize, h as usize);
    let mut known: Vec<bool> = (0..w * h).map(|i| rgba[i * 4 + 3] >= 128).collect();
    let mut frontier: Vec<usize> = Vec::new();
    // Up to 32 rings of growth; whatever is left gets the average visible color.
    for _ in 0..32 {
        frontier.clear();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if known[i] {
                    continue;
                }
                let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if known[j] {
                        r += rgba[j * 4] as u32;
                        g += rgba[j * 4 + 1] as u32;
                        b += rgba[j * 4 + 2] as u32;
                        n += 1;
                    }
                }
                if n > 0 {
                    rgba[i * 4] = (r / n) as u8;
                    rgba[i * 4 + 1] = (g / n) as u8;
                    rgba[i * 4 + 2] = (b / n) as u8;
                    frontier.push(i);
                }
            }
        }
        if frontier.is_empty() {
            break;
        }
        for &i in &frontier {
            known[i] = true;
        }
    }
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for i in 0..w * h {
        if rgba[i * 4 + 3] >= 128 {
            r += rgba[i * 4] as u64;
            g += rgba[i * 4 + 1] as u64;
            b += rgba[i * 4 + 2] as u64;
            n += 1;
        }
    }
    if n == 0 {
        return;
    }
    let avg = [(r / n) as u8, (g / n) as u8, (b / n) as u8];
    for i in 0..w * h {
        if !known[i] {
            rgba[i * 4..i * 4 + 3].copy_from_slice(&avg);
        }
    }
}

/// Rebuild a material's NPR outline mask (`g_tNprOutlineMask`) so the solid outline stays off the
/// cut-out parts. Deadlock draws a dark outline around every edge it finds; on alpha-tested hair
/// cards that is every strand, which turns the hair into a black mass. The mask keeps its old
/// strength everywhere except within a few pixels of see-through areas, where it becomes 0.
pub fn outline_mask(mask_vtex_c: &[u8], alpha: &GrayImage) -> Result<Vec<u8>, PreviewError> {
    let unpacked;
    let mask_vtex_c = match morphic::decode(mask_vtex_c) {
        Ok(_) => mask_vtex_c,
        Err(first) => {
            unpacked = crate::texture_fix::unpack_mips(mask_vtex_c).ok_or_else(|| PreviewError::Decode(first.to_string()))?;
            &unpacked[..]
        }
    };
    let old = morphic::decode(mask_vtex_c).map_err(|e| PreviewError::Decode(e.to_string()))?;
    let (ow, oh) = (old.width, old.height);
    let old = match old.data {
        ImageData::Rgba8(d) => d,
        ImageData::Rgba16F(_) => return Err(PreviewError::Decode("unexpected HDR outline mask".into())),
    };
    let old = image::RgbaImage::from_raw(ow, oh, old).ok_or_else(|| PreviewError::Decode("outline mask size".into()))?;

    // At most 1024 px: plenty for a mask, and a quarter of the memory of 2048.
    let size = alpha.width().max(alpha.height()).min(1024);
    let a = image::imageops::resize(alpha, size, size, FilterType::Triangle);
    let old = image::imageops::resize(&old, size, size, FilterType::Triangle);
    let s = size as i32;
    const R: i32 = 3; // pixels at 1024 around a see-through pixel that lose the outline
    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..s {
        for x in 0..s {
            let mut near_clear = false;
            'n: for dy in -R..=R {
                for dx in -R..=R {
                    let (nx, ny) = ((x + dx).clamp(0, s - 1), (y + dy).clamp(0, s - 1));
                    if a.get_pixel(nx as u32, ny as u32).0[0] < 200 {
                        near_clear = true;
                        break 'n;
                    }
                }
            }
            let o = old.get_pixel(x as u32, y as u32).0;
            let i = ((y * s + x) * 4) as usize;
            let v = if near_clear { 0 } else { o[0] };
            out[i..i + 4].copy_from_slice(&[v, if near_clear { 0 } else { o[1] }, if near_clear { 0 } else { o[2] }, 255]);
        }
    }
    let mut vtex = morphic::resize_mip_chain(mask_vtex_c, &morphic::Image { width: size, height: size, data: ImageData::Rgba8(out) })
        .map_err(|e| PreviewError::Png(format!("re-encoding the outline mask failed: {e}")))?;
    if crate::texture_fix::mark_mips_raw(&mut vtex) == crate::texture_fix::MipTable::Unexpected {
        return Err(PreviewError::Png("could not update the outline mask's mip size table".into()));
    }
    Ok(vtex)
}

#[cfg(test)]
mod shape_tests {
    use super::*;

    fn png(alpha: u8) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(16, 16, |x, _| image::Rgba([200, 30, 30, if x < 8 { alpha } else { 255 }]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_solid_picture_can_drop_or_keep_the_old_outline() {
        let old = morphic::encode_vtex_png_rgba8888_from_png(&png(0), morphic::TextureFlags::empty()).unwrap();
        assert_eq!(replace_image(&old, &png(255)).unwrap().transparent, 0.5);
        assert_eq!(replace_image_shaped(&old, &png(255), false).unwrap().transparent, 0.0);
        // A picture with its own outline brings it either way.
        assert_eq!(replace_image(&old, &png(0)).unwrap().transparent, 0.5);
    }
}
