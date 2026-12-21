//! Particle effects: colour maths, and the edits made through `s2-particle`.
//!
//! The JSON tree of `data_json` is for reading only (the page and its preview).

use serde::{Deserialize, Serialize};

mod adapter;
pub mod anim;
pub mod heat;
pub mod model_swap;
mod particle;
pub use adapter::{data_json, hide_vpcf, raw_json, to_json, PARALLEL_MAX_HEAP};
pub use particle::{recolor_vpcf, scan_vpcf, Patched};

/// How a color is stored in the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    /// Whole numbers 0..=255 (`m_ConstantColor`, `m_ColorMin`).
    Bytes,
    /// Fractions 0.0..=1.0.
    Unit,
}

/// One color found in the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Slot {
    /// JSON pointer to the array, for example `/m_Initializers/3/m_ColorMin`.
    pub path: String,
    /// Class of the object the colour is set on, for example `C_INIT_RandomColor`.
    pub class: Option<String>,
    /// Name of the field, for example `m_ColorMin`.
    pub field: String,
    /// Red, green, blue as 0..=255 whatever the storage scale.
    pub rgb: [u8; 3],
    pub scale: Scale,
}

/// What to do to every chosen color. Applied in this order: hue, saturation, brightness, tint.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Tweak {
    /// Degrees, -180..=180.
    pub hue_shift: f64,
    /// 1.0 = same.
    pub saturation: f64,
    /// 1.0 = same.
    pub brightness: f64,
    /// Mix toward this color, `[r, g, b, amount 0..=1]`. Amount 0 = off.
    pub tint: Option<[f64; 4]>,
}

impl Default for Tweak {
    fn default() -> Self {
        Tweak { hue_shift: 0.0, saturation: 1.0, brightness: 1.0, tint: None }
    }
}

pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f64, f64, f64) {
    let [r, g, b] = rgb.map(|x| x as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d).rem_euclid(6.0))
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

pub fn hsv_to_rgb(h: f64, s: f64, v: f64) -> [u8; 3] {
    let h = h.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|p| ((p + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// Apply a tweak to one color.
pub fn tweak_rgb(rgb: [u8; 3], t: &Tweak) -> [u8; 3] {
    let (h, s, v) = rgb_to_hsv(rgb);
    let out = hsv_to_rgb(h + t.hue_shift, (s * t.saturation).clamp(0.0, 1.0), (v * t.brightness).clamp(0.0, 1.0));
    match t.tint {
        Some([r, g, b, amt]) if amt > 0.0 => {
            let a = amt.clamp(0.0, 1.0);
            let mix = |o: u8, to: f64| (o as f64 + (to.clamp(0.0, 255.0) - o as f64) * a).round() as u8;
            [mix(out[0], r), mix(out[1], g), mix(out[2], b)]
        }
        _ => out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_round_trip() {
        for rgb in [[255, 0, 0], [12, 200, 99], [0, 0, 0], [255, 255, 255], [10, 20, 30]] {
            let (h, s, v) = rgb_to_hsv(rgb);
            assert_eq!(hsv_to_rgb(h, s, v), rgb);
        }
    }

    #[test]
    fn hue_shift_turns_red_to_green_and_blue() {
        let t = |d| Tweak { hue_shift: d, ..Tweak::default() };
        assert_eq!(tweak_rgb([255, 0, 0], &t(120.0)), [0, 255, 0]);
        assert_eq!(tweak_rgb([255, 0, 0], &t(240.0)), [0, 0, 255]);
        assert_eq!(tweak_rgb([255, 0, 0], &t(-120.0)), [0, 0, 255]);
        assert_eq!(tweak_rgb([77, 77, 77], &t(90.0)), [77, 77, 77], "grey stays grey");
    }

    #[test]
    fn saturation_brightness_and_tint() {
        let g = Tweak { saturation: 0.0, ..Tweak::default() };
        assert_eq!(tweak_rgb([255, 0, 0], &g), [255, 255, 255]);
        let dark = Tweak { brightness: 0.5, ..Tweak::default() };
        assert_eq!(tweak_rgb([200, 100, 0], &dark), [100, 50, 0]);
        let tint = Tweak { tint: Some([0.0, 0.0, 255.0, 1.0]), ..Tweak::default() };
        assert_eq!(tweak_rgb([255, 0, 0], &tint), [0, 0, 255]);
    }
}

/// How "hot" a color is, 0 (cold) ..= 1 (hot). `warmth`: by its hue (red/orange/yellow hot,
/// blue/cyan cold, grays in between); else by its brightness (bright = hot, like glowing metal).
pub fn heat_of(rgb: [u8; 3], warmth: bool) -> f64 {
    if warmth {
        let (h, s, _) = rgb_to_hsv(rgb);
        let w = ((h - 30.0).to_radians().cos() + 1.0) / 2.0;
        0.5 + (w - 0.5) * s.clamp(0.0, 1.0)
    } else {
        (0.2126 * rgb[0] as f64 + 0.7152 * rgb[1] as f64 + 0.0722 * rgb[2] as f64) / 255.0
    }
}

/// Palette recolor: every color moves to the palette by how hot it is, so the hottest parts
/// of the effect take the first palette color and the coldest the last, with smooth blends in
/// between (never a random jump). `lo`/`hi` = the coldest and hottest heat in the effect, so
/// the whole palette gets used. `keep_brightness` keeps each color's own brightness.
pub fn palette_rgb(rgb: [u8; 3], colors: &[[u8; 3]], warmth: bool, lo: f64, hi: f64, keep_brightness: bool) -> [u8; 3] {
    if colors.is_empty() {
        return rgb;
    }
    let t = if hi - lo > 1e-6 { ((heat_of(rgb, warmth) - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 1.0 };
    // Hot (t = 1) is the first color.
    let x = (1.0 - t) * (colors.len() - 1) as f64;
    let i = (x.floor() as usize).min(colors.len() - 1);
    let j = (i + 1).min(colors.len() - 1);
    let f = x - i as f64;
    let mix = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * f).round().clamp(0.0, 255.0) as u8;
    let out = [mix(colors[i][0], colors[j][0]), mix(colors[i][1], colors[j][1]), mix(colors[i][2], colors[j][2])];
    if keep_brightness {
        let (h, s, _) = rgb_to_hsv(out);
        let (_, _, v) = rgb_to_hsv(rgb);
        hsv_to_rgb(h, s, v)
    } else {
        out
    }
}
