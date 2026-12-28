//! Textures and their sheets for the graphics card.

use s2_texture::{ExtraKind, Pixels, Sequence, Texture, SHEET_SLOTS};

use crate::packet::{put_f32s, put_u32, TEXTURE};
use crate::paint::linear;

/// The longest side the page is sent to draw with; a larger texture starts at a smaller mip.
pub const MOST_PIXELS: u32 = 2048;

/// What a texture is, as far as the page can be given it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Look {
    pub width: u32,
    pub height: u32,
    pub sequences: usize,
    pub frames: usize,
}

pub(crate) fn check(bytes: &[u8]) -> Result<Look, String> {
    let t = Texture::parse(bytes).map_err(|e| e.to_string())?;
    t.layout().map(drop).map_err(|e| e.to_string())?;
    let look = Look { width: t.header().width.into(), height: t.header().height.into(), ..Look::default() };
    match t.sheet() {
        None => Ok(look),
        Some(Ok(s)) => Ok(Look { sequences: s.sequences.len(), frames: s.sequences.iter().map(|s| s.frames.len()).sum(), ..look }),
        Some(Err(_)) => Err("its sprite sheet cannot be read".into()),
    }
}

/// How far a texture of motion moves another, in that one's pixels.
pub(crate) fn reach(bytes: &[u8]) -> Result<f32, String> {
    let t = Texture::parse(bytes).map_err(|e| e.to_string())?;
    let stored = t.extra(ExtraKind::FILL_TO_POWER_OF_TWO).and_then(|b| b.get(6..8)?.try_into().ok());
    Ok(stored.map_or(0.0, |b| i16::from_le_bytes(b).into()))
}

/// How long each sequence of its sheet takes, empty without one; `None` when it cannot be read.
pub(crate) fn times(bytes: &[u8]) -> Option<Vec<f32>> {
    let Some(sheet) = Texture::parse(bytes).ok()?.sheet() else { return Some(Vec::new()) };
    Some(sheet.ok()?.sequences.iter().map(|s| s.total_time).collect())
}

/// The mips and the sheet in the layout of [`crate::packet`], no side longer than `most`.
pub(crate) fn packet(bytes: &[u8], most: u32) -> Result<Vec<u8>, String> {
    let t = Texture::parse(bytes).map_err(|e| e.to_string())?;
    let h = t.header();
    let last = if h.format.is_inline() { 0 } else { h.mip_count.saturating_sub(1) };
    let first = (0..last).find(|m| u32::from(h.width.max(h.height)) >> m <= most).unwrap_or(last);
    let mut mips: Vec<(u32, u32, Pixels)> = Vec::new();
    for m in first..=last {
        let mip = match t.decode(m, 0) {
            Ok(mip) => mip,
            Err(e) if mips.is_empty() => return Err(e.to_string()),
            Err(_) => break,
        };
        // Nothing smaller is stored.
        let mip = if m == last && mips.is_empty() { shrunk(mip.width, mip.height, mip.pixels, most) } else { (mip.width, mip.height, mip.pixels) };
        // Each must be half the one before, or the graphics card refuses them all.
        let fits = mips.last().is_none_or(|(w, h, _)| (mip.0, mip.1) == ((w / 2).max(1), (h / 2).max(1)));
        if !fits {
            break;
        }
        mips.push(mip);
    }
    let sheet: Vec<Sequence> = t.sheet().and_then(Result::ok).map(|s| s.sequences).unwrap_or_default();
    let (width, height, half) = mips.first().map_or((0, 0, false), |(w, h, p)| (*w, *h, matches!(p, Pixels::Rgba16F(_))));
    let mut out = Vec::new();
    [TEXTURE, half.into(), width, height, mips.len() as u32, sheet.len() as u32].into_iter().for_each(|v| put_u32(&mut out, v));
    sheet.iter().for_each(|s| write_sequence(s, &mut out));
    for (_, _, pixels) in &mips {
        match pixels {
            Pixels::Rgba8(p) => out.extend(p),
            Pixels::Rgba16F(p) => p.iter().for_each(|v| out.extend(v.to_le_bytes())),
            _ => return Err("its pixels are of a kind the preview does not know".into()),
        }
    }
    Ok(out)
}

/// Halved until no side is longer than `most`.
fn shrunk(mut w: u32, mut h: u32, mut pixels: Pixels, most: u32) -> (u32, u32, Pixels) {
    while w.max(h) > most.max(1) {
        pixels = match pixels {
            Pixels::Rgba8(p) => Pixels::Rgba8(halved(&p, w, h, |all| (all.iter().map(|v| u32::from(*v)).sum::<u32>() / 4) as u8)),
            // The mean of half floats is not worth its own arithmetic.
            Pixels::Rgba16F(p) => Pixels::Rgba16F(halved(&p, w, h, |[first, ..]| first)),
            other => return (w, h, other),
        };
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
    }
    (w, h, pixels)
}

fn halved<T: Copy>(p: &[T], w: u32, h: u32, mean: impl Fn([T; 4]) -> T) -> Vec<T> {
    let at = |x: u32, y: u32, c: usize| p[(y.min(h - 1) as usize * w as usize + x.min(w - 1) as usize) * 4 + c];
    let texels = (0..(h / 2).max(1)).flat_map(|y| (0..(w / 2).max(1)).map(move |x| (x * 2, y * 2)));
    texels.flat_map(|(x, y)| [0, 1, 2, 3].map(|c| mean([at(x, y, c), at(x + 1, y, c), at(x, y + 1, c), at(x + 1, y + 1, c)]))).collect()
}

/// The mean colour, linear, from its smallest size.
pub(crate) fn mean(bytes: &[u8]) -> Option<[f32; 3]> {
    let t = Texture::parse(bytes).ok()?;
    let h = t.header();
    let last = if h.format.is_inline() { 0 } else { h.mip_count.saturating_sub(1) };
    let Pixels::Rgba8(p) = t.decode(last, 0).ok()?.pixels else { return None };
    let all = (p.len() / 4).max(1) as f32;
    Some([0, 1, 2].map(|k| p.as_chunks::<4>().0.iter().map(|c| linear(f32::from(c[k]) / 255.0)).sum::<f32>() / all))
}

/// One row of texels without smaller sizes.
pub(crate) fn row_packet(row: &[[u8; 4]]) -> Vec<u8> {
    let mut out = Vec::new();
    [TEXTURE, 0, row.len() as u32, 1, 1, 0].into_iter().for_each(|v| put_u32(&mut out, v));
    out.extend(row.iter().flatten());
    out
}

fn write_sequence(s: &Sequence, out: &mut Vec<u8>) {
    let whole = [0.0, 0.0, 1.0, 1.0];
    let Some(baked) = s.bake() else {
        // A sequence without frames shows the whole texture.
        for row in [[0.0, 0.0, 1.0, 1.0], whole, whole, whole] {
            (0..SHEET_SLOTS).for_each(|_| put_f32s(out, &row));
        }
        return;
    };
    let slots: Vec<_> = (0..SHEET_SLOTS).map(|i| (baked.sample(i as f32 / SHEET_SLOTS as f32), baked.sample((i as f32 + 0.5) / SHEET_SLOTS as f32))).collect();
    let clamp = if s.clamps() { 1.0 } else { 0.0 };
    for (at, middle) in &slots {
        // The blend is a straight line inside a slot.
        put_f32s(out, &[at.blend, 2.0 * middle.blend - at.blend, clamp, s.total_time]);
    }
    slots.iter().for_each(|(at, _)| put_f32s(out, &at.crop));
    slots.iter().for_each(|(at, _)| put_f32s(out, &at.first_rect));
    slots.iter().for_each(|(at, _)| put_f32s(out, &at.second_rect));
}
