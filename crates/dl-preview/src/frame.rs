//! A creator's picture placed on a texture: whole in the middle of it, or the part the creator chose.

use std::io::Cursor;

use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageBuffer, ImageFormat, ImageReader, Rgba, RgbaImage};

use crate::alpha_patch::{parsed, Fitted, FLAT};
use crate::PreviewError;

/// The part of a picture that fills a texture, in the picture's own pixels. It may reach past the picture.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Red, green and blue behind the picture; without it that stays clear.
    #[serde(default)]
    pub fill: Option<[u8; 3]>,
    /// Make edges crisp again where the picture is enlarged.
    #[serde(default)]
    pub sharpen: bool,
}

/// The most pixels a picture may have to be framed: 8192 x 8192.
const MOST: u64 = 1 << 26;

/// The part `frame` of `png`, as large as the texture shows it.
pub fn frame_picture(vtex_c: &[u8], png: &[u8], frame: Frame) -> Result<Fitted, PreviewError> {
    let (mut w, mut h) = crate::shown_size(&parsed(vtex_c, "HDR textures cannot take a PNG")?);
    if w.max(h) <= FLAT {
        // A flat texture grows to the size of what it is given.
        let side = |v: f64| (v.round() as u32).clamp(FLAT, 2048);
        (w, h) = (side(frame.width), side(frame.height));
    }
    framed(png, (w, h), frame)
}

fn framed(png: &[u8], (w, h): (u32, u32), frame: Frame) -> Result<Fitted, PreviewError> {
    let sides = [frame.x, frame.y, frame.width, frame.height];
    if !sides.iter().all(|v| v.is_finite() && v.abs() < 1e7) || frame.width < 0.5 || frame.height < 0.5 {
        return Err(PreviewError::Refused("the chosen part of the picture is empty".into()));
    }
    let unread = |e: image::ImageError| PreviewError::Picture(e.to_string());
    let reader = || ImageReader::new(Cursor::new(png)).with_guessed_format().map_err(|e| PreviewError::Picture(e.to_string()));
    // Asked before the pixels are read.
    let (pw, ph) = reader()?.into_dimensions().map_err(unread)?;
    if u64::from(pw) * u64::from(ph) > MOST {
        return Err(PreviewError::Refused(format!("this picture is {pw} x {ph}, which is too large: make it 8192 x 8192 or smaller")));
    }
    let src = reader()?.decode().map_err(unread)?;
    let (across, down) = (Span::seen(frame.x, frame.width, pw, w), Span::seen(frame.y, frame.height, ph, h));
    Ok((placed(src, across.zip(down), (w, h), frame.fill, frame.sharpen)?, (pw, ph)))
}

/// Along one side: `len` pixels of the picture from `from` on become `size` pixels of the texture at `at`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Span {
    pub from: u32,
    pub len: u32,
    pub at: i64,
    pub size: u32,
}

impl Span {
    /// What is seen of a picture `picture` long when `long` of it from `start` on fill `texture`. None: nothing.
    fn seen(start: f64, long: f64, picture: u32, texture: u32) -> Option<Span> {
        let (a, b) = (start.max(0.0).floor(), (start + long).min(picture.into()).ceil());
        if b <= a {
            return None;
        }
        let to = |v: f64| ((v - start) * f64::from(texture) / long).round();
        Some(Span { from: a as u32, len: (b - a) as u32, at: to(a) as i64, size: (to(b) - to(a)).max(1.0) as u32 })
    }
}

/// `src` drawn on a canvas of `size`, as a PNG.
pub(crate) fn placed(src: DynamicImage, spans: Option<(Span, Span)>, size: (u32, u32), fill: Option<[u8; 3]>, sharpen: bool) -> Result<Vec<u8>, PreviewError> {
    let back = fill.map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
    let mut canvas = RgbaImage::from_pixel(size.0, size.1, Rgba(back));
    if let Some((x, y)) = spans {
        let part = if (x.from, y.from, x.len, y.len) == (0, 0, src.width(), src.height()) { src } else { src.crop_imm(x.from, y.from, x.len, y.len) };
        let mut part = scaled(part.into_rgba8(), x.size, y.size);
        if sharpen && (x.size > x.len || y.size > y.len) {
            part = crisp(&part);
        }
        match fill {
            Some(_) => imageops::overlay(&mut canvas, &part, x.at, y.at),
            None => imageops::replace(&mut canvas, &part, x.at, y.at),
        }
    }
    let mut out = Cursor::new(Vec::new());
    canvas.write_to(&mut out, ImageFormat::Png).map_err(|e| PreviewError::Picture(e.to_string()))?;
    Ok(out.into_inner())
}

/// `src` at another size. A pixel's color counts by how solid it is, so what clear pixels hold does not stain the edge.
fn scaled(src: RgbaImage, w: u32, h: u32) -> RgbaImage {
    if src.dimensions() == (w, h) {
        return src;
    }
    let resized = |i: DynamicImage| i.resize_exact(w, h, FilterType::Lanczos3);
    let solid = src.pixels().all(|p| p.0[3] == 255);
    let weighed = (!solid).then(|| {
        // At half the range: the filter overshoots at edges, and the color must do so with the alpha.
        let half = |c: u8, a: u8| (u32::from(c) * u32::from(a) * 128 / 255) as u16;
        let mut raw = Vec::with_capacity(src.len());
        for &[r, g, b, a] in src.as_chunks::<4>().0 {
            raw.extend([half(r, a), half(g, a), half(b, a), half(255, a)]);
        }
        ImageBuffer::from_raw(src.width(), src.height(), raw).map(|i| resized(DynamicImage::ImageRgba16(i)).into_rgba16())
    });
    let mut out = resized(src.into()).into_rgba8();
    for (p, by) in out.pixels_mut().zip(weighed.flatten().iter().flat_map(|i| i.pixels())) {
        let a = u32::from(by.0[3]);
        for (to, c) in p.0.iter_mut().zip(by.0).take(3) {
            *to = (u32::from(c) * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8);
        }
    }
    out
}

/// Every pixel moved away from its four neighbors, the less the nearer they are to black or white, so that edges get
/// no halo. Clear neighbors do not count.
fn crisp(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    RgbaImage::from_fn(w, h, |x, y| {
        let me = *src.get_pixel(x, y);
        let near = [(x, y.saturating_sub(1)), (x, (y + 1).min(h - 1)), (x.saturating_sub(1), y), ((x + 1).min(w - 1), y)]
            .map(|(x, y)| *src.get_pixel(x, y))
            .map(|p| if p.0[3] == 0 { me } else { p });
        let mut out = me;
        for c in 0..3 {
            let of = |p: &Rgba<u8>| f32::from(p.0[c]) / 255.0;
            let least = near.iter().map(of).fold(of(&me), f32::min);
            let most = near.iter().map(of).fold(of(&me), f32::max);
            if most > 0.0 {
                let room = (least.min(1.0 - most) / most).clamp(0.0, 1.0);
                let by = 0.15 * room.sqrt();
                let sum: f32 = near.iter().map(of).sum();
                out.0[c] = ((of(&me) - by * sum) / (1.0 - 4.0 * by) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const WHOLE: Frame = Frame { x: 0.0, y: 0.0, width: 100.0, height: 100.0, fill: None, sharpen: false };

    fn png(w: u32, h: u32, of: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        RgbaImage::from_fn(w, h, |x, y| Rgba(of(x, y))).write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }
    fn put(png: &[u8], w: u32, h: u32, frame: Frame) -> RgbaImage {
        image::load_from_memory(&framed(png, (w, h), frame).unwrap().0).unwrap().into_rgba8()
    }

    #[test]
    fn the_chosen_part_fills_the_texture() {
        let wide = png(200, 100, |x, _| if x < 100 { RED } else { BLUE });
        let out = put(&wide, 50, 50, Frame { x: 50.0, ..WHOLE });
        assert_eq!((out.get_pixel(5, 25).0, out.get_pixel(45, 25).0), (RED, BLUE));
        // At its own size every pixel stays as it is.
        let noise = png(40, 40, |x, y| [(x * 7) as u8, (y * 5) as u8, (x * y) as u8, 255 - (x * 3) as u8]);
        let whole = image::load_from_memory(&noise).unwrap().into_rgba8();
        assert_eq!(put(&noise, 40, 40, Frame { width: 40.0, height: 40.0, ..WHOLE }), whole);
        let part = put(&noise, 10, 20, Frame { x: 30.0, y: 7.0, width: 10.0, height: 20.0, ..WHOLE });
        assert_eq!(part, imageops::crop_imm(&whole, 30, 7, 10, 20).to_image());
    }

    #[test]
    fn what_lies_outside_the_picture_is_clear_or_filled() {
        let square = png(100, 100, |_, _| RED);
        let wider = Frame { x: -50.0, width: 200.0, ..WHOLE };
        let out = put(&square, 80, 40, wider);
        assert_eq!([5, 19, 20, 59, 60, 75].map(|x| out.get_pixel(x, 20).0), [[0; 4], [0; 4], RED, RED, [0; 4], [0; 4]]);
        let out = put(&square, 80, 40, Frame { fill: Some([1, 2, 3]), ..wider });
        assert_eq!((out.get_pixel(5, 20).0, out.get_pixel(40, 20).0), ([1, 2, 3, 255], RED));
        // Wholly beside it.
        assert!(put(&square, 8, 8, Frame { x: 300.0, ..wider }).pixels().all(|p| p.0 == [0; 4]));
        // The fill shows through the picture too.
        let half = png(8, 8, |_, _| [255, 0, 0, 0]);
        assert!(put(&half, 8, 8, Frame { width: 8.0, height: 8.0, fill: Some([1, 2, 3]), ..WHOLE }).pixels().all(|p| p.0 == [1, 2, 3, 255]));
    }

    #[test]
    fn what_clear_pixels_hold_does_not_stain_the_edge() {
        for hidden in [0, 255] {
            let cut = png(64, 64, |x, _| if x < 32 { [200, 100, 50, 255] } else { [hidden, hidden, hidden, 0] });
            for side in [24, 256] {
                let out = put(&cut, side, side, Frame { width: 64.0, height: 64.0, ..WHOLE });
                let off = |p: &Rgba<u8>| [200, 100, 50].iter().zip(p.0).map(|(a, b): (&u8, u8)| a.abs_diff(b)).max().unwrap();
                let worst = out.pixels().filter(|p| p.0[3] > 8).map(off).max().unwrap();
                assert!(worst <= 2, "{side}, {hidden}: {worst}");
            }
        }
    }

    #[test]
    fn sharpening_moves_edges_and_leaves_flat_parts() {
        let step = png(8, 8, |x, _| if x < 4 { [90, 90, 90, 255] } else { [160, 160, 160, 255] });
        let whole = Frame { width: 8.0, height: 8.0, ..WHOLE };
        let (soft, sharp) = (put(&step, 64, 64, whole), put(&step, 64, 64, Frame { sharpen: true, ..whole }));
        let steepest = |p: &RgbaImage| (24..40).map(|x| p.get_pixel(x + 1, 32).0[0].abs_diff(p.get_pixel(x, 32).0[0])).max();
        assert!(steepest(&sharp) > steepest(&soft), "{:?} {:?}", steepest(&sharp), steepest(&soft));
        assert_eq!((sharp.get_pixel(2, 32).0, sharp.get_pixel(61, 32).0), ([90, 90, 90, 255], [160, 160, 160, 255]));
        // Nothing is enlarged, so nothing is sharpened.
        assert_eq!(put(&step, 8, 8, Frame { sharpen: true, ..whole }), put(&step, 8, 8, whole));
    }

    #[test]
    fn a_frame_without_a_size_and_a_huge_picture_are_refused() {
        let small = png(4, 4, |_, _| RED);
        for (x, width) in [(0.0, 0.0), (0.0, -5.0), (f64::NAN, 5.0), (0.0, f64::INFINITY), (1e9, 5.0)] {
            let e = framed(&small, (4, 4), Frame { x, width, ..WHOLE }).unwrap_err();
            assert!(e.to_string().contains("is empty"), "{x} {width}: {e}");
        }
        // Only the head of a picture of 30000 x 30000.
        let mut huge = small;
        huge[16..24].copy_from_slice(&[0, 0, 0x75, 0x30, 0, 0, 0x75, 0x30]);
        let crc = crc32fast::hash(&huge[12..29]).to_be_bytes();
        huge[29..33].copy_from_slice(&crc);
        let e = framed(&huge, (4, 4), WHOLE).unwrap_err();
        assert!(matches!(&e, PreviewError::Refused(t) if t.contains("30000 x 30000")), "{e}");
    }

    #[test]
    fn a_flat_texture_grows_to_the_part_it_is_given() {
        let flat = crate::tests::vtex(28, 0, (1, 1), 1, &[], &[30, 20, 10, 255]);
        let size = |width, height| {
            let out = frame_picture(&flat, &png(8, 8, |_, _| RED), Frame { width, height, ..WHOLE }).unwrap().0;
            image::load_from_memory(&out).unwrap().into_rgba8().dimensions()
        };
        assert_eq!((size(100.0, 50.0), size(1.0, 9000.0)), ((100, 50), (4, 2048)));
    }
}
