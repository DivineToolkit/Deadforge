//! A game material as a glTF one: which picture goes where, and what the numbers become.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, RgbaImage};
use s2_material::alpha::{color_alpha, AlphaMeaning, AlphaMode};
use s2_material::expr::{attribute_hash, evaluate, EvalError, Expr, Inputs, Op, Slot, Want, FUNCTIONS};
use s2_material::packing::{normal_slot, unpack_normal_alpha_green, unpack_normal_roughness, NormalPacking};
use s2_material::{Kind, Material, Value};
use s2_texture::{Pixels, Texture};
use serde_json::{json, Map, Value as Json};

use crate::glb::Glb;
use crate::guard::contained;
use crate::{compiled, file_name, sized, FileResolver};

/// What the colours of a mesh's vertices do to the material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Paint {
    None,
    /// A tint of this strength; `opacity` when alpha thins the material out.
    Tint {
        strength: f32,
        opacity: bool,
    },
    /// A tint whose alpha is its own strength.
    Layer {
        strength: f32,
    },
}

pub(crate) struct Surface {
    pub gltf: Json,
    pub paint: Paint,
    /// Its solid outline takes the painted colour as it is, which `paint` changes.
    pub painted_line: bool,
    /// Some of its textures lie by the second set of coordinates.
    pub second_uv: bool,
}

/// How a texture holds a normal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Packed {
    /// x and y in red and green.
    Plain,
    HemiOct,
    AlphaGreen,
}

/// The bits of a number, to sort by.
type Bits = u32;

/// Which texels of a colour a tint reaches.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Mask {
    /// The red of a mask texture.
    Red(String),
    /// The alpha of a layer's colour texture, through its contrast and brightness.
    Alpha(String, [Bits; 2]),
}

/// A material's colour tint, linear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Tint {
    rgb: [Bits; 3],
    /// 0 multiplies, 1 keeps the luminance, 2 multiplies twice over.
    mode: i32,
}

impl Tint {
    /// From the stored sRGB value, as `SrgbGammaToLinear` in the shader's expression reads it.
    fn new(stored: [f32; 3], mode: i32) -> Self {
        Tint { rgb: stored.map(|v| linear(v).to_bits()), mode }
    }

    /// What `MatrixColorTint3(tint, 0.85, mode)` makes of a linear colour.
    fn apply(self, c: [f32; 3]) -> [f32; 3] {
        let t = self.rgb.map(f32::from_bits);
        match self.mode {
            0 => std::array::from_fn(|k| c[k] * t[k]),
            1 => {
                let (hi, lo) = (t[0].max(t[1]).max(t[2]), t[0].min(t[1]).min(t[2]));
                let chroma = if hi == 0.0 { 0.0 } else { (hi - lo) / hi };
                let light = 0.85 * chroma * chroma;
                let (of_c, of_t) = (grey(c), grey(t));
                std::array::from_fn(|k| (1.0 - chroma) * (c[k] - of_c) + (1.0 - light) * of_c + chroma * (t[k] - of_t) + light * of_t)
            }
            2 => std::array::from_fn(|k| c[k] * t[k] * 2.0),
            _ => c,
        }
    }

    fn changes_nothing(self) -> bool {
        self.mode != 2 && self.rgb.map(f32::from_bits) == [1.0; 3]
    }
}

/// The engine's grey of a linear colour.
fn grey(v: [f32; 3]) -> f32 {
    let luma = [0.2125f32, 0.7154, 0.0721];
    let long: f32 = luma.iter().map(|x| x * x).sum();
    (0..3).map(|k| v[k] * luma[k] * luma[k] / long).sum()
}

/// A colour texture's contrast, saturation and brightness, linear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Levels {
    by: [Bits; 3],
    /// The texture's mean colour, where contrast changes nothing.
    mean: [Bits; 3],
}

impl Levels {
    /// What `MatrixColorCorrect2(by, mean)` makes of a linear colour.
    fn apply(self, c: [f32; 3]) -> [f32; 3] {
        let ([contrast, saturation, brightness], mean) = (self.by.map(f32::from_bits), self.mean.map(f32::from_bits));
        let c: [f32; 3] = std::array::from_fn(|k| (c[k] - mean[k]) * contrast + mean[k]);
        let y = grey(c);
        c.map(|v| (y + (v - y) * saturation) * brightness)
    }
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// A linear value as an sRGB byte.
fn encoded(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 { v * 12.92 } else { v.powf(1.0 / 2.4) * 1.055 - 0.055 };
    (v * 255.0).round() as u8
}

/// A colour texture with the material's tint where its mask lets it through.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Coat {
    /// White when there is none.
    file: Option<String>,
    levels: Option<Levels>,
    tint: Tint,
    mask: Option<Mask>,
}

/// `pbr.vfx` self illumination, as it is on average.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Glow {
    mask: String,
    /// As stored: the shader converts nothing.
    tint: [Bits; 3],
    /// How much of the glow takes the colour under it.
    albedo: Bits,
    scale: Bits,
    /// The most the colour under it reaches, 1 or more.
    peak: Bits,
}

impl Glow {
    /// What the emissive factor multiplies the picture by, so that no texel leaves it.
    fn strength(&self) -> f32 {
        let tint = self.tint.map(f32::from_bits).into_iter().fold(1.0, f32::max);
        f32::from_bits(self.scale).max(1.0) * tint * f32::from_bits(self.peak)
    }

    /// Whether the glow has another colour than what it lies on.
    fn covers(&self) -> bool {
        f32::from_bits(self.scale) > 0.0 && (self.tint.map(f32::from_bits) != [1.0; 3] || f32::from_bits(self.albedo) != 1.0)
    }

    /// The colour that is lit, of a texel of this colour and mask: `lerp(albedo, G, saturate(scale) * mask)`.
    fn under(&self, albedo: [f32; 3], mask: f32) -> [f32; 3] {
        let (tint, share, scale) = (self.tint.map(f32::from_bits), f32::from_bits(self.albedo), f32::from_bits(self.scale));
        let t = scale.clamp(0.0, 1.0) * mask;
        std::array::from_fn(|k| {
            let glow = tint[k] + (tint[k] * albedo[k] - tint[k]) * share;
            albedo[k] + (glow - albedo[k]) * t
        })
    }

    /// Linear light off that texel.
    fn emitted(&self, albedo: [f32; 3], mask: f32) -> [f32; 3] {
        self.under(albedo, mask).map(|c| c * f32::from_bits(self.scale) * mask)
    }
}

/// One picture of the file, by what it is made of.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Picture {
    Plain(String),
    /// Without its alpha, which holds something else.
    Opaque(String),
    /// A finished colour, a glow's mixed in, without its alpha when `opaque`.
    Finished {
        coat: Coat,
        glow: Option<Glow>,
        opaque: bool,
    },
    Glow {
        coat: Coat,
        glow: Glow,
    },
    /// What a finished colour has above 1, as a share of `most`.
    Over {
        coat: Coat,
        glow: Option<Glow>,
        most: Bits,
    },
    /// Nothing when it is only a placeholder.
    Large(String),
    /// `small` keeps a placeholder.
    Normal {
        file: String,
        small: bool,
        packed: Packed,
        /// Scales x and y.
        strength: Bits,
    },
    /// Roughness in green and metalness in blue, each from a channel of a texture.
    MetalRough {
        rough: Option<(String, usize)>,
        /// Contrast and brightness of the roughness.
        levels: [Bits; 2],
        metal: Option<(String, usize)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Alpha {
    Opaque,
    Mask,
    Blend,
}

struct Sheen {
    tint: Tint,
    /// These two are in the picture already when there is one.
    color: [f32; 3],
    roughness: f32,
}

/// What a material says, before any picture is read.
struct Look {
    tint: Tint,
    mask: Option<Mask>,
    /// The colour texture the tint goes on.
    color: Option<String>,
    /// Contrast, saturation and brightness of that texture, when they change it.
    levels: Option<[f32; 3]>,
    alpha: Alpha,
    /// The alpha a cut-out starts at.
    cutoff: f32,
    opacity: f32,
    both_sides: bool,
    metal: f32,
    rough: f32,
    unlit: bool,
    /// Adds to what lies behind it instead of covering it.
    additive: bool,
    /// Seen through, and yet it hides what is drawn after it.
    hides: bool,
    /// Only its nearest surface is seen.
    depth_first: bool,
    /// What the colour is multiplied by over what a factor holds.
    gain: f32,
    /// How strongly glass bends light.
    glass: Option<f32>,
    glow: [f32; 3],
    glow_scale: f32,
    /// Its picture is made with the colour's.
    lit: Option<Glow>,
    /// The same glow in numbers, when no picture can hold it: it moves, or the page has to mix it.
    live: Option<Json>,
    /// A second texture over the colour, that the page lays on.
    detail: Option<Json>,
    /// How the opacity's two textures lie and mix.
    veil: Option<Json>,
    sheen: Option<Sheen>,
    paint: Paint,
    ints: Map<String, Json>,
    vectors: Map<String, Json>,
    /// What moves: how textures lie and scroll, and numbers as formulas of time.
    moving: Map<String, Json>,
    /// How far above 1 the colour can go.
    over: f32,
    /// The uses that lie by the second set of coordinates.
    second: Vec<&'static str>,
    /// Use and picture.
    pictures: BTreeMap<&'static str, Picture>,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            tint: Tint::new([1.0; 3], 0),
            mask: None,
            color: None,
            levels: None,
            alpha: Alpha::Opaque,
            cutoff: 0.5,
            opacity: 1.0,
            both_sides: false,
            metal: 0.0,
            rough: 1.0,
            unlit: false,
            additive: false,
            hides: false,
            depth_first: false,
            gain: 1.0,
            glass: None,
            glow: [1.0; 3],
            glow_scale: 1.0,
            lit: None,
            live: None,
            detail: None,
            veil: None,
            sheen: None,
            paint: Paint::Tint { strength: 1.0, opacity: false },
            ints: Map::new(),
            vectors: Map::new(),
            moving: Map::new(),
            over: 0.0,
            second: Vec::new(),
            pictures: BTreeMap::new(),
        }
    }
}

/// The names the page's character shading reads.
const EXTRA_INTS: [&str; 6] = [
    "F_USE_NPR_LIGHTING",
    "F_DISABLE_NPR_OUTLINE",
    "F_NO_SPECULAR_AT_FULL_ROUGHNESS",
    "F_CLOAK",
    SOLID,
    // The page only says that it does not follow it.
    "F_USE_FRONT_FACE_NORMALS_FOR_BACK_FACES",
];
/// An outline that multiplies what is behind it by its tint, a stored sRGB colour, and how much of the painted colour that takes.
const SOLID: &str = "F_SOLID_COLOR_OUTLINE";
const SOLID_TINT: &str = "g_vSolidOutlineTint1";
const SOLID_PAINT: &str = "g_fSolidOutlineVertexColorTint1";
/// What a glass that is no metal reflects, seen straight on.
const REFLECTS: &str = "g_flGlassReflectance1";
/// Of the outline, when the material sets its own.
const THICKNESS: &str = "g_flOverrideNprOutlineThickness1";
const EXTRA_VECTORS: [&str; 2] = ["TextureNprOutlineMask1", "TextureRimLightMask1"];
const EXTRA_TEXTURES: [&str; 3] = ["g_tNprOutlineMask", "g_tTintMaskRimLightMask", "g_tNprTransmissiveColor"];
/// How much of a glass is glass.
const GLASS: &str = "g_tGlass";
/// How far it bends what lies behind, how wide it blurs that when smooth and when rough, and the grain of the blur.
const SEEN: &str = "seen through";
/// The uses that can take the second set of coordinates here, by the game's names for them.
const SECOND: [(&str, &str); 6] = [
    ("occlusion", "AmbientOcclusion"),
    ("glow", "SelfIllum"),
    ("outline", "NprOutlineMask"),
    ("opacity", "Translucency"),
    ("veil", "AltTranslucency"),
    ("detail", "Detail"),
];
/// How much of a glow takes the colour under it.
const SHARE: &str = "g_flSelfIllumAlbedoFactor1";

/// The functions the page's `valueAt` does not know: chance, textures and matrices.
const NOT_ON_PAGE: [&str; 16] = [
    "random",
    "TextureSize",
    "TextureAverageColor",
    "MatrixIdentity",
    "MatrixScale",
    "MatrixTranslate",
    "MatrixAxisAngle",
    "MatrixAxisToAxis",
    "MatrixMultiply",
    "MatrixColorCorrect",
    "MatrixColorCorrect2",
    "MatrixColorTint",
    "MatrixColorTint2",
    "MatrixColorTint3",
    "MakeOrthonormalRight",
    "MakeOrthonormalForward",
];
/// The engine clamps a glow's scale; the shader has none of its own.
const GLOW_SCALE: [f32; 2] = [0.0, 10.0];
/// The shader's own limits, which the engine holds a formula to as well.
const SPEED: [f32; 2] = [-10.0, 10.0];
const GROWN: [f32; 2] = [0.0, 8.0];
/// What reaches the shader through its own formulas has no limits. Infinity has no place in JSON.
const UNBOUND: [f32; 2] = [f32::MIN, f32::MAX];
const THIN: [f32; 2] = [-8.0, 8.0];

/// What became of a formula of time.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Use {
    Followed,
    Averaged,
}

/// A material's values, and which of its formulas were put to use.
struct Params<'a>(&'a Material<'a>, RefCell<BTreeMap<String, Use>>);

impl<'a> Params<'a> {
    fn new(m: &'a Material<'a>) -> Self {
        Params(m, RefCell::default())
    }
    fn on(&self, name: &str) -> bool {
        self.int(name).is_some_and(|v| v > 0)
    }
    fn int(&self, name: &str) -> Option<i32> {
        match self.0.get(Kind::Int, name) {
            Some(Value::Int(v)) => Some(v),
            _ => None,
        }
    }
    fn float(&self, name: &str) -> Option<f32> {
        match self.0.get(Kind::Float, name) {
            Some(Value::Float(v)) if v.is_finite() => Some(v),
            _ => None,
        }
    }
    fn vector(&self, name: &str) -> Option<[f32; 4]> {
        match self.0.get(Kind::Vector, name) {
            Some(Value::Vector(v)) if v.iter().all(|x| x.is_finite()) => Some(v),
            _ => None,
        }
    }
    fn rgb(&self, name: &str) -> Option<[f32; 3]> {
        self.vector(name).map(|[r, g, b, _]| [r, g, b])
    }
    /// What the material's expression makes of a number, within `range` and averaged over time. `None` without one,
    /// or where it needs what only the game knows.
    fn played(&self, name: &str, range: [f32; 2]) -> Option<f32> {
        const TIMES: usize = 1000;
        let Some(Value::Expression(code)) = self.0.get(Kind::Dynamic, name) else { return None };
        // A step that no usual period is a multiple of.
        let values = (0..TIMES).map(|i| match evaluate(code, &self.at(i as f32 * 0.0971), Want::Value).ok()?.value {
            Slot::Value([v, ..]) if v.is_finite() => Some(v.clamp(range[0], range[1])),
            _ => None,
        });
        let mean = values.sum::<Option<f32>>()? / TIMES as f32;
        self.1.borrow_mut().entry(name.to_string()).or_insert(Use::Averaged);
        Some(mean)
    }
    /// The clock, as the function and as the attribute the engine sets for every view.
    fn at(&self, time: f32) -> Inputs<'_> {
        Inputs::with_material(self.0).attribute("time", Slot::Value([time; 4])).time(time)
    }
    /// A vector's expression when nothing in it changes, else the constant.
    fn settled(&self, name: &str) -> Option<[f32; 3]> {
        if let Some(Value::Expression(code)) = self.0.get(Kind::Dynamic, name) {
            if let Ok(s2_material::expr::Evaluated { value: Slot::Value([x, y, z, _]), constant: true }) = evaluate(code, &self.at(0.0), Want::Value) {
                return Some([x, y, z]).filter(|v| v.iter().all(|x| x.is_finite()));
            }
        }
        self.rgb(name)
    }
    /// An expression of time alone, for the page to follow.
    fn curve(&self, name: &str, range: [f32; 2]) -> Option<Json> {
        self.lane(name, range, 0)
    }
    /// The same for one number of a vector.
    fn lane(&self, name: &str, range: [f32; 2], lane: usize) -> Option<Json> {
        self.played(name, range)?;
        let Some(Value::Expression(code)) = self.0.get(Kind::Dynamic, name) else { return None };
        let expr = Expr::decode(code).ok()?;
        if !expr.ops().iter().any(|(_, op)| is_clock(op)) {
            return None;
        }
        let mut out = page_code(&expr)?;
        if lane > 0 {
            out.push(format!("swizzle {}", lane * 0b0101_0101).into());
        }
        out.extend([range[0].into(), range[1].into(), "clamp".into()]);
        self.1.borrow_mut().insert(name.to_string(), Use::Followed);
        Some(Json::Array(out))
    }
    /// Its formula, else its number.
    fn curve_or(&self, name: &str, range: [f32; 2], number: f32) -> Json {
        self.curve(name, range).unwrap_or_else(|| number.into())
    }
    /// Two numbers, each its formula or what is stored; `None` when both are `none`.
    fn pair(&self, name: &str, range: [f32; 2], none: f32) -> Option<Json> {
        if let (Some(x), Some(y)) = (self.lane(name, range, 0), self.lane(name, range, 1)) {
            return Some(json!([x, y]));
        }
        let [x, y, ..] = self.vector(name)?;
        let v = [x, y].map(|v| v.clamp(range[0], range[1]));
        (v != [none; 2]).then(|| json!(v))
    }
    /// How a texture lies on the mesh and scrolls over it; `None` when it does neither. `end` is what its names end in.
    fn flow(&self, texture: &str, scroll: &str, end: &str) -> Option<Json> {
        let mut out = Map::new();
        let mut put = |key: &str, v: Option<Json>| out.extend(v.map(|v| (key.to_string(), v)));
        if let Some(speed) = self.pair(&format!("g_v{scroll}ScrollSpeed{end}"), SPEED, 0.0) {
            put("speed", Some(speed));
            put("every", self.float(&format!("g_fl{scroll}ScrollQuantize{end}")).filter(|v| *v != 0.0).map(Json::from));
        }
        if self.on("F_ENABLE_TEXTURE_TRANSFORMS") {
            let angle = format!("g_fl{texture}Rotation{end}");
            put("scale", self.pair(&format!("g_v{texture}Scale{end}"), UNBOUND, 1.0));
            put("shift", self.pair(&format!("g_v{texture}Offset{end}"), UNBOUND, 0.0));
            put("angle", self.curve(&angle, UNBOUND).or_else(|| self.float(&angle).filter(|v| *v != 0.0).map(Json::from)));
        }
        (!out.is_empty()).then_some(Json::Object(out))
    }
    /// The first of these slots that the material fills.
    fn texture(&self, slots: &[&str]) -> Option<String> {
        slots.iter().find_map(|s| match self.0.get(Kind::Texture, s) {
            Some(Value::Texture(t)) if !t.is_empty() => Some(compiled(t)),
            _ => None,
        })
    }
}

fn is_clock(op: &Op) -> bool {
    match *op {
        Op::Attribute(h) => h == attribute_hash("time"),
        Op::Func(n) => FUNCTIONS.get(usize::from(n)).is_some_and(|f| f.name == "time"),
        _ => false,
    }
}

fn is_chance(op: &Op) -> bool {
    matches!(*op, Op::Func(n) if FUNCTIONS.get(usize::from(n)).is_some_and(|f| f.name == "random"))
}

/// A formula for the page's `valueAt`. `None` when it asks for more than numbers and the clock.
fn page_code(expr: &Expr) -> Option<Vec<Json>> {
    let ops = expr.ops();
    let last = ops.len().saturating_sub(1);
    // Where each op starts there.
    let mut starts = BTreeMap::new();
    let mut end = 0;
    for (i, (at, op)) in ops.iter().enumerate() {
        starts.insert(*at, end);
        end += match op {
            Op::Nop => 0,
            Op::End if i == last => 0,
            Op::Float4(_) => 5,
            _ => 1,
        };
    }
    let to = |t: u16| if usize::from(t) >= expr.byte_len() { Some(end) } else { starts.get(&usize::from(t)).copied() };
    let mut out = Vec::<Json>::new();
    for (i, (_, op)) in ops.iter().enumerate() {
        let word = match *op {
            Op::Nop => continue,
            Op::End if i == last => continue,
            Op::End => format!("go {end}"),
            Op::Float(v) => {
                out.push(v.is_finite().then(|| v.into())?);
                continue;
            }
            Op::Float4(v) => {
                for v in v {
                    out.push(v.is_finite().then(|| v.into())?);
                }
                "float4".into()
            }
            Op::Jump(t) => format!("go {}", to(t)?),
            Op::Call(t) => format!("call {}", to(t)?),
            Op::Branch { then, other } => format!("if {} {}", to(then)?, to(other)?),
            Op::Return => "return".into(),
            Op::Store(r) => format!("store{r}"),
            Op::Load(r) => format!("load{r}"),
            Op::Swizzle(m) => format!("swizzle {m}"),
            Op::Func(n) => FUNCTIONS.get(usize::from(n)).map(|f| f.name).filter(|f| !NOT_ON_PAGE.contains(f))?.into(),
            _ if is_clock(op) => "time".into(),
            Op::Or => "|".into(),
            Op::And => "&".into(),
            Op::Not => "!".into(),
            Op::Eq => "==".into(),
            Op::Ne => "!=".into(),
            Op::Gt => ">".into(),
            Op::Ge => ">=".into(),
            Op::Lt => "<".into(),
            Op::Le => "<=".into(),
            Op::Add => "+".into(),
            Op::Sub => "-".into(),
            Op::Mul => "*".into(),
            Op::Div => "/".into(),
            Op::Mod => "%".into(),
            Op::Neg => "neg".into(),
            _ => return None,
        };
        out.push(word.into());
    }
    Some(out)
}

/// What the preview cannot show of a material's formulas.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Unplayed {
    /// Values that need an attribute only the running game sets, with the names of those attributes.
    pub by_game: BTreeMap<String, Vec<String>>,
    /// Values that change over time; true where their average counts here, else what is stored.
    pub over_time: BTreeMap<String, bool>,
}

/// The features without which the values with such names do nothing.
const NEEDS: [(&str, &str); 8] = [
    ("SelfIllum", "F_SELF_ILLUM"),
    ("Detail", "F_DETAIL"),
    ("Translucent", "F_ADVANCED_TRANSLUCENCY"),
    ("AlphaTestReference", "F_ALPHA_TEST"),
    ("TexcoordOffset", "F_ENABLE_TEXTURE_TRANSFORMS"),
    ("TexcoordRotation", "F_ENABLE_TEXTURE_TRANSFORMS"),
    ("TexCoordOffset", "F_ENABLE_TEXTURE_TRANSFORMS"),
    ("TexCoordRotation", "F_ENABLE_TEXTURE_TRANSFORMS"),
];

/// Names that formulas of the game's materials still set and `pbr.vfx` no longer declares.
const GONE: [&str; 5] = ["g_flHighlightTintBrightness1", "g_flJitterSpeed1", "g_flSelfIllumBrightness1", "g_vHighlightPositionWs1", "g_vHighlightTint1"];

pub(crate) fn unplayed(m: &Material) -> Unplayed {
    let p = &Params::new(m);
    look_by(p);
    let used = p.1.borrow();
    let pbr = m.shader().eq_ignore_ascii_case("pbr.vfx");
    let listed = m.render_attributes();
    let named = |h: u32| listed.iter().find(|n| attribute_hash(n) == h).map_or_else(|| format!("#{h:08x}"), |n| n.to_string());
    let mut out = Unplayed::default();
    for (kind, want) in [(Kind::Dynamic, Want::Value), (Kind::DynamicTexture, Want::Texture)] {
        for v in m.params(kind) {
            let Value::Expression(code) = v.value else { continue };
            if pbr && (GONE.contains(&v.name) || NEEDS.iter().any(|(part, feature)| v.name.contains(part) && !p.on(feature))) {
                continue;
            }
            let Ok(expr) = Expr::decode(code) else { continue };
            // Which way it goes can hang on the time.
            let seen: Vec<_> = (0..50u8).map(|i| evaluate(code, &p.at(f32::from(i) * 0.971), want)).collect();
            let asks = expr.ops().iter().any(|(_, op)| matches!(*op, Op::Exists(h) if h != attribute_hash("time")));
            if asks || seen.iter().any(|r| matches!(r, Err(EvalError::MissingAttribute { .. }))) {
                let clock = attribute_hash("time");
                let by = expr.attributes().into_iter().filter(|h| *h != clock).map(named).collect();
                out.by_game.insert(v.name.to_string(), by);
                continue;
            }
            let values: Vec<_> = seen.iter().filter_map(|r| r.as_ref().ok().map(|e| &e.value)).collect();
            let moves = expr.ops().iter().any(|(_, op)| is_chance(op)) || values.windows(2).any(|w| w[0] != w[1]);
            match used.get(v.name) {
                Some(Use::Followed) => {}
                how if moves => {
                    out.over_time.insert(v.name.to_string(), how == Some(&Use::Averaged));
                }
                _ => {}
            }
        }
    }
    out
}

fn look(m: &Material) -> Look {
    look_by(&Params::new(m))
}

fn look_by(p: &Params) -> Look {
    let m = p.0;
    let shader = m.shader().to_ascii_lowercase();
    let (pbr, layered) = (shader == "pbr.vfx", shader.starts_with("environment_"));
    let known = color_alpha(m);
    let alpha = match known.as_ref().map(|k| k.meaning) {
        Some(AlphaMeaning::Translucency(AlphaMode::AlphaTest)) => Alpha::Mask,
        Some(AlphaMeaning::Translucency(_) | AlphaMeaning::Conflicting) => Alpha::Blend,
        _ if p.on("F_ADVANCED_TRANSLUCENCY") || p.on("F_ADDITIVE_BLEND") => Alpha::Blend,
        Some(_) => Alpha::Opaque,
        None if p.on("F_TRANSLUCENT") => Alpha::Blend,
        None if p.on("F_ALPHA_TEST") => Alpha::Mask,
        None => Alpha::Opaque,
    };
    let number = |name: Option<&str>| name.and_then(|n| p.played(n, [0.0, 1.0]).or_else(|| p.float(n)));
    let cut = known.as_ref().map_or(Some("g_flAlphaTestReference"), |k| k.reference);
    let cutoff = number(cut).unwrap_or(0.5);
    let thinned = known.as_ref().and_then(|k| k.opacity).filter(|_| alpha == Alpha::Blend);
    let opacity = number(thinned).unwrap_or(1.0);
    let sheen = p.on("F_SHEEN").then(|| Sheen {
        tint: Tint::new(p.rgb("g_vSheenColorTint1").unwrap_or([1.0; 3]), p.int("g_nSheenTextureColorTintMode1").unwrap_or(0)),
        color: p.rgb("TextureSheenColor1").unwrap_or([1.0; 3]),
        roughness: p.vector("TextureSheenRoughness1").map(|v| v[0]).or(p.float("g_flSheenRoughness")).unwrap_or(0.5),
    });
    let strength = p.float("g_fVertexColorStrength1").unwrap_or(1.0);
    let paint = if layered {
        Paint::Layer { strength }
    } else if (pbr && p.on("F_VERTEX_COLOR")) || ((pbr || shader == "generic.vfx") && p.on("F_PAINT_VERTEX_COLORS")) {
        Paint::Tint { strength: if pbr { strength } else { 1.0 }, opacity: pbr && alpha != Alpha::Opaque }
    } else {
        Paint::None
    };

    let mut pictures = BTreeMap::new();
    let first = |layer: &str, others: &[&str]| layered.then(|| p.texture(&[layer])).flatten().or_else(|| p.texture(others));
    let color = first("g_tColor1", &["g_tColor", "g_tColorA", "g_tBaseColor", "g_tAlbedo"]);
    let normal = match normal_slot(m).filter(|s| !s.texture.is_empty()) {
        Some(s) => {
            let packed = match s.packing {
                NormalPacking::HemiOctRoughness => Packed::HemiOct,
                NormalPacking::AlphaGreen => Packed::AlphaGreen,
                _ => Packed::Plain,
            };
            Some((compiled(s.texture), packed))
        }
        // The compiler packs every slot of this name one way.
        None => first("g_tNormalRoughness1", &["g_tNormalRoughness"])
            .map(|t| (t, Packed::HemiOct))
            .or_else(|| p.texture(&["g_tNormal"]).map(|t| (t, Packed::Plain))),
    };
    let strength = match &normal {
        Some((_, Packed::HemiOct)) if layered => p.float("g_fLayerNormalStrength1"),
        Some((_, Packed::AlphaGreen)) => p.float("g_flBumpStrength"),
        _ => None,
    };
    let strength = strength.unwrap_or(1.0).to_bits();
    let levels = p.vector("g_vLayerRoughnessContrastBrightness1").filter(|_| layered).map_or([1.0, 0.0], |[c, b, ..]| [c, b]).map(f32::to_bits);
    let metal = match &color {
        Some(c) if pbr && alpha == Alpha::Opaque => Some((c.clone(), 3)),
        _ => p.texture(&["g_tMetalness", "g_tMetalnessMask"]).map(|t| (t, 0)),
    };
    let rough = match &normal {
        Some((n, Packed::HemiOct)) => Some((n.clone(), 2)),
        _ => p.texture(&["g_tRoughness"]).map(|t| (t, 0)),
    };
    let lit = (pbr && p.on("F_SELF_ILLUM")).then(|| p.texture(&["g_tSelfIllumMask"])).flatten().map(|mask| Glow {
        mask,
        tint: p.rgb("g_vSelfIllumTint1").unwrap_or([1.0; 3]).map(f32::to_bits),
        albedo: p.float("g_flSelfIllumAlbedoFactor1").unwrap_or(1.0).to_bits(),
        scale: p
            .played("g_flSelfIllumScale1", GLOW_SCALE)
            .unwrap_or_else(|| p.float("g_flSelfIllumScale1").unwrap_or(0.0).clamp(GLOW_SCALE[0], GLOW_SCALE[1]))
            .to_bits(),
        peak: 1f32.to_bits(),
    });
    // The shaders that declare a tint mode and a tint mask.
    let masked = pbr || shader == "environment_layer.vfx" || shader == "environment_blend.vfx";
    let tint = Tint::new(p.rgb("g_vColorTint1").unwrap_or([1.0; 3]), p.int("g_nTextureColorTintMode1").filter(|_| masked).unwrap_or(0));
    let mask = (masked && p.int("g_bMaskColorTint1") != Some(0))
        .then(|| {
            if pbr {
                p.texture(&[if p.on("F_USE_NPR_LIGHTING") { "g_tTintMaskRimLightMask" } else { "g_tTintMask" }]).map(Mask::Red)
            } else {
                let [contrast, brightness, ..] = p.vector("g_vLayerTintMaskContrastBrightness1").unwrap_or([1.0, 0.0, 0.0, 0.0]);
                color.clone().map(|c| Mask::Alpha(c, [contrast.to_bits(), brightness.to_bits()]))
            }
        })
        .flatten();
    let tinted = color.clone();
    let mut put = |used: &'static str, pic: Option<Picture>| {
        if let Some(x) = pic {
            pictures.insert(used, x);
        }
    };
    put("color", color.map(if alpha == Alpha::Opaque { Picture::Opaque } else { Picture::Plain }));
    put("normal", normal.map(|(file, packed)| Picture::Normal { file, small: pbr, packed, strength }));
    put("occlusion", p.texture(&["g_tAmbientOcclusion", "g_tOcclusion"]).map(Picture::Plain));
    // How the other shaders glow is not traced.
    if !pbr {
        put("glow", p.texture(&["g_tSelfIllumMask", "g_tEmissive", "g_tSelfIllum"]).map(Picture::Large));
    }
    put("metal and rough", (rough.is_some() || metal.is_some()).then_some(Picture::MetalRough { rough, levels, metal }));
    if sheen.is_some() {
        put("sheen", p.texture(&["g_tSheen"]).map(Picture::Plain));
    }
    for name in EXTRA_TEXTURES {
        put(name, p.texture(&[name]).map(Picture::Plain));
    }
    put(GLASS, p.texture(&[GLASS]).filter(|_| p.on("F_GLASS")).map(Picture::Plain));
    let (unlit, additive) = (p.on("F_UNLIT"), pbr && p.on("F_ADDITIVE_BLEND"));
    let character = p.on("F_USE_NPR_LIGHTING");
    let detail = (pbr && p.on("F_DETAIL")).then(|| detail(p)).flatten();
    let veiled = pbr && alpha != Alpha::Opaque && p.on("F_ADVANCED_TRANSLUCENCY");
    let used = |of: &str| match of {
        "glow" => lit.is_some(),
        "outline" => character,
        "opacity" | "veil" => veiled,
        "detail" => detail.is_some(),
        _ => true,
    };
    let second: Vec<&str> = SECOND
        .into_iter()
        .filter(|(of, name)| pbr && p.on("F_SECONDARY_UV") && used(of) && p.on(&format!("g_bUseSecondaryUvFor{name}1")))
        .map(|(of, _)| of)
        .collect();
    if detail.is_some() {
        put("detail", p.texture(&["g_tDetail"]).map(Picture::Opaque));
        put("detail mask", p.texture(&["g_tMasks1"]).map(Picture::Opaque));
    }
    let veil = veiled.then(|| {
        put("veil", p.texture(&["g_tAltTranslucency"]).map(Picture::Opaque));
        let mut veil = json!({ "mode": p.int("g_nTranslucencyBlendMode1").unwrap_or(0) });
        for (key, end) in [("first", "0_1"), ("second", "1_1")] {
            if let Some(flow) = p.flow("TranslucentTexcoord", "Translucent", end) {
                veil[key] = flow;
            }
        }
        veil
    });
    let mut moving = Map::new();
    let mut live = None;
    if pbr {
        let color = p.flow("AlbedoTexcoord", "Albedo", "1");
        let flows: Map<String, Json> = [("color", color), ("normal", p.flow("NormalTexcoord", "NormalAndRoughness", "1"))]
            .into_iter()
            .filter_map(|(k, v)| Some((k.to_string(), v?)))
            .collect();
        let apart =
            detail.is_some() || second.contains(&"glow") || flows.contains_key("color") || matches!(paint, Paint::Tint { strength, .. } if strength != 0.0);
        live = lit.as_ref().and_then(|g| live_glow(p, g, apart));
        if let Some(g) = lit.as_ref().filter(|_| live.is_some()) {
            put("glow mask", Some(Picture::Plain(g.mask.clone())));
        }
        if !flows.is_empty() {
            moving.insert("flow".into(), flows.into());
        }
        let angle = "g_flAlphaAnglePower1";
        let thin = p.curve_or(angle, THIN, p.played(angle, THIN).or_else(|| p.float(angle)).unwrap_or(0.0).clamp(THIN[0], THIN[1]));
        if alpha != Alpha::Opaque && thin.as_f64() != Some(0.0) {
            moving.insert("thin".into(), thin);
        }
        let of = |name: Option<&str>| name.and_then(|n| p.curve(n, [0.0, 1.0]));
        moving.extend(of(thinned).map(|c| ("opacity".to_string(), c)));
        moving.extend(of(cut.filter(|_| alpha == Alpha::Mask)).map(|c| ("cutoff".to_string(), c)));
    }
    let share = lit.as_ref().filter(|_| character).map(|g| f32::from_bits(g.albedo));
    Look {
        tint,
        mask,
        color: tinted,
        levels: p.settled("g_vAlbedoContrastSaturationBrightness1").filter(|v| pbr && *v != [1.0; 3]),
        alpha,
        cutoff,
        opacity,
        both_sides: p.on("F_RENDER_BACKFACES"),
        metal: p.vector("TextureMetalness1").map(|v| v[0]).or(p.float("g_flMetalness")).unwrap_or(0.0),
        // This shader has no roughness of its own.
        rough: p.vector("TextureRoughness1").filter(|_| shader != "generic.vfx").map_or(1.0, |v| v[0]),
        unlit,
        additive,
        // Every see-through program of the shader writes depth but for this flag. Of the other shaders it is not known.
        hides: pbr && alpha == Alpha::Blend && !p.on("F_DISABLE_DEPTH_WRITE"),
        depth_first: pbr && alpha == Alpha::Blend && p.on("F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING"),
        // The shader takes it for both flags together only.
        gain: (unlit && additive).then(|| p.float("g_flUnlitAdditiveScale1")).flatten().unwrap_or(1.0).max(0.0),
        glass: (p.on("F_GLASS") || shader.ends_with("_glass.vfx")).then(|| p.float("g_flIOR").unwrap_or(1.5).clamp(1.0, 3.0)),
        glow: if pbr { [1.0; 3] } else { p.rgb("g_vSelfIllumTint1").or(p.rgb("g_vSelfIllumTint")).unwrap_or([1.0; 3]) },
        glow_scale: lit.as_ref().map_or_else(|| p.float("g_flSelfIllumScale1").or(p.float("g_flSelfIllumScale")).unwrap_or(1.0), Glow::strength),
        lit,
        live,
        detail,
        veil,
        sheen,
        paint,
        ints: EXTRA_INTS.iter().filter_map(|n| Some((n.to_string(), p.int(n)?.into()))).collect(),
        moving,
        over: 0.0,
        second,
        vectors: EXTRA_VECTORS
            .iter()
            .filter_map(|n| Some((n.to_string(), p.vector(n)?.to_vec().into())))
            .chain(p.on("F_OVERRIDE_NPR_OUTLINE").then(|| (THICKNESS.to_string(), json!([p.float(THICKNESS).unwrap_or(0.2)]))))
            .chain(p.on("F_GLASS").then(|| (SEEN.to_string(), json!(seen_through(p)))))
            .chain(p.on("F_GLASS").then(|| (REFLECTS.to_string(), json!([p.float(REFLECTS).unwrap_or(0.04)]))))
            .chain(p.on(SOLID).then(|| (SOLID_TINT.to_string(), json!(p.settled(SOLID_TINT).unwrap_or([0.1; 3])))))
            .chain(p.on(SOLID).then(|| (SOLID_PAINT.to_string(), json!([p.float(SOLID_PAINT).filter(|_| paint != Paint::None).unwrap_or(0.0)]))))
            .chain(share.map(|s| (SHARE.to_string(), json!([s]))))
            .collect(),
        pictures,
    }
}

fn seen_through(p: &Params) -> [f32; 4] {
    let of = |name: &str, or: f32| p.float(name).unwrap_or(or);
    let blur = of("g_flCloakBlurAmount1", 0.005);
    [
        of("g_flCloakFactor1", 1.0) * of("g_flFullyCloakedRefractFactor1", 1.0) * of("g_flCloakRefractAmount1", 0.075),
        blur * of("g_flCloakBlurFactorMinRoughness1", 1.0),
        blur * of("g_flCloakBlurFactorMaxRoughness1", 1.0),
        of("g_flCloakBlurNoiseAmount1", 0.5),
    ]
}

/// How details lie on the colour; `None` when they do not show.
fn detail(p: &Params) -> Option<Json> {
    p.texture(&["g_tDetail"])?;
    let (name, range) = ("g_flDetailBlendFactor1", [0.0, 1.0]);
    let much = p.curve_or(name, range, p.played(name, range).or_else(|| p.float(name)).unwrap_or(1.0).clamp(0.0, 1.0));
    if much.as_f64() == Some(0.0) {
        return None;
    }
    let tint = p.settled("g_vDetailColorTint1").unwrap_or([1.0; 3]).map(linear);
    let mut out = json!({ "mode": p.int("g_nDetailBlendMode1").unwrap_or(0), "much": much, "tint": tint });
    let flow = if p.on("F_ENABLE_TEXTURE_TRANSFORMS") {
        p.flow("DetailTexCoord", "Detail", "1")
    } else {
        // Without transforms it grows from the corner, not the middle.
        let half = |v: &Json| match v {
            Json::Array(code) => Json::Array(code.iter().cloned().chain([1.into(), "-".into(), 2.into(), "/".into()]).collect()),
            _ => v.as_f64().map(|v| (v - 1.0) / 2.0).into(),
        };
        p.pair("g_vDetailTexCoordScale1", GROWN, 1.0).map(|s| json!({ "scale": s, "shift": [half(&s[0]), half(&s[1])] }))
    };
    if let Some(flow) = flow {
        out["flow"] = flow;
    }
    Some(out)
}

/// The numbers of a glow whose picture alone would be wrong. `apart`: it lies otherwise than the colour, which moves or is painted.
fn live_glow(p: &Params, glow: &Glow, apart: bool) -> Option<Json> {
    let scale = p.curve_or("g_flSelfIllumScale1", GLOW_SCALE, f32::from_bits(glow.scale));
    let flow = p.flow("SelfIllumTexcoord", "SelfIllum", "1");
    let edge = p.rgb("g_vSelfIllumFresnelMaskTint1").filter(|v| *v != [1.0; 3]);
    if scale.as_f64() == Some(0.0) || !(apart || scale.is_array() || flow.is_some() || edge.is_some()) {
        return None;
    }
    let mut out = json!({ "tint": glow.tint.map(f32::from_bits), "albedo": f32::from_bits(glow.albedo), "scale": scale });
    if let Some(flow) = flow {
        out["flow"] = flow;
    }
    if let Some(tint) = edge {
        let range = p.vector("g_vSelfIllumFresnelMaskRange1").map_or([0.0, 1.0], |[lo, hi, ..]| [lo, hi]);
        out["fresnel"] = json!({ "tint": tint, "range": range, "power": p.float("g_flSelfIllumFresnelMaskExponent1").unwrap_or(5.0) });
    }
    Some(out)
}

impl Look {
    /// A mask or a tint a factor cannot hold goes into the colour picture; else what is returned is the factor.
    fn coat(&mut self, files: &dyn FileResolver, edge: u32) -> [f32; 3] {
        let white = [1.0; 3];
        let tinted = !self.tint.changes_nothing();
        if !tinted || self.mask.as_ref().is_some_and(|m| m.pixels(files, edge).is_none_or(|i| i.pixels().all(|p| p.0[0] == 255))) {
            self.mask = None;
        }
        let levels = self.levels.zip(self.color.as_deref().and_then(|f| mean(f, files)));
        let levels = levels.map(|(by, mean)| Levels { by: by.map(f32::to_bits), mean: mean.map(f32::to_bits) });
        let coat = Coat { file: self.color.clone(), levels, tint: self.tint, mask: self.mask.clone() };
        let covers = self.lit.clone().filter(Glow::covers);
        let most = coat.peak();
        if let Some(mut glow) = self.lit.take() {
            glow.peak = coat.peak().to_bits();
            self.glow_scale = glow.strength();
            self.pictures.insert("glow", Picture::Glow { coat: coat.clone(), glow });
        }
        let bare = self.live.is_some();
        if bare && covers.is_some() {
            // The page mixes the glow in itself, over the colour alone.
            self.pictures.insert("bare color", Picture::Finished { coat: coat.clone(), glow: None, opaque: self.alpha == Alpha::Opaque });
        }
        let plain = levels.is_none() && covers.is_none();
        if !tinted && plain {
            return white;
        }
        if plain && self.mask.is_none() && (self.tint.mode == 0 || self.color.is_none()) {
            return self.tint.apply(white);
        }
        let glow = covers.clone().filter(|_| !bare);
        if most > 1.0 {
            self.over = most - 1.0;
            self.pictures.insert("over", Picture::Over { coat: coat.clone(), glow, most: self.over.to_bits() });
        }
        self.pictures.insert("color", Picture::Finished { coat, glow: covers, opaque: self.alpha == Alpha::Opaque });
        white
    }

    fn gltf(mut self, g: &mut Glb, factor: [f32; 3], name: &str, made: &BTreeMap<Picture, Vec<u8>>) -> Surface {
        // The picture of a use, when it could be read.
        let mut texture = |used: &str| {
            let pic = self.pictures.get(used)?;
            Some(g.picture(&format!("{pic:?}"), made.get(pic)?))
        };
        let index = |t: usize| json!({ "index": t });
        let fraction = |c: [f32; 3]| c.map(|x| x.clamp(0.0, 1.0));
        let [r, gr, b] = fraction(factor);
        if let Some(t) = texture("over") {
            self.moving.insert("over".into(), json!({ "map": t, "scale": self.over }));
        }
        let mut pbr = json!({ "baseColorFactor": [r, gr, b, self.opacity.clamp(0.0, 1.0)] });
        if let Some(t) = texture("color") {
            pbr["baseColorTexture"] = index(t);
        }
        let (mut metal, mut rough) = (self.metal.clamp(0.0, 1.0), self.rough.clamp(0.0, 1.0));
        if let (Some(t), Some(Picture::MetalRough { rough: r, metal: m, .. })) = (texture("metal and rough"), self.pictures.get("metal and rough")) {
            pbr["metallicRoughnessTexture"] = index(t);
            // A picture says it all: its number only scales it.
            metal = if m.is_some() { 1.0 } else { metal };
            rough = if r.is_some() { 1.0 } else { rough };
        }
        pbr["metallicFactor"] = metal.into();
        pbr["roughnessFactor"] = rough.into();
        let mut m = json!({ "name": name, "pbrMetallicRoughness": pbr });
        for (used, key) in [("normal", "normalTexture"), ("occlusion", "occlusionTexture")] {
            if let Some(t) = texture(used) {
                m[key] = index(t);
            }
        }
        if self.second.contains(&"occlusion") && !m["occlusionTexture"].is_null() {
            m["occlusionTexture"]["texCoord"] = 1.into();
        }
        let mut extensions = Map::new();
        if let Some(t) = texture("glow") {
            m["emissiveTexture"] = index(t);
            // The extension only makes it brighter.
            m["emissiveFactor"] = fraction(self.glow.map(|c| c * self.glow_scale.clamp(0.0, 1.0))).to_vec().into();
            if self.glow_scale > 1.0 {
                extensions.insert("KHR_materials_emissive_strength".into(), json!({ "emissiveStrength": self.glow_scale }));
            }
        }
        if let Some(s) = &self.sheen {
            let e = match texture("sheen") {
                Some(t) => json!({
                    "sheenColorFactor": fraction(s.tint.apply([1.0; 3])), "sheenRoughnessFactor": 1.0,
                    "sheenColorTexture": index(t), "sheenRoughnessTexture": index(t),
                }),
                None => json!({
                    "sheenColorFactor": fraction(s.tint.apply(s.color)),
                    "sheenRoughnessFactor": s.roughness.clamp(0.0, 1.0),
                }),
            };
            extensions.insert("KHR_materials_sheen".into(), e);
        }
        if let Some(ior) = self.glass {
            extensions.insert("KHR_materials_transmission".into(), json!({ "transmissionFactor": 0.9 }));
            extensions.insert("KHR_materials_ior".into(), json!({ "ior": ior }));
        }
        if self.unlit {
            extensions.insert("KHR_materials_unlit".into(), json!({}));
        }
        if self.glass.is_none() {
            match self.alpha {
                Alpha::Opaque => {}
                Alpha::Mask => {
                    m["alphaMode"] = "MASK".into();
                    m["alphaCutoff"] = self.cutoff.clamp(0.0, 1.0).into();
                }
                Alpha::Blend => m["alphaMode"] = "BLEND".into(),
            }
        }
        if self.both_sides {
            m["doubleSided"] = true.into();
        }
        // The rest is the page's.
        let second_uv = !self.second.is_empty();
        self.second.retain(|of| *of != "occlusion");
        if !self.second.is_empty() {
            self.moving.insert("second".into(), json!(self.second));
        }
        let textures: Map<String, Json> = EXTRA_TEXTURES.iter().chain([&GLASS]).filter_map(|n| Some((n.to_string(), texture(n)?.into()))).collect();
        if let Some(mut glow) = self.live.take() {
            if let Some(mask) = texture("glow mask") {
                glow["mask"] = mask.into();
                if let Some(color) = texture("bare color") {
                    glow["color"] = color.into();
                }
                self.moving.insert("glow".into(), glow);
            }
        }
        if let (Some(mut detail), Some(map)) = (self.detail.take(), texture("detail")) {
            detail["map"] = map.into();
            if let Some(mask) = texture("detail mask") {
                detail["mask"] = mask.into();
            }
            self.moving.insert("detail".into(), detail);
        }
        if let Some(mut veil) = self.veil.take() {
            if let Some(map) = texture("veil") {
                veil["map"] = map.into();
            }
            self.moving.insert("veil".into(), veil);
        }
        if !(self.ints.is_empty() && self.vectors.is_empty() && self.moving.is_empty() && textures.is_empty())
            || self.additive
            || self.hides
            || self.depth_first
        {
            let mut x = json!({ "ints": self.ints, "vectors": self.vectors, "textures": textures });
            x.as_object_mut().into_iter().for_each(|x| x.append(&mut self.moving));
            if self.additive {
                x["additive"] = true.into();
            }
            if self.hides {
                x["hides"] = true.into();
            }
            if self.depth_first {
                x["depth first"] = true.into();
            }
            if self.gain != 1.0 {
                x["gain"] = self.gain.into();
            }
            m["extras"] = json!({ "source2": x });
        }
        for name in EXTENSIONS {
            if extensions.contains_key(name) {
                g.extension(name);
            }
        }
        if !extensions.is_empty() {
            m["extensions"] = extensions.into();
        }
        let painted_line = self.vectors.get(SOLID_PAINT).is_some_and(|v| v[0].as_f64() != Some(0.0));
        Surface { gltf: m, paint: self.paint, painted_line, second_uv }
    }
}

const EXTENSIONS: [&str; 5] =
    ["KHR_materials_emissive_strength", "KHR_materials_sheen", "KHR_materials_transmission", "KHR_materials_ior", "KHR_materials_unlit"];

impl Mask {
    /// The mask in red, 255 where the tint takes hold.
    fn pixels(&self, files: &dyn FileResolver, edge: u32) -> Option<RgbaImage> {
        match self {
            Mask::Red(f) => pixels(f, files, edge),
            Mask::Alpha(f, levels) => {
                let [contrast, brightness] = levels.map(f32::from_bits);
                let mut img = pixels(f, files, edge)?;
                img.pixels_mut().for_each(|p| p.0[0] = levelled(p.0[3], contrast, brightness));
                Some(img)
            }
        }
    }
}

/// A byte through the shaders' contrast and brightness.
fn levelled(v: u8, contrast: f32, brightness: f32) -> u8 {
    (((f32::from(v) / 255.0 + brightness - 0.5) * contrast + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The pixel of `img` where `(x, y)` of a `w` by `h` picture lies.
fn sample(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> [u8; 4] {
    img.get_pixel(x * img.width() / w, y * img.height() / h).0
}

impl Coat {
    /// The colour texture and the mask, and the size that holds both.
    fn sources(&self, files: &dyn FileResolver, edge: u32) -> (Option<RgbaImage>, Option<RgbaImage>, (u32, u32)) {
        let color = self.file.as_ref().and_then(|f| pixels(f, files, edge));
        let mask = self.mask.as_ref().and_then(|m| m.pixels(files, edge));
        let size = [&color, &mask].into_iter().flatten().fold((1, 1), |(w, h), i| (w.max(i.width()), h.max(i.height())));
        (color, mask, size)
    }

    /// The most a channel can reach, 1 or more.
    fn peak(&self) -> f32 {
        let corners = (0..8u8).map(|i| [0, 1, 2].map(|k| f32::from(i >> k & 1))).map(|c| self.levels.map_or(c, |l| l.apply(c)));
        corners.flat_map(|c| [c, self.tint.apply(c)]).flatten().fold(1.0, f32::max)
    }

    /// The finished linear colour of a texel.
    fn at(&self, color: [u8; 4], mask: Option<u8>, lin: &[f32; 256]) -> [f32; 3] {
        let c = [0, 1, 2].map(|k| lin[usize::from(color[k])]);
        let c = self.levels.map_or(c, |l| l.apply(c));
        let m = mask.map_or(1.0, |m| f32::from(m) / 255.0);
        let t = self.tint.apply(c);
        std::array::from_fn(|k| c[k] + (t[k] - c[k]) * m)
    }
}

fn decoded() -> [f32; 256] {
    std::array::from_fn(|v| linear(v as f32 / 255.0))
}

/// A texture's largest mip within `edge` (0 = all of it). `None` for one that is missing, damaged or half-float.
fn pixels(file: &str, files: &dyn FileResolver, edge: u32) -> Option<RgbaImage> {
    let bytes = files.resolve(file)?;
    let tex = Texture::parse(&bytes).ok()?;
    let head = tex.header();
    let last = head.mip_count.saturating_sub(1);
    let mip = (0..last).find(|&m| edge == 0 || u32::from(head.width.max(head.height)) >> m <= edge).unwrap_or(last);
    // All that is stored: a mesh's coordinates cover the padding too.
    let img = tex.decode(mip, 0).ok()?;
    matches!(img.pixels, Pixels::Rgba8(_)).then(|| sized(&img, edge, false).ok()).flatten()
}

/// The mean linear colour a texture's header gives.
fn mean(file: &str, files: &dyn FileResolver) -> Option<[f32; 3]> {
    let [r, g, b, _] = Texture::parse(&files.resolve(file)?).ok()?.header().reflectivity;
    Some([r, g, b])
}

/// A picture this small stands for "none".
fn is_placeholder(file: &str, files: &dyn FileResolver) -> bool {
    let size = files.resolve(file).and_then(|b| Texture::parse(&b).ok().map(|t| (t.header().width, t.header().height)));
    size.is_none_or(|(w, h)| w.min(h) <= 4)
}

/// A pixel as a glTF normal, y up the picture.
fn plain_normal(p: [u8; 4], packed: Packed, strength: f32) -> [u8; 4] {
    let [r, g, b, _] = p;
    let [x, y, z] = match packed {
        Packed::HemiOct => unpack_normal_roughness([r, g, b]).0,
        Packed::AlphaGreen => unpack_normal_alpha_green(p),
        Packed::Plain => {
            let [x, y] = [r, g].map(|v| f32::from(v) / 127.5 - 1.0);
            [x, y, (1.0 - x * x - y * y).max(0.0).sqrt()]
        }
    };
    let n = [x * strength, y * strength, z];
    let long = n.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    let [x, y, z] = n.map(|v| (v / long * 127.5 + 127.5).round() as u8);
    [x, y, z, 255]
}

impl Picture {
    fn make(&self, files: &dyn FileResolver, edge: u32) -> Option<Vec<u8>> {
        let mut img = match self {
            Picture::Glow { coat, glow } => {
                let (color, mask, (w, h)) = coat.sources(files, edge);
                let lit = pixels(&glow.mask, files, edge)?;
                if coat.file.is_some() && color.is_none() {
                    return None;
                }
                let (w, h) = (w.max(lit.width()), h.max(lit.height()));
                let (lin, strength) = (decoded(), glow.strength());
                let img = RgbaImage::from_fn(w, h, |x, y| {
                    let c = color.as_ref().map_or([255; 4], |i| sample(i, x, y, w, h));
                    let albedo = coat.at(c, mask.as_ref().map(|i| sample(i, x, y, w, h)[0]), &lin);
                    let m = f32::from(sample(&lit, x, y, w, h)[0]) / 255.0;
                    let [r, g, b] = glow.emitted(albedo, m).map(|v| encoded(v / strength));
                    image::Rgba([r, g, b, 255])
                });
                // Nothing gives off light.
                if img.pixels().all(|p| p.0[..3] == [0; 3]) {
                    return None;
                }
                img
            }
            Picture::Finished { coat, glow, .. } | Picture::Over { coat, glow, .. } => {
                let (color, mask, (w, h)) = coat.sources(files, edge);
                let lit = glow.as_ref().and_then(|g| Some((g, pixels(&g.mask, files, edge)?)));
                let (w, h) = lit.as_ref().map_or((w, h), |(_, i)| (w.max(i.width()), h.max(i.height())));
                // A colour that cannot be read leaves its place empty.
                if coat.file.is_some() && color.is_none() {
                    return None;
                }
                let lin = decoded();
                let img = RgbaImage::from_fn(w, h, |x, y| {
                    let c = color.as_ref().map_or([255; 4], |i| sample(i, x, y, w, h));
                    let mut out = coat.at(c, mask.as_ref().map(|i| sample(i, x, y, w, h)[0]), &lin);
                    if let Some((glow, i)) = &lit {
                        out = glow.under(out, f32::from(sample(i, x, y, w, h)[0]) / 255.0);
                    }
                    let (out, alpha) = match self {
                        Picture::Over { most, .. } => (out.map(|v| (v - 1.0) / f32::from_bits(*most)), 255),
                        Picture::Finished { opaque: false, .. } => (out, c[3]),
                        _ => (out, 255),
                    };
                    let [r, g, b] = out.map(encoded);
                    image::Rgba([r, g, b, alpha])
                });
                if matches!(self, Picture::Over { .. }) && img.pixels().all(|p| p.0[..3] == [0; 3]) {
                    return None;
                }
                img
            }
            Picture::Large(f) | Picture::Normal { file: f, small: false, .. } if is_placeholder(f, files) => return None,
            Picture::Plain(f) | Picture::Opaque(f) | Picture::Large(f) | Picture::Normal { file: f, .. } => pixels(f, files, edge)?,
            Picture::MetalRough { rough, levels, metal } => {
                let [contrast, brightness] = levels.map(f32::from_bits);
                let level = |v: u8| levelled(v, contrast, brightness);
                let [rough, metal] = [rough, metal].map(|s| s.as_ref().and_then(|(f, channel)| Some((pixels(f, files, edge)?, *channel))));
                let size = |s: &Option<(RgbaImage, usize)>| s.as_ref().map_or((0, 0), |(i, _)| i.dimensions());
                let ((rw, rh), (mw, mh)) = (size(&rough), size(&metal));
                let (w, h) = (rw.max(mw), rh.max(mh));
                if w == 0 {
                    return None;
                }
                let at = |s: &Option<(RgbaImage, usize)>, x: u32, y: u32| s.as_ref().map(|(i, c)| i.get_pixel(x * i.width() / w, y * i.height() / h).0[*c]);
                RgbaImage::from_fn(w, h, |x, y| image::Rgba([0, at(&rough, x, y).map_or(255, level), at(&metal, x, y).unwrap_or(0), 255]))
            }
        };
        match self {
            Picture::Opaque(_) => img.pixels_mut().for_each(|p| p.0[3] = 255),
            Picture::Normal { packed, strength, .. } => {
                let strength = f32::from_bits(*strength);
                img.pixels_mut().for_each(|p| p.0 = plain_normal(p.0, *packed, strength));
            }
            _ => {}
        }
        png(img)
    }
}

fn png(img: RgbaImage) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let writer = PngEncoder::new_with_quality(Cursor::new(&mut out), CompressionType::Fast, FilterType::Adaptive);
    let see_through = img.pixels().any(|p| p.0[3] != 255);
    let img = DynamicImage::from(img);
    if see_through { img.write_with_encoder(writer) } else { img.into_rgb8().write_with_encoder(writer) }.ok()?;
    Some(out)
}

/// Decoded pixels held at a time.
const HELD: u64 = 256 << 20;

/// Every picture once, on a few threads.
fn make(wanted: &BTreeSet<&Picture>, files: &dyn FileResolver, edge: u32) -> BTreeMap<Picture, Vec<u8>> {
    let wanted: Vec<&Picture> = wanted.iter().copied().collect();
    // Three pictures of this size a job: two sources and what they become.
    let side = u64::from(if edge == 0 { 4096 } else { edge });
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let threads = ((HELD / (side * side * 12)) as usize).clamp(1, cores.min(8)).min(wanted.len());
    let (next, done) = (AtomicUsize::new(0), Mutex::new(BTreeMap::new()));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(p) = wanted.get(next.fetch_add(1, Ordering::Relaxed)) {
                    // A picture that cannot be read leaves its place empty.
                    if let Some(png) = contained(|| Ok(p.make(files, edge))).ok().flatten() {
                        done.lock().unwrap_or_else(|e| e.into_inner()).insert((*p).clone(), png);
                    }
                }
            });
        }
    });
    done.into_inner().unwrap_or_else(|e| e.into_inner())
}

/// The materials at these paths, their pictures at most `edge` pixels on the long side. A material that
/// is missing is plain white, a picture that is missing is left out.
pub(crate) fn surfaces(g: &mut Glb, paths: &[&str], files: &dyn FileResolver, edge: u32) -> Vec<Surface> {
    let mut looks: Vec<Look> =
        paths.iter().map(|p| files.resolve(&compiled(p)).and_then(|b| dl_material::read(&b).ok().map(|m| look(&m))).unwrap_or_default()).collect();
    let factors: Vec<[f32; 3]> = looks.iter_mut().map(|l| contained(|| Ok(l.coat(files, edge))).unwrap_or([1.0; 3])).collect();
    let made = make(&looks.iter().flat_map(|l| l.pictures.values()).collect(), files, edge);
    looks.into_iter().zip(factors).zip(paths).map(|((l, f), p)| l.gltf(g, f, file_name(p), &made)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{material, moving};
    use crate::tests::vtex;

    /// One material, and textures as their edge and one colour.
    struct Files(Vec<u8>, Vec<(&'static str, u16, [u8; 4])>);
    impl FileResolver for Files {
        fn resolve(&self, path: &str) -> Option<Vec<u8>> {
            if path == "m.vmat_c" {
                return Some(self.0.clone());
            }
            if path == "half.vtex_c" {
                return Some(vtex(10, 0, (8, 8), 1, &[], &[0; 512]));
            }
            let (_, edge, color) = self.1.iter().find(|t| path == format!("{}.vtex_c", t.0))?;
            let mut file = vtex(4, 0, (*edge, *edge), 1, &[], &color.repeat(usize::from(*edge).pow(2)));
            if path == "mean.vtex_c" {
                let at = s2_resource::Resource::parse(&file).ok()?.blocks()[0].offset? + 4;
                file[at..at + 12].copy_from_slice(&[0.25f32.to_le_bytes(); 3].concat());
            }
            Some(file)
        }
    }

    struct Made(Json, Paint, Vec<u8>);
    impl Made {
        /// Size and first pixel of the texture a place of the material names.
        fn picture(&self, at: &str) -> Option<(u32, [u8; 4])> {
            let j = &self.0;
            let t = j.pointer(&format!("/materials/0/{at}"))?;
            let t = t.get("index").unwrap_or(t).as_u64()? as usize;
            let v = &j["bufferViews"][j["images"][j["textures"][t]["source"].as_u64()? as usize]["bufferView"].as_u64()? as usize];
            let (at, n) = (v["byteOffset"].as_u64()? as usize, v["byteLength"].as_u64()? as usize);
            let img = image::load_from_memory(&self.2[at..at + n]).unwrap().to_rgba8();
            Some((img.width(), img.get_pixel(0, 0).0))
        }
        fn at(&self, at: &str) -> &Json {
            self.0.pointer(&format!("/materials/0/{at}")).unwrap_or(&Json::Null)
        }
        fn near(&self, at: &str, want: &[f64]) {
            let v = self.at(at);
            let v: Vec<f64> = v.as_array().map_or_else(|| vec![v.as_f64().unwrap()], |a| a.iter().map(|x| x.as_f64().unwrap()).collect());
            assert!(v.len() == want.len() && v.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-6), "{at}: {v:?}, not {want:?}");
        }
    }

    fn made(vmat: Vec<u8>, textures: &[(&'static str, u16, [u8; 4])]) -> Made {
        let mut g = Glb::new();
        let s = surfaces(&mut g, &["m.vmat"], &Files(vmat, textures.to_vec()), 0).remove(0);
        g.push(crate::glb::List::Materials, s.gltf);
        let glb = g.finish(vec![]).unwrap();
        let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        Made(serde_json::from_slice(&glb[20..20 + n]).unwrap(), s.paint, glb[28 + n..].to_vec())
    }

    const RED: [u8; 4] = [200, 0, 0, 90];
    const FLAT: [u8; 4] = [128, 128, 60, 255];
    const COLOR: &str = "pbrMetallicRoughness/baseColorTexture";
    const BOTH: &str = "pbrMetallicRoughness/metallicRoughnessTexture";

    #[test]
    fn each_slot_goes_to_its_place() {
        let of = |shader: &str, slot: &str| made(material(shader, &[], &[], &[], &[(slot, "t.vtex")]), &[("t", 8, RED)]);
        for slot in ["g_tColor", "g_tColorA", "g_tBaseColor", "g_tAlbedo"] {
            assert_eq!(of("pbr.vfx", slot).picture(COLOR), Some((8, [200, 0, 0, 255])), "{slot}");
        }
        assert!(of("pbr.vfx", "g_tColor1").picture(COLOR).is_none());
        assert!(of("environment_layer.vfx", "g_tColor1").picture(COLOR).is_some());
        for slot in ["g_tNormalRoughness", "g_tNormal"] {
            assert!(of("pbr.vfx", slot).picture("normalTexture").is_some(), "{slot}");
        }
        assert!(of("environment_layer.vfx", "g_tNormalRoughness1").picture("normalTexture").is_some());
        for slot in ["g_tAmbientOcclusion", "g_tOcclusion"] {
            assert_eq!(of("pbr.vfx", slot).picture("occlusionTexture"), Some((8, RED)), "{slot}");
        }
        for slot in ["g_tSelfIllumMask", "g_tEmissive", "g_tSelfIllum"] {
            assert!(of("other.vfx", slot).picture("emissiveTexture").is_some(), "{slot}");
        }
        for slot in ["g_tMetalness", "g_tMetalnessMask"] {
            assert_eq!(of("generic.vfx", slot).picture(BOTH), Some((8, [0, 255, 200, 255])), "{slot}");
        }
        assert_eq!(of("generic.vfx", "g_tRoughness").picture(BOTH), Some((8, [0, 200, 0, 255])));
        // The first layer wins over the plain slot.
        let both = material("environment_blend.vfx", &[], &[], &[], &[("g_tColor", "a.vtex"), ("g_tColor1", "t.vtex")]);
        assert_eq!(made(both, &[("t", 8, RED), ("a", 8, FLAT)]).picture(COLOR), Some((8, [200, 0, 0, 255])));
    }

    #[test]
    fn one_picture_holds_metal_and_rough() {
        let slots = [("g_tColor", "t.vtex"), ("g_tNormalRoughness", "n.vtex")];
        let vectors = [("TextureRoughness1", [0.3; 4]), ("TextureMetalness1", [0.4; 4])];
        let m = made(material("pbr.vfx", &[], &[], &vectors, &slots), &[("t", 8, RED), ("n", 16, FLAT)]);
        assert_eq!(m.picture(BOTH), Some((16, [0, 60, 90, 255])));
        m.near("pbrMetallicRoughness/metallicFactor", &[1.0]);
        m.near("pbrMetallicRoughness/roughnessFactor", &[1.0]);
        // Alpha that thins the picture out is no metal.
        let m = made(material("pbr.vfx", &[("F_TRANSLUCENT", 1)], &[], &vectors, &slots), &[("t", 8, RED), ("n", 16, FLAT)]);
        assert_eq!((m.picture(BOTH), m.picture(COLOR)), (Some((16, [0, 60, 0, 255])), Some((8, RED))));
        m.near("pbrMetallicRoughness/metallicFactor", &[0.4]);
        for (shader, rough) in [("other.vfx", 0.3), ("generic.vfx", 1.0)] {
            let m = made(material(shader, &[], &[], &vectors, &[]), &[]);
            assert_eq!(m.picture(BOTH), None);
            m.near("pbrMetallicRoughness/metallicFactor", &[0.4]);
            m.near("pbrMetallicRoughness/roughnessFactor", &[rough]);
        }
    }

    #[test]
    fn alpha_modes_and_flags() {
        let of = |shader: &str, ints: &[(&str, i64)]| made(material(shader, ints, &[("g_flIOR", 9.0)], &[], &[]), &[]);
        assert!(of("pbr.vfx", &[]).at("alphaMode").is_null());
        assert_eq!(of("pbr.vfx", &[("F_ALPHA_TEST", 1)]).at("alphaMode"), "MASK");
        for f in ["F_TRANSLUCENT", "F_ADDITIVE_BLEND", "F_ADVANCED_TRANSLUCENCY"] {
            assert_eq!(of("other.vfx", &[(f, 1), ("F_ALPHA_TEST", 1)]).at("alphaMode"), "BLEND", "{f}");
            assert_eq!(of("pbr.vfx", &[(f, 1), ("F_TRANSLUCENT", 1)]).at("alphaMode"), "BLEND", "{f}");
        }
        // The engine turns it off without F_TRANSLUCENT.
        assert!(of("pbr.vfx", &[("F_ADDITIVE_BLEND", 1)]).at("alphaMode").is_null());
        assert_eq!(of("other.vfx", &[("F_ALPHA_TEST", 1)]).at("alphaMode"), "MASK");
        assert_eq!(of("pbr.vfx", &[("F_RENDER_BACKFACES", 1)]).at("doubleSided"), true);
        assert!(of("pbr.vfx", &[("F_RENDER_BACKFACES", 0)]).at("doubleSided").is_null());
        for m in [of("pbr.vfx", &[("F_GLASS", 1), ("F_TRANSLUCENT", 1)]), of("some_glass.vfx", &[])] {
            assert!(m.at("alphaMode").is_null());
            m.near("extensions/KHR_materials_transmission/transmissionFactor", &[0.9]);
            m.near("extensions/KHR_materials_ior/ior", &[3.0]);
            assert_eq!(m.0["extensionsUsed"], json!(["KHR_materials_ior", "KHR_materials_transmission"]));
        }
        assert!(of("pbr.vfx", &[("F_UNLIT", 1)]).at("extensions/KHR_materials_unlit").is_object());
    }

    #[test]
    fn additive_materials_say_so() {
        let of = |shader: &str, ints: &[(&str, i64)]| {
            let m = made(material(shader, ints, &[("g_flUnlitAdditiveScale1", 4.0)], &[], &[]), &[]);
            (m.at("extras/source2/additive") == true, m.at("extras/source2/gain").as_f64())
        };
        assert_eq!(of("pbr.vfx", &[("F_TRANSLUCENT", 1), ("F_ADDITIVE_BLEND", 1)]), (true, None));
        assert_eq!(of("pbr.vfx", &[("F_TRANSLUCENT", 1), ("F_ADDITIVE_BLEND", 1), ("F_UNLIT", 1)]), (true, Some(4.0)));
        assert_eq!(of("pbr.vfx", &[("F_ADDITIVE_BLEND", 1), ("F_UNLIT", 1)]), (false, None));
        // A flag this shader does not have.
        assert_eq!(of("pbr.vfx", &[("F_TRANSLUCENT", 1), ("F_ADDITIVE", 1), ("F_UNLIT", 1)]), (false, None));
    }

    #[test]
    fn what_is_seen_through_hides_unless_told_otherwise() {
        let says = |shader: &str, flags: &[&str], what: &str| {
            let ints: Vec<(&str, i64)> = flags.iter().map(|f| (*f, 1)).collect();
            made(material(shader, &ints, &[], &[], &[]), &[]).at(what) == true
        };
        let of = |shader: &str, flags: &[&str]| says(shader, flags, "extras/source2/hides");
        assert!(of("pbr.vfx", &["F_TRANSLUCENT"]) && of("pbr.vfx", &["F_TRANSLUCENT", "F_ADDITIVE_BLEND"]));
        assert!(!of("pbr.vfx", &["F_TRANSLUCENT", "F_DISABLE_DEPTH_WRITE"]));
        // What is solid does so anyway.
        assert!(!of("pbr.vfx", &[]) && !of("pbr.vfx", &["F_ALPHA_TEST"]) && !of("generic.vfx", &["F_TRANSLUCENT"]));
        let first = |flags: &[&str]| says("pbr.vfx", flags, "extras/source2/depth first");
        let flag = "F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING";
        assert!(first(&["F_TRANSLUCENT", flag]) && !first(&["F_TRANSLUCENT"]) && !first(&[flag]) && !first(&["F_ALPHA_TEST", flag]));
    }

    #[test]
    fn cutoff_and_opacity_are_the_materials_own() {
        let of = |shader: &str, flag: &str, floats: &[(&str, f32)]| made(material(shader, &[(flag, 1)], floats, &[], &[]), &[]);
        let own = [("g_flAlphaTestReference1", 0.25), ("g_flOpacityScale1", 0.75), ("g_flAlphaTestReference", 0.125)];
        for (shader, floats, want) in [("pbr.vfx", &own[..], 0.25), ("generic.vfx", &own[..], 0.125), ("other.vfx", &own[..], 0.125), ("pbr.vfx", &[][..], 0.5)]
        {
            let m = of(shader, "F_ALPHA_TEST", floats);
            m.near("alphaCutoff", &[want]);
            m.near("pbrMetallicRoughness/baseColorFactor", &[1.0; 4]);
        }
        let m = of("pbr.vfx", "F_TRANSLUCENT", &own);
        assert!(m.at("alphaCutoff").is_null());
        m.near("pbrMetallicRoughness/baseColorFactor", &[1.0, 1.0, 1.0, 0.75]);
        of("pbr.vfx", "F_NOTHING", &own).near("pbrMetallicRoughness/baseColorFactor", &[1.0; 4]);
    }

    #[test]
    fn alpha_that_is_no_opacity_is_left_out() {
        // A tint mask, and a channel nothing fills: these shaders have no cut-outs or no flag set.
        for (shader, slot, flags) in [("environment_texture_set.vfx", "g_tColor1", &[("F_ALPHA_TEST", 1)][..]), ("generic.vfx", "g_tColor", &[][..])] {
            let m = made(material(shader, flags, &[], &[], &[(slot, "t.vtex")]), &[("t", 8, RED)]);
            assert_eq!((m.picture(COLOR), m.at("alphaMode")), (Some((8, [200, 0, 0, 255])), &Json::Null), "{shader}");
            assert_eq!(m.picture(BOTH), None, "{shader}");
        }
    }

    /// Vectors from the game's own `MatrixColorTint3`, `materialsystem2.dll`.
    #[test]
    fn tint_modes_are_the_engines() {
        let near = |a: [f32; 3], b: [f32; 3]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2e-5), "{a:?}, not {b:?}");
        let of = |rgb: [f32; 3], mode| Tint { rgb: rgb.map(f32::to_bits), mode };
        near(of([0.2, 0.6, 0.9], 1).apply([0.5, 0.25, 0.125]), [0.18714, 0.4427, 0.64825]);
        near(of([0.8, 0.1, 0.05], 1).apply([1.0; 3]), [0.97327, 0.31702, 0.27014]);
        near(of([0.1, 0.05, 0.02], 1).apply([0.0, 1.0, 0.3]), [0.30002, 0.46002, 0.29602]);
        near(of([0.5; 3], 1).apply([0.3, 0.2, 0.1]), [0.3, 0.2, 0.1]);
        near(of([0.2, 0.6, 0.9], 0).apply([0.5; 3]), [0.1, 0.3, 0.45]);
        near(of([0.2, 0.6, 0.9], 2).apply([0.5; 3]), [0.2, 0.6, 0.9]);
    }

    /// Vectors from the game's own `MatrixColorCorrect2`, `materialsystem2.dll`.
    #[test]
    fn levels_are_the_engines() {
        let of = |by: [f32; 3], mean: [f32; 3], c, want: [f32; 3]| {
            let got = Levels { by: by.map(f32::to_bits), mean: mean.map(f32::to_bits) }.apply(c);
            assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 2e-5), "{got:?}, not {want:?}");
        };
        of([1.4, 0.6, 1.2], [0.2, 0.3, 0.4], [0.5, 0.25, 0.125], [0.570883, 0.290083, 0.135283]);
        of([0.8, 1.5, 0.7], [0.1, 0.05, 0.02], [0.9, 0.2, 0.4], [0.700976, 0.102476, 0.264176]);
    }

    #[test]
    fn levels_go_into_the_picture_before_the_tint() {
        const GREY: [u8; 4] = [188, 188, 188, 90];
        let of = |shader: &str, by: [f32; 3], tint: f32, ints: &[(&str, i64)], floats: &[(&str, f32)]| {
            let vectors = [("g_vAlbedoContrastSaturationBrightness1", [by[0], by[1], by[2], 0.0]), ("g_vColorTint1", [tint; 4])];
            let slots = [("g_tColor", "mean.vtex"), ("g_tSelfIllumMask", "m.vtex")];
            made(material(shader, ints, floats, &vectors, &slots), &[("mean", 8, GREY), ("m", 4, [255; 4])])
        };
        // 0.503 at half the brightness is 0.2515, sRGB 137; the mean of this texture is 0.25.
        assert_eq!(of("pbr.vfx", [1.0, 1.0, 0.5], 1.0, &[], &[]).picture(COLOR), Some((8, [137, 137, 137, 255])));
        assert_eq!(of("pbr.vfx", [0.0, 1.0, 1.0], 1.0, &[], &[]).picture(COLOR), Some((8, [137, 137, 137, 255])));
        // The tint goes on what the levels leave.
        let m = of("pbr.vfx", [1.0, 1.0, 2.0], 0.5, &[], &[]);
        assert_eq!(m.picture(COLOR), Some((8, [128, 128, 128, 255])));
        m.near("pbrMetallicRoughness/baseColorFactor", &[1.0; 4]);
        for m in [of("pbr.vfx", [1.0; 3], 1.0, &[], &[]), of("other.vfx", [1.0, 1.0, 0.5], 1.0, &[], &[])] {
            assert_eq!(m.picture(COLOR), Some((8, [188, 188, 188, 255])));
        }
        // A glow keeps what a picture cannot hold: 1.006 of a peak of 2.
        let m = of("pbr.vfx", [1.0, 1.0, 2.0], 1.0, &[("F_SELF_ILLUM", 1)], &[("g_flSelfIllumScale1", 1.0)]);
        m.near("extensions/KHR_materials_emissive_strength/emissiveStrength", &[2.0]);
        assert_eq!(m.picture("emissiveTexture"), Some((8, [188, 188, 188, 255])));
    }

    #[test]
    fn a_tint_is_read_as_srgb() {
        let vectors = [("g_vColorTint1", [0.5, 1.0, 0.0, 0.0]), ("g_vSheenColorTint1", [0.5, 1.0, 1.0, 0.0])];
        let m = made(material("pbr.vfx", &[("F_SHEEN", 1)], &[], &vectors, &[("g_tColor", "t.vtex")]), &[("t", 8, RED)]);
        m.near("pbrMetallicRoughness/baseColorFactor", &[f64::from(linear(0.5)), 1.0, 0.0, 1.0]);
        m.near("extensions/KHR_materials_sheen/sheenColorFactor", &[f64::from(linear(0.5)), 1.0, 1.0]);
        assert_eq!(m.picture(COLOR), Some((8, [200, 0, 0, 255])));
    }

    #[test]
    fn a_masked_tint_goes_into_the_picture() {
        const GREY: [u8; 4] = [188, 188, 188, 90];
        let black = [("g_vColorTint1", [0.0, 0.0, 0.0, 0.0])];
        let of = |shader: &str, ints: &[(&str, i64)], slots: &[(&str, &str)], mask: [u8; 4]| {
            made(material(shader, ints, &[], &black, slots), &[("t", 8, GREY), ("m", 16, mask)])
        };
        let slots = [("g_tColor", "t.vtex"), ("g_tTintMask", "m.vtex")];
        // Half the mask, half the way to black in linear light: 188 is 0.503, and half of that is 137.
        let m = of("pbr.vfx", &[("F_ALPHA_TEST", 1)], &slots, [128, 0, 0, 255]);
        assert_eq!(m.picture(COLOR), Some((16, [137, 137, 137, 90])));
        m.near("pbrMetallicRoughness/baseColorFactor", &[1.0; 4]);
        assert_eq!(of("pbr.vfx", &[], &slots, [0; 4]).picture(COLOR), Some((16, [188, 188, 188, 255])));
        // A white mask, no mask and a mask that is off leave the tint to the factor.
        for m in [
            of("pbr.vfx", &[], &slots, [255; 4]),
            of("pbr.vfx", &[("g_bMaskColorTint1", 0)], &slots, [0; 4]),
            of("pbr.vfx", &[], &slots[..1], [0; 4]),
            of("other.vfx", &[], &slots, [0; 4]),
        ] {
            assert_eq!(m.picture(COLOR), Some((8, [188, 188, 188, 255])));
            m.near("pbrMetallicRoughness/baseColorFactor", &[0.0, 0.0, 0.0, 1.0]);
        }
        // Character lighting keeps the mask with the rim light's.
        let both = [("g_tColor", "t.vtex"), ("g_tTintMaskRimLightMask", "m.vtex")];
        assert_eq!(of("pbr.vfx", &[("F_USE_NPR_LIGHTING", 1)], &both, [0; 4]).picture(COLOR), Some((16, [188, 188, 188, 255])));
        // A layer's mask is the alpha of its colour.
        let m = of("environment_layer.vfx", &[], &[("g_tColor1", "t.vtex")], [0; 4]);
        assert_eq!(m.picture(COLOR), Some((8, [154, 154, 154, 255])));
    }

    #[test]
    fn glow_is_the_shaders() {
        // Albedo 188 is 0.503 in linear light; a mask of 128 is one channel, read as it is.
        const GREY: [u8; 4] = [188, 188, 188, 255];
        const HALF: [u8; 4] = [128, 0, 0, 255];
        let of = |ints: &[(&str, i64)], floats: &[(&str, f32)], tint: [f32; 4]| {
            let vectors = [("g_vSelfIllumTint1", tint)];
            let slots = [("g_tColor", "t.vtex"), ("g_tSelfIllumMask", "m.vtex")];
            made(material("pbr.vfx", ints, floats, &vectors, &slots), &[("t", 8, GREY), ("m", 4, HALF)])
        };
        let on = [("F_SELF_ILLUM", 1)];
        let white = [1.0; 4];
        // lerp(a, a, 0.502) * 1 * 0.502 = 0.2525, sRGB 138.
        let m = of(&on, &[("g_flSelfIllumScale1", 1.0)], white);
        assert_eq!(m.picture("emissiveTexture"), Some((8, [138, 138, 138, 255])));
        m.near("emissiveFactor", &[1.0; 3]);
        assert!(m.at("extensions").is_null());
        // The glow takes the colour under it as far as the factor says: lerp(a, 1, 0.502) * 0.502 = 0.3783.
        let m = of(&on, &[("g_flSelfIllumScale1", 1.0), ("g_flSelfIllumAlbedoFactor1", 0.0)], white);
        assert_eq!(m.picture("emissiveTexture"), Some((8, [165, 165, 165, 255])));
        // Over 1 the strength carries the scale, clamped as the engine does, and a bright tint.
        let m = of(&on, &[("g_flSelfIllumScale1", 50.0)], white);
        m.near("extensions/KHR_materials_emissive_strength/emissiveStrength", &[10.0]);
        assert_eq!(m.picture("emissiveTexture"), Some((8, [138, 138, 138, 255])));
        let m = of(&on, &[("g_flSelfIllumScale1", 1.0)], [2.0, 2.0, 0.0, 0.0]);
        m.near("extensions/KHR_materials_emissive_strength/emissiveStrength", &[2.0]);
        // No feature, no scale or no light: nothing glows.
        for m in [of(&[], &[("g_flSelfIllumScale1", 1.0)], white), of(&on, &[], white)] {
            assert!(m.at("emissiveTexture").is_null() && m.at("emissiveFactor").is_null() && m.at("extensions").is_null());
        }
        // The tint of the material is in the albedo too.
        let vectors = [("g_vColorTint1", [0.0, 1.0, 1.0, 0.0])];
        let slots = [("g_tColor", "t.vtex"), ("g_tSelfIllumMask", "m.vtex")];
        let m = made(material("pbr.vfx", &on, &[("g_flSelfIllumScale1", 1.0)], &vectors, &slots), &[("t", 8, GREY), ("m", 4, HALF)]);
        assert_eq!(m.picture("emissiveTexture"), Some((8, [0, 138, 138, 255])));
    }

    #[test]
    fn a_glow_lies_over_the_lit_colour() {
        const GREY: [u8; 4] = [188, 188, 188, 90];
        let of = |scale: f32, tint: [f32; 4], share: f32, mask: u8| {
            let floats = [("g_flSelfIllumScale1", scale), ("g_flSelfIllumAlbedoFactor1", share)];
            let slots = [("g_tColor", "t.vtex"), ("g_tSelfIllumMask", "m.vtex")];
            let vmat = material("pbr.vfx", &[("F_SELF_ILLUM", 1)], &floats, &[("g_vSelfIllumTint1", tint)], &slots);
            made(vmat, &[("t", 8, GREY), ("m", 4, [mask, 0, 0, 255])]).picture(COLOR)
        };
        let red = [1.0, 0.0, 0.0, 0.0];
        assert_eq!(of(5.0, red, 0.0, 255), Some((8, [255, 0, 0, 255])));
        assert_eq!(of(5.0, red, 1.0, 255), Some((8, [188, 0, 0, 255])));
        // Half the mask, half the way.
        assert_eq!(of(5.0, red, 1.0, 128), Some((8, [188, 137, 137, 255])));
        assert_eq!(of(0.5, red, 1.0, 255), Some((8, [188, 137, 137, 255])));
        for same in [of(5.0, red, 1.0, 0), of(0.0, red, 1.0, 255), of(5.0, [1.0; 4], 1.0, 255)] {
            assert_eq!(same, Some((8, [188, 188, 188, 255])));
        }
    }

    #[test]
    fn a_glow_that_turns_with_the_view_carries_its_mask() {
        let of = |tint: [f32; 4], on: i64| {
            let vectors = [("g_vSelfIllumFresnelMaskTint1", tint), ("g_vSelfIllumFresnelMaskRange1", [0.25, 0.75, 0.0, 0.0])];
            let floats = [("g_flSelfIllumScale1", 1.0), ("g_flSelfIllumFresnelMaskExponent1", 2.0)];
            made(material("pbr.vfx", &[("F_SELF_ILLUM", on)], &floats, &vectors, &[("g_tSelfIllumMask", "m.vtex")]), &[("m", 4, [128, 0, 0, 255])])
        };
        let m = of([0.0, 0.0, 1.0, 0.0], 1);
        assert_eq!(m.picture("extras/source2/glow/mask").unwrap().1[0], 128);
        assert_eq!(m.at("extras/source2/glow/fresnel"), &json!({ "tint": [0.0, 0.0, 1.0], "range": [0.25, 0.75], "power": 2.0 }));
        let white = of([1.0; 4], 1);
        assert!(white.at("extras").is_null() && of([0.0; 4], 0).at("extras").is_null());
    }

    #[test]
    fn opacity_by_the_angle_of_view_needs_a_use_for_alpha() {
        let of = |shader: &str, flag: &str, power: f32| {
            let m = made(material(shader, &[(flag, 1)], &[("g_flAlphaAnglePower1", power)], &[], &[]), &[]);
            m.at("extras/source2/thin").as_f64()
        };
        assert_eq!(of("pbr.vfx", "F_TRANSLUCENT", -2.0), Some(-2.0));
        assert_eq!(of("pbr.vfx", "F_ALPHA_TEST", 0.5), Some(0.5));
        assert_eq!([of("pbr.vfx", "F_TRANSLUCENT", 0.0), of("pbr.vfx", "F_NOTHING", 2.0), of("other.vfx", "F_TRANSLUCENT", 2.0)], [None; 3]);
    }

    #[test]
    fn glow_follows_the_materials_expression() {
        use s2_material::expr::{attribute_hash, Expr, Function, Op};
        let call = |name| Op::Func(Function::by_name(name).unwrap());
        let of = |ops: &[Op]| {
            let code = Expr::from_ops(ops.iter().copied()).encode();
            let slots = [("g_tSelfIllumMask", "m.vtex")];
            let vmat = moving("pbr.vfx", &[("F_SELF_ILLUM", 1)], &[("g_flSelfIllumScale1", 3.0)], &[], &slots, &[("g_flSelfIllumScale1", &code)]);
            let m = made(vmat, &[("m", 4, [255; 4])]);
            m.at("extensions/KHR_materials_emissive_strength/emissiveStrength").as_f64().or_else(|| m.at("emissiveFactor/0").as_f64())
        };
        let near = |a: Option<f64>, b: f64| assert!(a.is_some_and(|a| (a - b).abs() < 0.03), "{a:?}, not {b}");
        // 4 + 2 sin(10 t)
        near(of(&[Op::Float(4.0), Op::Float(2.0), call("time"), Op::Float(10.0), Op::Mul, call("sin"), Op::Mul, Op::Add, Op::End]), 4.0);
        // Each moment is clamped, not the average.
        near(of(&[call("time"), Op::Float(1.0), Op::Mod, Op::Float(0.5), Op::Lt, Op::Float(40.0), Op::Mul, Op::End]), 5.0);
        assert_eq!(of(&[Op::Float(0.0), Op::End]), None);
        // What only the game knows leaves the constant.
        near(of(&[Op::Attribute(attribute_hash("$SELFILLUM")), Op::End]), 3.0);
    }

    #[test]
    fn what_moves_is_handed_to_the_page() {
        let slots = [("g_tSelfIllumMask", "m.vtex"), ("g_tColor", "t.vtex")];
        let of = |ints: &[(&str, i64)], floats: &[(&str, f32)], vectors: &[(&str, [f32; 4])], code: &[(&str, &[u8])]| {
            made(moving("pbr.vfx", ints, floats, vectors, &slots, code), &[("m", 4, [128, 0, 0, 255]), ("t", 8, [188, 188, 188, 255])])
        };
        let (on, one) = (("F_SELF_ILLUM", 1), ("g_flSelfIllumScale1", 1.0));
        let up = [0.0, 0.5, 0.0, 0.0];
        // A glow that stands still needs its picture only.
        assert!(of(&[on], &[one], &[], &[]).at("extras").is_null());
        let m = of(&[on], &[one, ("g_flSelfIllumScrollQuantize1", 0.25)], &[("g_vSelfIllumScrollSpeed1", up)], &[]);
        assert_eq!(m.at("extras/source2/glow/flow"), &json!({ "speed": [0.0, 0.5], "every": 0.25 }));
        assert_eq!(m.picture("extras/source2/glow/mask"), Some((4, [128, 0, 0, 255])));
        assert!(m.at("extras/source2/glow/color").is_null() && m.at("extras/source2/flow").is_null());
        // With a tint of its own the shown colour holds the glow: the page gets the colour alone too.
        let red = ("g_vSelfIllumTint1", [1.0, 0.0, 0.0, 0.0]);
        let m = of(&[on], &[one], &[("g_vSelfIllumScrollSpeed1", up), red], &[]);
        assert_eq!(m.picture("extras/source2/glow/color"), Some((8, [188, 188, 188, 255])));
        assert_eq!(m.picture(COLOR), Some((8, [188, 137, 137, 255])));
        // Painted vertices colour the glow as well.
        assert!(of(&[on, ("F_VERTEX_COLOR", 1)], &[one], &[], &[]).at("extras/source2/glow").is_object());
        // Turned and scaled only where the material says it transforms.
        let place = [("g_vAlbedoTexcoordScale1", [2.0, 1.0, 0.0, 0.0]), ("g_vNormalTexcoordOffset1", up)];
        let turn = ("g_flAlbedoTexcoordRotation1", 90.0);
        assert!(of(&[], &[turn], &place, &[]).at("extras").is_null());
        let m = of(&[("F_ENABLE_TEXTURE_TRANSFORMS", 1)], &[turn], &place, &[]);
        assert_eq!(m.at("extras/source2/flow"), &json!({ "color": { "scale": [2.0, 1.0], "angle": 90.0 }, "normal": { "shift": [0.0, 0.5] } }));
    }

    #[test]
    fn formulas_of_time_go_to_the_page_and_others_do_not() {
        use s2_material::expr::Function;
        let call = |name| Op::Func(Function::by_name(name).unwrap());
        let clock = Op::Attribute(attribute_hash("time"));
        let of = |flag: &str, name: &str, ops: &[Op]| {
            let code = Expr::from_ops(ops.iter().copied()).encode();
            let ints = [("F_SELF_ILLUM", 1), ("F_TRANSLUCENT", 1), (flag, 1)];
            made(moving("pbr.vfx", &ints, &[], &[], &[("g_tSelfIllumMask", "m.vtex")], &[(name, &code)]), &[("m", 4, [255; 4])])
        };
        let scale = "g_flSelfIllumScale1";
        let wave = [Op::Float(2.0), Op::Store(3), clock, Op::Load(3), Op::Mul, call("sin"), Op::End];
        let code = json!([2.0, "store3", "time", "load3", "*", "sin", 0.0, 10.0, "clamp"]);
        assert_eq!(of("F_X", scale, &wave).at("extras/source2/glow/scale"), &code);
        let thin = of("F_X", "g_flAlphaAnglePower1", &wave);
        assert_eq!(thin.at("extras/source2/thin/8"), &json!("clamp"));
        assert_eq!(of("F_X", "g_flOpacityScale1", &wave).at("extras/source2/opacity/7"), &json!(1.0));
        // Not of time, of chance, or of the running game.
        let game = Op::Attribute(attribute_hash("$SELFILLUM"));
        for ops in [&[Op::Float(1.0), Op::End][..], &[clock, Op::Float(1.0), call("random"), Op::End], &[clock, game, Op::Add, Op::End]] {
            assert!(!of("F_X", scale, ops).at("extras/source2/glow/scale").is_array());
        }
    }

    #[test]
    fn details_go_to_the_page() {
        let slots = [("g_tColor", "t.vtex"), ("g_tDetail", "d.vtex"), ("g_tMasks1", "m.vtex"), ("g_tSelfIllumMask", "m.vtex")];
        let files = [("t", 8, RED), ("d", 4, [10, 20, 30, 40]), ("m", 2, [99, 0, 0, 255])];
        let of = |ints: &[(&str, i64)], floats: &[(&str, f32)], vectors: &[(&str, [f32; 4])]| {
            made(material("pbr.vfx", &[ints, &[("F_DETAIL", 1)]].concat(), floats, vectors, &slots), &files)
        };
        let at = "extras/source2/detail";
        let m = of(&[("g_nDetailBlendMode1", 2)], &[("g_flDetailBlendFactor1", 0.5)], &[("g_vDetailTexCoordScale1", [3.0, 2.0, 0.0, 0.0])]);
        let x = m.at(at);
        // From the corner: `place` works about the middle.
        assert_eq!(x["flow"], json!({ "scale": [3.0, 2.0], "shift": [1.0, 0.5] }));
        assert_eq!((&x["mode"], &x["much"], &x["tint"]), (&json!(2), &json!(0.5), &json!([1.0, 1.0, 1.0])));
        assert_eq!(m.picture(&format!("{at}/map")), Some((4, [10, 20, 30, 255])));
        assert_eq!(m.picture(&format!("{at}/mask")), Some((2, [99, 0, 0, 255])));
        let m = of(&[("F_ENABLE_TEXTURE_TRANSFORMS", 1)], &[], &[("g_vDetailTexCoordOffset1", [0.0, 3.0, 0.0, 0.0])]);
        assert_eq!((&m.at(at)["flow"], &m.at(at)["much"]), (&json!({ "shift": [0.0, 3.0] }), &json!(1.0)));
        // A glow's picture cannot hold them.
        assert!(of(&[("F_SELF_ILLUM", 1)], &[("g_flSelfIllumScale1", 1.0)], &[]).at("extras/source2/glow").is_object());
        assert!(of(&[], &[("g_flDetailBlendFactor1", 0.0)], &[]).at(at).is_null());
        let second = [("F_SECONDARY_UV", 1), ("g_bUseSecondaryUvForDetail1", 1)];
        assert_eq!(of(&second, &[], &[]).at("extras/source2/second"), &json!(["detail"]));
        assert!(made(material("pbr.vfx", &[], &[], &[], &slots), &files).at("extras").is_null());
    }

    #[test]
    fn the_two_opacities_go_to_the_page() {
        let slots = [("g_tColor", "t.vtex"), ("g_tAltTranslucency", "a.vtex")];
        let vectors = [
            ("g_vTranslucentScrollSpeed0_1", [0.0, 0.2, 0.0, 0.0]),
            ("g_vTranslucentTexcoordScale1_1", [2.0, 1.0, 0.0, 0.0]),
            ("g_vAlbedoScrollSpeed1", [1.0, 0.0, 0.0, 0.0]),
        ];
        let of = |ints: &[(&str, i64)]| {
            let ints = [ints, &[("F_ADVANCED_TRANSLUCENCY", 1), ("g_nTranslucencyBlendMode1", 2)]].concat();
            made(material("pbr.vfx", &ints, &[("g_flTranslucentScrollQuantize0_1", 0.5)], &vectors, &slots), &[("t", 8, RED), ("a", 4, [7, 0, 0, 255])])
        };
        let m = of(&[("F_TRANSLUCENT", 1), ("F_ENABLE_TEXTURE_TRANSFORMS", 1)]);
        let x = m.at("extras/source2/veil");
        assert_eq!((&x["mode"], &x["second"]), (&json!(2), &json!({ "scale": [2.0, 1.0] })));
        assert_eq!(x["first"], json!({ "speed": [0.0, 0.2_f32], "every": 0.5 }));
        assert_eq!(m.picture("extras/source2/veil/map"), Some((4, [7, 0, 0, 255])));
        // The colour scrolls its own way.
        assert_eq!(m.at("extras/source2/flow/color/speed"), &json!([1.0, 0.0]));
        assert!(of(&[("F_ALPHA_TEST", 1)]).at("extras/source2/veil").is_object());
    }

    #[test]
    fn a_pair_that_moves_is_two_formulas() {
        use s2_material::expr::Function;
        let call = |name| Op::Func(Function::by_name(name).unwrap());
        let clock = Op::Attribute(attribute_hash("time"));
        let of = |ops: &[Op]| {
            let code = Expr::from_ops(ops.iter().copied()).encode();
            let stored = [("g_vAlbedoTexcoordOffset1", [0.0, 0.25, 0.0, 0.0])];
            let vmat = moving("pbr.vfx", &[("F_ENABLE_TEXTURE_TRANSFORMS", 1)], &[], &stored, &[], &[("g_vAlbedoTexcoordOffset1", &code)]);
            made(vmat, &[]).at("extras/source2/flow/color/shift").clone()
        };
        let [low, high] = UNBOUND;
        let first = json!([0.5, -0.25, "float2", "time", "*", "frac", low, high, "clamp"]);
        let second = json!([0.5, -0.25, "float2", "time", "*", "frac", "swizzle 85", low, high, "clamp"]);
        assert_eq!(of(&[Op::Float(0.5), Op::Float(-0.25), call("float2"), clock, Op::Mul, call("frac"), Op::End]), json!([first, second]));
        // One number stands for both.
        let both = json!(["time", low, high, "clamp"]);
        let other = json!(["time", "swizzle 85", low, high, "clamp"]);
        assert_eq!(of(&[clock, Op::End]), json!([both, other]));
        // What only the game knows leaves what is stored.
        assert_eq!(of(&[Op::Float(0.0), Op::Attribute(attribute_hash("$OFFSET")), call("float2"), Op::End]), json!([0.0, 0.25]));
    }

    #[test]
    fn a_scale_may_follow_the_clock() {
        let code = Expr::from_ops([Op::Attribute(attribute_hash("time")), Op::End]).encode();
        let of = |name: &str, on: i64| {
            let ints = [("F_DETAIL", 1), ("F_ENABLE_TEXTURE_TRANSFORMS", on)];
            let slots = [("g_tColor", "t.vtex"), ("g_tDetail", "t.vtex")];
            made(moving("pbr.vfx", &ints, &[], &[], &slots, &[(name, &code)]), &[("t", 8, RED)]).at("extras/source2").clone()
        };
        let [low, high] = UNBOUND;
        let free = json!([["time", low, high, "clamp"], ["time", "swizzle 85", low, high, "clamp"]]);
        assert_eq!(of("g_vAlbedoTexcoordScale1", 1)["flow"]["color"], json!({ "scale": free }));
        assert_eq!(of("g_vDetailTexCoordScale1", 1)["detail"]["flow"], json!({ "scale": free }));
        let grows = json!(["time", 0.0, 8.0, "clamp"]);
        let second = json!(["time", "swizzle 85", 0.0, 8.0, "clamp"]);
        // Without transforms a detail stays at its corner.
        let from = json!(["time", 0.0, 8.0, "clamp", 1, "-", 2, "/"]);
        let below = json!(["time", "swizzle 85", 0.0, 8.0, "clamp", 1, "-", 2, "/"]);
        assert_eq!(of("g_vDetailTexCoordScale1", 0)["detail"]["flow"], json!({ "scale": [grows, second], "shift": [from, below] }));
    }

    #[test]
    fn a_branch_goes_by_the_place_of_the_op() {
        use s2_material::expr::Function;
        let clock = Op::Func(Function::by_name("time").unwrap());
        // time < 3 ? 1 : 2, with an end in the middle. Bytes: 3 + 5 + 1 + 5, then 5 + 1, then 5.
        let ops = [clock, Op::Float(3.0), Op::Lt, Op::Branch { then: 14, other: 20 }, Op::Float(1.0), Op::End, Op::Float(2.0), Op::End];
        let expr = Expr::from_ops(ops);
        assert_eq!(json!(page_code(&expr).unwrap()), json!(["time", 3.0, "<", "if 4 6", 1.0, "go 7", 2.0]));
        // Into the middle of an op is nowhere.
        assert!(page_code(&Expr::from_ops([Op::Jump(4), Op::Float(1.0), Op::End])).is_none());
        let random = Op::Func(Function::by_name("random").unwrap());
        assert!(page_code(&Expr::from_ops([Op::Float(1.0), Op::Float(2.0), random, Op::End])).is_none());
    }

    #[test]
    fn values_the_page_cannot_play_are_named() {
        use s2_material::expr::Function;
        let call = |name| Op::Func(Function::by_name(name).unwrap());
        let of = |ints: &[(&str, i64)], name: &str, ops: &[Op]| {
            let code = Expr::from_ops(ops.iter().copied()).encode();
            let vmat = moving("pbr.vfx", ints, &[], &[], &[("g_tSelfIllumMask", "m.vtex")], &[(name, &code)]);
            unplayed(&dl_material::read(&vmat).unwrap()).over_time
        };
        let (scale, tint, glows) = ("g_flSelfIllumScale1", "g_vSelfIllumTint1", [("F_SELF_ILLUM", 1)]);
        let wave = [call("time"), call("sin"), Op::End];
        let chance = [call("time"), Op::Float(1.0), call("random"), Op::End];
        let named = |name: &str, averaged| BTreeMap::from([(name.to_string(), averaged)]);
        assert_eq!(of(&glows, tint, &wave), named(tint, false));
        assert_eq!(of(&glows, scale, &chance), named(scale, true));
        // What is followed, what never changes, and what does nothing.
        assert!(of(&glows, scale, &wave).is_empty() && of(&glows, tint, &[Op::Float(1.0), Op::End]).is_empty() && of(&[], tint, &wave).is_empty());
        assert!(of(&glows, "g_flSelfIllumBrightness1", &wave).is_empty() && of(&glows, "g_vSelfIllumTexcoordOffset1", &wave).is_empty());
    }

    #[test]
    fn levels_come_from_an_expression_that_never_changes() {
        use s2_material::expr::Function;
        let of = |ops: &[Op]| {
            let code = Expr::from_ops(ops.iter().copied()).encode();
            let levels = "g_vAlbedoContrastSaturationBrightness1";
            let vmat = moving("pbr.vfx", &[], &[], &[(levels, [1.0; 4])], &[("g_tColor", "mean.vtex")], &[(levels, &code)]);
            made(vmat, &[("mean", 8, [188, 188, 188, 255])]).picture(COLOR).unwrap().1[0]
        };
        let float3 = Op::Func(Function::by_name("float3").unwrap());
        assert_eq!(of(&[Op::Float(1.0), Op::Float(1.0), Op::Float(0.5), float3, Op::End]), 137);
        assert_eq!(of(&[Op::Attribute(attribute_hash("$LOGOCOLOR")), Op::End]), 188);
    }

    #[test]
    fn colours_above_one_go_to_the_page() {
        let levels = |bright: f32| [("g_vAlbedoContrastSaturationBrightness1", [1.0, 1.0, bright, 0.0])];
        let of = |vectors: &[(&str, [f32; 4])]| made(material("pbr.vfx", &[], &[], vectors, &[("g_tColor", "t.vtex")]), &[("t", 8, [255; 4])]);
        // A finished picture has a second one for the rest.
        let m = of(&levels(4.0));
        assert_eq!(m.picture(COLOR), Some((8, [255; 4])));
        let (_, [r, ..]) = m.picture("extras/source2/over/map").unwrap();
        let scale = m.at("extras/source2/over/scale").as_f64().unwrap() as f32;
        // The brightest texel uses the whole range.
        assert!(r == 255 && (scale - 3.0).abs() < 0.001, "{r} of {scale}");
        assert!(of(&levels(0.5)).at("extras").is_null());
    }

    /// Numbers of game build 27678042.
    #[test]
    #[ignore = "reads the installed game"]
    fn the_games_glows_follow_their_expressions() {
        let Some(corpus) = s2_testkit::Corpus::open() else { return };
        let vpk = s2_vpk::VpkArchive::open(corpus.install().game_vpk()).unwrap();
        // Their constants are 10, 10, 10, 2.5 and 0.
        let want =
            [("t2_sunwalker", 0.0), ("boss_defense_rocket_launcher", 1.0), ("boss_defense_rocket_new", 1.0), ("pocket_body", 0.3), ("doorman_doubledoor", 3.0)];
        let (mut played, mut kept, mut seen) = (0, 0, BTreeMap::new());
        for e in vpk.entries().iter().filter(|e| e.path().ends_with(".vmat_c")) {
            let bytes = vpk.read(e).unwrap();
            let Ok(m) = dl_material::read(&bytes) else { continue };
            let (p, Some(lit)) = (Params::new(&m), look(&m).lit) else { continue };
            let scale = f32::from_bits(lit.scale);
            if p.played("g_flSelfIllumScale1", [0.0, 10.0]).is_some() {
                played += 1;
            } else if m.get(Kind::Dynamic, "g_flSelfIllumScale1").is_some() {
                kept += 1;
                assert_eq!(scale, p.float("g_flSelfIllumScale1").unwrap_or(0.0).clamp(0.0, 10.0), "{}", e.path());
            }
            if let Some((name, near)) = want.iter().find(|w| file_name(e.path()).split('.').next() == Some(w.0)) {
                assert!((scale - near).abs() < 0.02, "{name}: {scale}, not {near}");
                seen.insert(*name, scale);
            }
        }
        assert_eq!((played, kept, seen.len()), (74, 277, want.len()));
    }

    #[test]
    fn a_surface_that_takes_no_light_does_not_glow() {
        let of = |ints: &[(&str, i64)]| {
            let glow = [("g_flSelfIllumScale1", 2.0)];
            let slots = [("g_tColor", "t.vtex"), ("g_tSelfIllumMask", "t.vtex")];
            made(material("pbr.vfx", ints, &glow, &[], &slots), &[("t", 8, RED)]).at("emissiveTexture").is_null()
        };
        assert!(!of(&[("F_SELF_ILLUM", 1)]) && of(&[("F_SELF_ILLUM", 1), ("F_UNLIT", 1)]));
    }

    #[test]
    fn glow_of_other_shaders_needs_a_real_picture() {
        let of = |edge, scale| {
            let vectors = [("g_vSelfIllumTint1", [0.5, 1.0, 0.25, 0.0])];
            made(material("other.vfx", &[], &[("g_flSelfIllumScale1", scale)], &vectors, &[("g_tSelfIllumMask", "t.vtex")]), &[("t", edge, RED)])
        };
        let m = of(8, 3.0);
        m.near("emissiveFactor", &[0.5, 1.0, 0.25]);
        m.near("extensions/KHR_materials_emissive_strength/emissiveStrength", &[3.0]);
        assert!(of(8, 1.0).at("extensions").is_null());
        of(8, 0.5).near("emissiveFactor", &[0.25, 0.5, 0.125]);
        assert!(of(4, 3.0).at("emissiveFactor").is_null() && of(4, 3.0).at("extensions").is_null());
    }

    #[test]
    fn small_normals_count_only_where_they_carry_roughness() {
        let of = |shader: &str| made(material(shader, &[], &[], &[], &[("g_tNormal", "t.vtex")]), &[("t", 4, FLAT)]).picture("normalTexture");
        assert!(of("pbr.vfx").is_some() && of("generic.vfx").is_none());
    }

    #[test]
    fn normals_are_unpacked() {
        // Up the picture, tilted halfway: by hand from the packing.
        const UP: [u8; 4] = [192, 64, 204, 229];
        let of = |shader: &str, slot: &str, floats: &[(&str, f32)]| made(material(shader, &[], floats, &[], &[(slot, "t.vtex")]), &[("t", 8, UP)]);
        let normal = |m: Made| m.picture("normalTexture").unwrap().1;
        let half = [("g_fLayerNormalStrength1", 0.5), ("g_flBumpStrength", 0.0)];
        assert_eq!(normal(of("pbr.vfx", "g_tNormalRoughness", &half)), [128, 218, 217, 255]);
        assert_eq!(normal(of("other.vfx", "g_tNormalRoughness", &half)), [128, 218, 217, 255]);
        assert_eq!(normal(of("environment_layer.vfx", "g_tNormalRoughness1", &half)), [128, 185, 241, 255]);
        assert_eq!(normal(of("generic.vfx", "g_tNormal", &half)), [128, 128, 255, 255]);
        let m = made(material("generic.vfx", &[], &[], &[], &[("g_tNormal", "t.vtex")]), &[("t", 8, [7, 128, 9, 229])]);
        assert_eq!(m.picture(BOTH), None);
        assert_eq!(normal(m), [229, 128, 205, 255]);
        // Two strengths of one texture are two pictures.
        let [a, b] = [1.0f32, 0.5].map(|s| Picture::Normal { file: "t".into(), small: true, packed: Packed::HemiOct, strength: s.to_bits() });
        assert_ne!(format!("{a:?}"), format!("{b:?}"));
    }

    #[test]
    fn environment_roughness_has_levels() {
        let levels = [("g_vLayerRoughnessContrastBrightness1", [0.5, -0.1, 0.0, 0.0])];
        let of = |shader: &str, slot: &str| made(material(shader, &[], &[], &levels, &[(slot, "t.vtex")]), &[("t", 8, [128, 128, 204, 255])]).picture(BOTH);
        assert_eq!(of("environment_layer.vfx", "g_tNormalRoughness1"), Some((8, [0, 153, 0, 255])));
        assert_eq!(of("pbr.vfx", "g_tNormalRoughness"), Some((8, [0, 204, 0, 255])));
    }

    #[test]
    fn sheen_is_not_counted_twice() {
        // The compiler put both vectors into the picture.
        let vectors = [("TextureSheenColor1", [0.5; 4]), ("g_vSheenColorTint1", [0.5, 1.0, 1.0, 0.0]), ("TextureSheenRoughness1", [0.25; 4])];
        let m = made(material("pbr.vfx", &[("F_SHEEN", 1)], &[], &vectors, &[("g_tSheen", "t.vtex")]), &[("t", 8, RED)]);
        let half = f64::from(linear(0.5));
        m.near("extensions/KHR_materials_sheen/sheenColorFactor", &[half, 1.0, 1.0]);
        m.near("extensions/KHR_materials_sheen/sheenRoughnessFactor", &[1.0]);
        assert_eq!(m.picture("extensions/KHR_materials_sheen/sheenRoughnessTexture"), Some((8, RED)));
        let m = made(material("pbr.vfx", &[("F_SHEEN", 1)], &[], &vectors, &[]), &[]);
        m.near("extensions/KHR_materials_sheen/sheenColorFactor", &[half * 0.5, 0.5, 0.5]);
        m.near("extensions/KHR_materials_sheen/sheenRoughnessFactor", &[0.25]);
    }

    #[test]
    fn what_cannot_be_read_is_left_out() {
        for t in ["gone.vtex", "half.vtex"] {
            let m = made(material("pbr.vfx", &[], &[], &[], &[("g_tColor", t)]), &[]);
            assert_eq!((m.picture(COLOR), m.picture(BOTH)), (None, None), "{t}");
        }
        for vmat in [vec![], b"not a material".to_vec()] {
            let m = made(vmat, &[]);
            assert_eq!((m.at("name"), m.1), (&json!("m.vmat"), Paint::Tint { strength: 1.0, opacity: false }));
            m.near("pbrMetallicRoughness/baseColorFactor", &[1.0; 4]);
        }
    }

    #[test]
    fn textures_say_which_lie_by_the_second_set() {
        let of = |flag, uses: &[&str], ints: &[(&str, i64)]| {
            let names: Vec<String> = uses.iter().map(|u| format!("g_bUseSecondaryUvFor{u}1")).collect();
            let ints: Vec<(&str, i64)> = names.iter().map(|n| (n.as_str(), 1)).chain([("F_SECONDARY_UV", flag)]).chain(ints.iter().copied()).collect();
            let slots = [("g_tAmbientOcclusion", "t.vtex"), ("g_tSelfIllumMask", "t.vtex"), ("g_tColor", "t.vtex")];
            made(material("pbr.vfx", &ints, &[("g_flSelfIllumScale1", 1.0)], &[], &slots), &[("t", 8, RED)])
        };
        let all = ["AmbientOcclusion", "SelfIllum", "NprOutlineMask", "Translucency", "Detail"];
        let on = [("F_SELF_ILLUM", 1), ("F_USE_NPR_LIGHTING", 1), ("F_TRANSLUCENT", 1), ("F_ADVANCED_TRANSLUCENCY", 1)];
        let m = of(1, &all, &on);
        assert_eq!((m.at("extras/source2/second"), m.at("occlusionTexture/texCoord")), (&json!(["glow", "outline", "opacity"]), &json!(1)));
        let veil = of(1, &["AltTranslucency"], &on);
        assert_eq!(veil.at("extras/source2/second"), &json!(["veil"]));
        // Such a glow cannot go into the colour's picture, which lies by the first.
        assert!(m.at("extras/source2/glow/mask").is_number());
        // The switches count with the feature only, and each where its texture is used.
        let m = of(0, &all, &on);
        assert!(m.at("extras/source2/second").is_null() && m.at("occlusionTexture/texCoord").is_null() && m.at("extras/source2/glow").is_null());
        let m = of(1, &all, &[]);
        assert_eq!((m.at("extras"), m.at("occlusionTexture/texCoord")), (&Json::Null, &json!(1)));
        assert_eq!(of(1, &["SelfIllum"], &on).at("extras/source2/second"), &json!(["glow"]));
    }

    #[test]
    fn extras_hold_only_what_the_page_reads() {
        let ints = [("F_USE_NPR_LIGHTING", 1), ("F_DISABLE_NPR_OUTLINE", 1), ("F_NO_SPECULAR_AT_FULL_ROUGHNESS", 1), ("F_GLASS", 0)];
        let vectors =
            [("g_vSolidOutlineTint1", [0.5; 4]), ("TextureNprOutlineMask1", [1.0; 4]), ("TextureRimLightMask1", [0.0; 4]), ("g_vColorTint1", [1.0; 4])];
        let slots = [("g_tNprOutlineMask", "t.vtex"), ("g_tTintMaskRimLightMask", "t.vtex"), ("g_tNprTransmissiveColor", "n.vtex"), ("g_tColor", "t.vtex")];
        let m = made(material("pbr.vfx", &ints, &[], &vectors, &slots), &[("t", 8, RED), ("n", 8, FLAT)]);
        let x = m.at("extras/source2");
        assert_eq!(x["ints"], json!({ "F_USE_NPR_LIGHTING": 1, "F_DISABLE_NPR_OUTLINE": 1, "F_NO_SPECULAR_AT_FULL_ROUGHNESS": 1 }));
        assert_eq!(x["vectors"]["TextureNprOutlineMask1"], json!([1.0, 1.0, 1.0, 1.0]));
        assert_eq!(x["vectors"].as_object().unwrap().len(), 2);
        assert_eq!(x["textures"].as_object().unwrap().len(), 3);
        assert_eq!(m.picture("extras/source2/textures/g_tNprTransmissiveColor"), Some((8, FLAT)));
        // One picture for both masks.
        assert_eq!(x["textures"]["g_tNprOutlineMask"], x["textures"]["g_tTintMaskRimLightMask"]);
        assert!(made(material("pbr.vfx", &[], &[], &[], &[]), &[]).at("extras").is_null());
        let glass = |on| made(material("pbr.vfx", &[("F_GLASS", on)], &[], &[], &[(GLASS, "t.vtex")]), &[("t", 8, RED)]).at("extras/source2/textures").clone();
        assert_eq!((glass(1).as_object().map(Map::len), glass(0).as_object().map_or(0, Map::len)), (Some(1), 0));
        let seen = |set: &[(&str, f32)]| {
            made(material("pbr.vfx", &[("F_USE_NPR_LIGHTING", 1), ("F_GLASS", 1)], set, &[], &[]), &[]).at("extras/source2/vectors").clone()
        };
        assert_eq!(seen(&[])[SEEN], json!([0.075_f32, 0.005_f32, 0.005_f32, 0.5]));
        let plain = made(material("pbr.vfx", &[("F_GLASS", 1)], &[], &[], &[]), &[]).at("extras/source2/vectors").clone();
        assert_eq!((plain[SEEN].as_array().map(Vec::len), &plain[REFLECTS]), (Some(4), &json!([0.04_f32])));
        let set = [("g_flCloakFactor1", 0.5), ("g_flCloakRefractAmount1", 0.25), ("g_flCloakBlurAmount1", 0.5), ("g_flCloakBlurFactorMaxRoughness1", 0.25)];
        assert_eq!(seen(&set)[SEEN], json!([0.125, 0.5, 0.125, 0.5]));
        let reflects = |set: &[(&str, f32)]| seen(set)[REFLECTS].clone();
        assert_eq!((reflects(&[]), reflects(&[(REFLECTS, 0.5)])), (json!([0.04_f32]), json!([0.5])));
        // So does the tint of a solid outline; a stored colour stays as it is.
        let solid = |on, floats: &[(&str, f32)], vectors: &[(&str, [f32; 4])]| {
            let ints = [("F_USE_NPR_LIGHTING", 1), (SOLID, on), ("F_CLOAK", 1), ("F_VERTEX_COLOR", 1)];
            made(material("pbr.vfx", &ints, floats, vectors, &[]), &[]).at("extras/source2").clone()
        };
        let x = solid(1, &[(SOLID_PAINT, 0.25)], &[(SOLID_TINT, [0.5, 0.25, 1.0, 0.0])]);
        assert_eq!((&x["vectors"][SOLID_TINT], &x["vectors"][SOLID_PAINT]), (&json!([0.5, 0.25, 1.0]), &json!([0.25])));
        assert_eq!((&x["ints"][SOLID], &x["ints"]["F_CLOAK"]), (&json!(1), &json!(1)));
        let x = solid(1, &[], &[]);
        assert_eq!((&x["vectors"][SOLID_TINT], &x["vectors"][SOLID_PAINT]), (&json!([0.1_f32, 0.1_f32, 0.1_f32]), &json!([0.0])));
        assert!(solid(0, &[], &[(SOLID_TINT, [0.5; 4])])["vectors"][SOLID_TINT].is_null());
        // The outline's thickness counts with its flag only.
        let thick = |on, set: &[(&str, f32)]| {
            let ints = [("F_USE_NPR_LIGHTING", 1), ("F_OVERRIDE_NPR_OUTLINE", on)];
            made(material("pbr.vfx", &ints, set, &[], &[]), &[]).at("extras/source2")["vectors"][THICKNESS].clone()
        };
        assert_eq!((thick(1, &[(THICKNESS, 0.5)]), thick(1, &[]), thick(0, &[(THICKNESS, 0.5)])), (json!([0.5]), json!([0.2_f32]), Json::Null));
    }

    #[test]
    fn pictures_come_from_a_mip_within_the_edge() {
        // Mips lie smallest first: 4x4 green, then 8x8 red.
        let file = vtex(4, 0, (8, 8), 2, &[], &[[0, 200, 0, 255].repeat(16), [200, 0, 0, 255].repeat(64)].concat());
        struct One(Vec<u8>);
        impl FileResolver for One {
            fn resolve(&self, _: &str) -> Option<Vec<u8>> {
                Some(self.0.clone())
            }
        }
        for (edge, want) in [(0, (8, [200, 0, 0, 255])), (8, (8, [200, 0, 0, 255])), (4, (4, [0, 200, 0, 255])), (2, (2, [0, 200, 0, 255]))] {
            let img = pixels("t.vtex_c", &One(file.clone()), edge).unwrap();
            assert_eq!((img.width(), img.get_pixel(0, 0).0), want, "{edge}");
        }
    }
}
