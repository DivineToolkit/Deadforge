//! Particle recolor core.
//!
//! Works on a `serde_json::Value` tree (KV3 is JSON-like). A thin adapter turns the KV3 value
//! into this tree. Nothing here touches files.

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod adapter;
pub mod anim;
pub mod heat;
pub mod model_swap;
pub use adapter::{
    data_document, data_document_with, data_json, empty_typed, encode_kept, hide_vpcf, lenient, mended, raw_json, recolor_vpcf, scan_vpcf, to_json, Patched,
    PARALLEL_MAX_HEAP,
};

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
    /// Nearest `_class` above it, for example `C_INIT_RandomColor`.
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

const WORDS: [&str; 2] = ["color", "tint"];
// Fields that hold a color name but are not a color value.
const SKIP: [&str; 4] = ["scale", "bias", "blend", "bits"];

fn is_color_key(k: &str) -> bool {
    let l = k.to_ascii_lowercase();
    WORDS.iter().any(|w| l.contains(w)) && !SKIP.iter().any(|w| l.contains(w))
}

/// `[r,g,b]` or `[r,g,b,a]` of numbers that look like a color, and how they are stored.
fn read_color(v: &Value) -> Option<([u8; 3], Scale)> {
    let a = v.as_array()?;
    if a.len() != 3 && a.len() != 4 {
        return None;
    }
    let n: Vec<f64> = a.iter().map(Value::as_f64).collect::<Option<_>>()?;
    if n.iter().any(|x| !x.is_finite() || *x < 0.0) {
        return None;
    }
    let all_whole = n.iter().all(|x| x.fract() == 0.0);
    if all_whole && n.iter().all(|x| *x <= 255.0) && n.iter().any(|x| *x > 1.0) {
        return Some(([n[0] as u8, n[1] as u8, n[2] as u8], Scale::Bytes));
    }
    if n.iter().all(|x| *x <= 1.0) && !all_whole {
        let b = |x: f64| (x * 255.0).round() as u8;
        return Some(([b(n[0]), b(n[1]), b(n[2])], Scale::Unit));
    }
    None
}

/// Every color-looking array under a color-named field.
pub fn scan(root: &Value) -> Vec<Slot> {
    let mut out = Vec::new();
    walk(root, String::new(), None, &mut out);
    out
}

fn walk(v: &Value, path: String, class: Option<&str>, out: &mut Vec<Slot>) {
    match v {
        Value::Object(m) => {
            let here = m.get("_class").and_then(Value::as_str).or(class);
            for (k, child) in m {
                let p = format!("{path}/{}", k.replace('~', "~0").replace('/', "~1"));
                if is_color_key(k) {
                    if let Some((rgb, scale)) = read_color(child) {
                        out.push(Slot { path: p, class: here.map(str::to_owned), field: k.clone(), rgb, scale });
                        continue;
                    }
                }
                walk(child, p, here, out);
            }
        }
        Value::Array(a) => {
            for (i, child) in a.iter().enumerate() {
                walk(child, format!("{path}/{i}"), class, out);
            }
        }
        _ => {}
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

fn write_color(arr: &mut [Value], rgb: [u8; 3], scale: Scale) {
    for (i, c) in rgb.iter().enumerate() {
        arr[i] = match scale {
            Scale::Bytes => Value::from(*c as u64),
            Scale::Unit => Value::from((*c as f64 / 255.0 * 1e6).round() / 1e6),
        };
    }
}

/// Recolor in place. `only` limits it to those slot paths (None = every slot found).
/// Alpha (the fourth number) is never touched. Returns how many colors changed.
pub fn recolor(root: &mut Value, t: &Tweak, only: Option<&[String]>) -> usize {
    let mut changed = 0;
    for slot in scan(root) {
        if let Some(list) = only {
            if !list.contains(&slot.path) {
                continue;
            }
        }
        let new = tweak_rgb(slot.rgb, t);
        if new == slot.rgb {
            continue;
        }
        if let Some(Value::Array(a)) = root.pointer_mut(&slot.path) {
            write_color(a, new, slot.scale);
            changed += 1;
        }
    }
    changed
}

/// Set every chosen color to exactly this one (keeps each color's brightness shape if `keep_value`).
pub fn set_color(root: &mut Value, to: [u8; 3], keep_value: bool, only: Option<&[String]>) -> usize {
    let mut changed = 0;
    let (th, ts, tv) = rgb_to_hsv(to);
    for slot in scan(root) {
        if let Some(list) = only {
            if !list.contains(&slot.path) {
                continue;
            }
        }
        let new = if keep_value {
            let (_, _, v) = rgb_to_hsv(slot.rgb);
            hsv_to_rgb(th, ts, v)
        } else {
            let _ = tv;
            to
        };
        if new == slot.rgb {
            continue;
        }
        if let Some(Value::Array(a)) = root.pointer_mut(&slot.path) {
            write_color(a, new, slot.scale);
            changed += 1;
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Value {
        json!({
            "m_Renderers": [{ "_class": "C_OP_RenderSprites", "m_flOverbrightFactor": 2.0 }],
            "m_Initializers": [
                { "_class": "C_INIT_RandomColor", "m_ColorMin": [255, 0, 0, 255], "m_ColorMax": [200, 20, 20, 255] },
                { "_class": "C_INIT_RandomLifeTime", "m_fLifetimeMin": 1.0 }
            ],
            "m_Operators": [
                { "_class": "C_OP_ColorInterpolate", "m_ColorFade": [255, 128, 0], "m_flFadeStartTime": 0.5 },
                { "_class": "C_OP_Other", "m_flColorScale": [2, 3, 4] },
                { "_class": "C_OP_Unit", "m_vTint": [1.0, 0.5, 0.25] }
            ],
            "m_ConstantColor": [10, 20, 30, 255]
        })
    }

    #[test]
    fn scan_finds_colors_and_their_class() {
        let s = scan(&sample());
        let paths: Vec<_> = s.iter().map(|x| x.path.as_str()).collect();
        assert!(paths.contains(&"/m_Initializers/0/m_ColorMin"));
        assert!(paths.contains(&"/m_Initializers/0/m_ColorMax"));
        assert!(paths.contains(&"/m_Operators/0/m_ColorFade"));
        assert!(paths.contains(&"/m_ConstantColor"));
        assert!(paths.contains(&"/m_Operators/2/m_vTint"));
        assert!(!paths.iter().any(|p| p.contains("ColorScale")), "scale is not a color");
        assert!(!paths.iter().any(|p| p.contains("Lifetime")));
        let min = s.iter().find(|x| x.field == "m_ColorMin").unwrap();
        assert_eq!(min.class.as_deref(), Some("C_INIT_RandomColor"));
        assert_eq!(min.rgb, [255, 0, 0]);
        assert_eq!(min.scale, Scale::Bytes);
        let unit = s.iter().find(|x| x.field == "m_vTint").unwrap();
        assert_eq!((unit.scale, unit.rgb), (Scale::Unit, [255, 128, 64]));
    }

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

    #[test]
    fn recolor_changes_only_colors_and_keeps_alpha() {
        let mut v = sample();
        let n = recolor(&mut v, &Tweak { hue_shift: 120.0, ..Tweak::default() }, None);
        assert!(n >= 4);
        assert_eq!(v["m_Initializers"][0]["m_ColorMin"], json!([0, 255, 0, 255]));
        assert_eq!(v["m_Initializers"][1]["m_fLifetimeMin"], json!(1.0));
        assert_eq!(v["m_Operators"][1]["m_flColorScale"], json!([2, 3, 4]));
        assert_eq!(v["m_ConstantColor"][3], json!(255));
    }

    #[test]
    fn recolor_can_be_limited_to_chosen_slots() {
        let mut v = sample();
        let only = vec!["/m_ConstantColor".to_string()];
        let n = recolor(&mut v, &Tweak { hue_shift: 120.0, ..Tweak::default() }, Some(&only));
        assert_eq!(n, 1);
        assert_eq!(v["m_Initializers"][0]["m_ColorMin"], json!([255, 0, 0, 255]));
    }

    #[test]
    fn unit_colors_stay_fractions() {
        let mut v = sample();
        recolor(&mut v, &Tweak { hue_shift: 120.0, ..Tweak::default() }, None);
        let a = v["m_Operators"][2]["m_vTint"].as_array().unwrap();
        assert!(a.iter().all(|x| x.as_f64().unwrap() <= 1.0));
    }

    #[test]
    fn set_color_keeps_brightness_when_asked() {
        let mut v = sample();
        set_color(&mut v, [0, 0, 255], true, None);
        let c = &v["m_ConstantColor"];
        assert_eq!(c[0], json!(0));
        assert_eq!(c[2], json!(30), "dim stays dim");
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
