//! A creator's picture framed for a texture: which part of it goes in, on what, and how it is made larger.

use std::io::Cursor;

use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::imageops::{self, FilterType};
use image::{DynamicImage, ImageBuffer, Rgba, RgbaImage};

use crate::alpha_patch::{parsed, Fitted, FLAT};
use crate::PreviewError;

/// The part of a picture that fills a texture, in the picture's own pixels. It may reach past the picture: what is
/// outside gets `fill`, or stays clear.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Red, green and blue behind the picture.
    #[serde(default)]
    pub fill: Option<[u8; 3]>,
    /// Edges are made crisp again where the picture is enlarged.
    #[serde(default)]
    pub sharpen: bool,
}

impl Frame {
    fn is_good(&self) -> bool {
        let all = [self.x, self.y, self.width, self.height];
        all.iter().all(|v| v.is_finite() && v.abs() < 1e7) && self.width >= 0.5 && self.height >= 0.5
    }
}

/// The part `frame` of the picture `png`, made exactly as large as the texture shows it, as a PNG; and the picture's own size.
pub fn frame_picture(vtex_c: &[u8], png: &[u8], frame: Frame) -> Result<Fitted, PreviewError> {
    let (mut w, mut h) = crate::shown_size(&parsed(vtex_c, "HDR textures cannot take a PNG")?);
    // A texture that is one flat color grows to what it is given.
    if w.max(h) <= FLAT {
        let side = |v: f64| (v.round() as u32).clamp(FLAT, 2048);
        (w, h) = (side(frame.width), side(frame.height));
    }
    framed(png, w, h, frame)
}

fn framed(png: &[u8], w: u32, h: u32, frame: Frame) -> Result<Fitted, PreviewError> {
    if !frame.is_good() {
        return Err(PreviewError::Refused("the part of the picture to use is empty".into()));
    }
    let src = image::load_from_memory(png).map_err(|e| PreviewError::Picture(e.to_string()))?;
    let (pw, ph) = (src.width(), src.height());
    let solid = !src.color().has_alpha();
    let (across, down) = (Span::new(frame.x, frame.width, pw, w), Span::new(frame.y, frame.height, ph, h));
    let back = frame.fill.map_or(Rgba([0; 4]), |[r, g, b]| Rgba([r, g, b, 255]));
    let mut canvas = RgbaImage::from_pixel(w, h, back);
    if let (Some(a), Some(d)) = (across, down) {
        let part = src.crop_imm(a.from, d.from, a.len, d.len);
        drop(src);
        let mut small = scaled(part, solid, a.size, d.size);
        if frame.sharpen && (a.size > a.len || d.size > d.len) {
            small = crisp(&small);
        }
        if frame.fill.is_some() {
            imageops::overlay(&mut canvas, &small, a.at, d.at);
        } else {
            imageops::replace(&mut canvas, &small, a.at, d.at);
        }
    }
    let mut out = Cursor::new(Vec::new());
    let fast = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, PngFilter::Adaptive);
    canvas.write_with_encoder(fast).map_err(|e| PreviewError::Picture(e.to_string()))?;
    Ok((out.into_inner(), (pw, ph)))
}

/// The part of one side of the picture that is seen, and where it goes in the texture.
struct Span {
    from: u32,
    len: u32,
    at: i64,
    size: u32,
}

impl Span {
    /// `None` when the frame lies beside the picture.
    fn new(start: f64, long: f64, picture: u32, texture: u32) -> Option<Span> {
        let (a, b) = (start.max(0.0).floor(), (start + long).min(picture.into()).ceil());
        if b <= a {
            return None;
        }
        let times = f64::from(texture) / long;
        let (from, to) = (((a - start) * times).round(), ((b - start) * times).round());
        Some(Span { from: a as u32, len: (b - a) as u32, at: from as i64, size: (to - from).max(1.0) as u32 })
    }
}

/// `part` at another size. Colors of clear pixels do not bleed into the edge: they count by how solid they are.
fn scaled(part: DynamicImage, solid: bool, w: u32, h: u32) -> RgbaImage {
    if (part.width(), part.height()) == (w, h) {
        return part.into_rgba8();
    }
    if solid {
        return imageops::resize(&part.into_rgba8(), w, h, FilterType::Lanczos3);
    }
    let part = part.into_rgba8();
    let weighed: ImageBuffer<Rgba<u16>, Vec<u16>> = ImageBuffer::from_fn(part.width(), part.height(), |x, y| {
        let [r, g, b, a] = part.get_pixel(x, y).0.map(u32::from);
        let by = |c: u32| (c * a * 257 / 255) as u16;
        Rgba([by(r), by(g), by(b), (a * 257) as u16])
    });
    drop(part);
    let big = imageops::resize(&weighed, w, h, FilterType::Lanczos3);
    ImageBuffer::from_fn(w, h, |x, y| {
        let [r, g, b, a] = big.get_pixel(x, y).0.map(u32::from);
        let by = |c: u32| (c * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8);
        Rgba([by(r), by(g), by(b), ((a + 128) / 257) as u8])
    })
}

/// Sharper where there is room for it: each pixel moves away from its four neighbors, less where they already
/// reach black or white, so edges get no halos.
fn crisp(p: &RgbaImage) -> RgbaImage {
    let (w, h) = p.dimensions();
    let (stride, raw) = (w as usize * 4, p.as_raw());
    let mut out = p.clone();
    let px: &mut [u8] = &mut out;
    for y in 0..h as usize {
        let row = y * stride;
        let (up, down) = (if y > 0 { row - stride } else { row }, if y + 1 < h as usize { row + stride } else { row });
        for x in 0..w as usize {
            let (l, r) = (x.saturating_sub(1), (x + 1).min(w as usize - 1));
            for c in 0..3 {
                let at = |start: usize, x: usize| f32::from(raw[start + x * 4 + c]) / 255.0;
                let (me, near) = (at(row, x), [at(up, x), at(down, x), at(row, l), at(row, r)]);
                let least = near.iter().fold(me, |a, &b| a.min(b));
                let most = near.iter().fold(me, |a, &b| a.max(b));
                if most <= 0.0 {
                    continue;
                }
                let by = -0.15 * (least.min(1.0 - most) / most).clamp(0.0, 1.0).sqrt();
                let sum: f32 = near.iter().sum();
                px[row + x * 4 + c] = (((me + by * sum) / (1.0 + 4.0 * by)).clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, of: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        RgbaImage::from_fn(w, h, |x, y| Rgba(of(x, y))).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }
    fn put(png: &[u8], w: u32, h: u32, frame: Frame) -> RgbaImage {
        image::load_from_memory(&framed(png, w, h, frame).unwrap().0).unwrap().into_rgba8()
    }
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    #[test]
    fn a_part_fills_the_texture_and_nothing_is_stretched() {
        // Left half red, right half blue; the middle square of a wide picture.
        let wide = png(200, 100, |x, _| if x < 100 { RED } else { BLUE });
        let out = put(&wide, 50, 50, Frame { x: 50.0, y: 0.0, width: 100.0, height: 100.0, fill: None, sharpen: false });
        assert_eq!((out.dimensions(), out.get_pixel(5, 25).0, out.get_pixel(45, 25).0), ((50, 50), RED, BLUE));
    }

    #[test]
    fn what_lies_outside_the_picture_is_clear_or_filled() {
        let square = png(100, 100, |_, _| RED);
        let whole = Frame { x: -50.0, y: 0.0, width: 200.0, height: 100.0, fill: None, sharpen: false };
        let out = put(&square, 80, 40, whole);
        assert_eq!((out.get_pixel(5, 20).0[3], out.get_pixel(40, 20).0, out.get_pixel(75, 20).0[3]), (0, RED, 0));
        let out = put(&square, 80, 40, Frame { fill: Some([1, 2, 3]), ..whole });
        assert_eq!((out.get_pixel(5, 20).0, out.get_pixel(40, 20).0), ([1, 2, 3, 255], RED));
        // Wholly beside it.
        let out = put(&square, 8, 8, Frame { x: 300.0, ..whole });
        assert!(out.pixels().all(|p| p.0 == [0; 4]));
    }

    #[test]
    fn clear_pixels_leave_no_dark_edge() {
        // Red, and clear black beside it.
        let cut = png(64, 64, |x, _| if x < 32 { RED } else { [0, 0, 0, 0] });
        let out = put(&cut, 256, 256, Frame { x: 0.0, y: 0.0, width: 64.0, height: 64.0, fill: None, sharpen: false });
        assert!(out.pixels().filter(|p| p.0[3] > 8).all(|p| p.0[0] > 245 && p.0[1] < 8), "the edge stays red");
    }

    #[test]
    fn sharpening_moves_edges_and_leaves_flat_parts() {
        let step = png(8, 8, |x, _| if x < 4 { [90, 90, 90, 255] } else { [160, 160, 160, 255] });
        let whole = Frame { x: 0.0, y: 0.0, width: 8.0, height: 8.0, fill: None, sharpen: false };
        let (soft, sharp) = (put(&step, 64, 64, whole), put(&step, 64, 64, Frame { sharpen: true, ..whole }));
        let slope = |p: &RgbaImage| (24..40).map(|x| (i32::from(p.get_pixel(x + 1, 32).0[0]) - i32::from(p.get_pixel(x, 32).0[0])).abs()).max();
        assert!(slope(&sharp) > slope(&soft), "{:?} {:?}", slope(&sharp), slope(&soft));
        assert_eq!((sharp.get_pixel(2, 32).0, sharp.get_pixel(61, 32).0), ([90, 90, 90, 255], [160, 160, 160, 255]));
    }

    #[test]
    fn an_empty_frame_is_refused() {
        for frame in [
            Frame { x: 0.0, y: 0.0, width: 0.0, height: 5.0, fill: None, sharpen: false },
            Frame { x: f64::NAN, y: 0.0, width: 5.0, height: 5.0, fill: None, sharpen: false },
        ] {
            assert!(framed(&png(4, 4, |_, _| RED), 4, 4, frame).is_err());
        }
    }
}
