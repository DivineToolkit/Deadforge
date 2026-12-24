//! A game material as a glTF one: which picture goes where, and what the numbers become.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, RgbaImage};
use s2_material::alpha::{color_alpha, AlphaMeaning, AlphaMode};
use s2_material::expr::{evaluate, Inputs, Slot, Want};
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

/// `pbr.vfx` self illumination.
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
    /// Its colour changes with the view: the page needs the mask, in the picture's alpha.
    turns: bool,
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
    /// What the colour is multiplied by over what a factor holds.
    gain: f32,
    /// How strongly glass bends light.
    glass: Option<f32>,
    glow: [f32; 3],
    glow_scale: f32,
    /// Its picture is made with the colour's.
    lit: Option<Glow>,
    sheen: Option<Sheen>,
    paint: Paint,
    ints: Map<String, Json>,
    floats: Map<String, Json>,
    vectors: Map<String, Json>,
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
            gain: 1.0,
            glass: None,
            glow: [1.0; 3],
            glow_scale: 1.0,
            lit: None,
            sheen: None,
            paint: Paint::Tint { strength: 1.0, opacity: false },
            ints: Map::new(),
            floats: Map::new(),
            vectors: Map::new(),
            pictures: BTreeMap::new(),
        }
    }
}

/// The names the page's character shading reads.
const EXTRA_INTS: [&str; 3] = ["F_USE_NPR_LIGHTING", "F_SOLID_COLOR_OUTLINE", "F_DISABLE_NPR_OUTLINE"];
const EXTRA_VECTORS: [&str; 3] = ["g_vSolidOutlineTint1", "TextureNprOutlineMask1", "TextureRimLightMask1"];
/// These too when a glow's colour changes with the view.
const EXTRA_FRESNEL: [&str; 2] = ["g_vSelfIllumFresnelMaskTint1", "g_vSelfIllumFresnelMaskRange1"];
const EXTRA_EXPONENT: &str = "g_flSelfIllumFresnelMaskExponent1";
/// This one when alpha thins the material out by the angle of view.
const EXTRA_ANGLE: &str = "g_flAlphaAnglePower1";
const EXTRA_TEXTURES: [&str; 3] = ["g_tNprOutlineMask", "g_tTintMaskRimLightMask", "g_tNprTransmissiveColor"];

struct Params<'a>(&'a Material<'a>);

impl Params<'_> {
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
        let values = (0..TIMES).map(|i| match evaluate(code, &Inputs::with_material(self.0).time(i as f32 * 0.0971), Want::Value).ok()?.value {
            Slot::Value([v, ..]) if v.is_finite() => Some(v.clamp(range[0], range[1])),
            _ => None,
        });
        Some(values.sum::<Option<f32>>()? / TIMES as f32)
    }
    /// The first of these slots that the material fills.
    fn texture(&self, slots: &[&str]) -> Option<String> {
        slots.iter().find_map(|s| match self.0.get(Kind::Texture, s) {
            Some(Value::Texture(t)) if !t.is_empty() => Some(compiled(t)),
            _ => None,
        })
    }
}

fn look(m: &Material) -> Look {
    let p = Params(m);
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
    let number = |name: Option<&str>| name.and_then(|n| p.float(n));
    let cutoff = number(known.as_ref().map_or(Some("g_flAlphaTestReference"), |k| k.reference)).unwrap_or(0.5);
    let opacity = number(known.as_ref().and_then(|k| k.opacity)).filter(|_| alpha == Alpha::Blend).unwrap_or(1.0);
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
        // The engine clamps it; the shader has none of its own.
        scale: p.played("g_flSelfIllumScale1", [0.0, 10.0]).unwrap_or_else(|| p.float("g_flSelfIllumScale1").unwrap_or(0.0).clamp(0.0, 10.0)).to_bits(),
        peak: 1f32.to_bits(),
        turns: p.rgb(EXTRA_FRESNEL[0]).is_some_and(|v| v != [1.0; 3]),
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
    let (unlit, additive) = (p.on("F_UNLIT"), pbr && p.on("F_ADDITIVE_BLEND"));
    let turns = lit.as_ref().is_some_and(|g| g.turns);
    let thins = pbr && alpha != Alpha::Opaque && p.float(EXTRA_ANGLE).is_some_and(|v| v != 0.0);
    let floats = [(EXTRA_EXPONENT, turns), (EXTRA_ANGLE, thins)].into_iter().filter(|(_, on)| *on).map(|(n, _)| n);
    let vectors = EXTRA_VECTORS.iter().chain(EXTRA_FRESNEL.iter().filter(|_| turns));
    Look {
        tint,
        mask,
        color: tinted,
        levels: p.rgb("g_vAlbedoContrastSaturationBrightness1").filter(|v| pbr && *v != [1.0; 3]),
        alpha,
        cutoff,
        opacity,
        both_sides: p.on("F_RENDER_BACKFACES"),
        metal: p.vector("TextureMetalness1").map(|v| v[0]).or(p.float("g_flMetalness")).unwrap_or(0.0),
        // This shader has no roughness of its own.
        rough: p.vector("TextureRoughness1").filter(|_| shader != "generic.vfx").map_or(1.0, |v| v[0]),
        unlit,
        additive,
        // The shader takes it for both flags together only.
        gain: Some("g_flUnlitAdditiveScale1").filter(|_| unlit && additive).and_then(|n| p.float(n)).unwrap_or(1.0).max(0.0),
        glass: (p.on("F_GLASS") || shader.ends_with("_glass.vfx")).then(|| p.float("g_flIOR").unwrap_or(1.5).clamp(1.0, 3.0)),
        glow: if pbr { [1.0; 3] } else { p.rgb("g_vSelfIllumTint1").or(p.rgb("g_vSelfIllumTint")).unwrap_or([1.0; 3]) },
        glow_scale: lit.as_ref().map_or_else(|| p.float("g_flSelfIllumScale1").or(p.float("g_flSelfIllumScale")).unwrap_or(1.0), Glow::strength),
        lit,
        sheen,
        paint,
        ints: EXTRA_INTS.iter().filter_map(|n| Some((n.to_string(), p.int(n)?.into()))).collect(),
        floats: floats.filter_map(|n| Some((n.to_string(), p.float(n)?.into()))).collect(),
        vectors: vectors.filter_map(|n| Some((n.to_string(), p.vector(n)?.to_vec().into()))).collect(),
        pictures,
    }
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
        if let Some(mut glow) = self.lit.take() {
            glow.peak = coat.peak().to_bits();
            self.glow_scale = glow.strength();
            self.pictures.insert("glow", Picture::Glow { coat: coat.clone(), glow });
        }
        let plain = levels.is_none() && covers.is_none();
        if !tinted && plain {
            return white;
        }
        if plain && self.mask.is_none() && (self.tint.mode == 0 || self.color.is_none()) {
            return self.tint.apply(white);
        }
        self.pictures.insert("color", Picture::Finished { coat, glow: covers, opaque: self.alpha == Alpha::Opaque });
        white
    }

    fn gltf(self, g: &mut Glb, factor: [f32; 3], name: &str, made: &BTreeMap<Picture, Vec<u8>>) -> Surface {
        // The picture of a use, when it could be read.
        let mut texture = |used: &str| {
            let pic = self.pictures.get(used)?;
            Some(g.picture(&format!("{pic:?}"), made.get(pic)?))
        };
        let index = |t: usize| json!({ "index": t });
        let fraction = |c: [f32; 3]| c.map(|x| x.clamp(0.0, 1.0));
        let [r, gr, b] = fraction(factor);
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
        let textures: Map<String, Json> = EXTRA_TEXTURES.iter().filter_map(|n| Some((n.to_string(), texture(n)?.into()))).collect();
        if !(self.ints.is_empty() && self.floats.is_empty() && self.vectors.is_empty() && textures.is_empty()) || self.additive {
            let mut x = json!({ "ints": self.ints, "vectors": self.vectors, "textures": textures });
            if self.additive {
                x["additive"] = true.into();
            }
            if self.gain != 1.0 {
                x["gain"] = self.gain.into();
            }
            if !self.floats.is_empty() {
                x["floats"] = self.floats.into();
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
        Surface { gltf: m, paint: self.paint }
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
        let Some(levels) = self.levels else { return 1.0 };
        let corners = (0..8u8).map(|i| levels.apply([0, 1, 2].map(|k| f32::from(i >> k & 1))));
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
                    image::Rgba([r, g, b, if glow.turns { (m * 255.0).round() as u8 } else { 255 }])
                });
                // Nothing gives off light.
                if img.pixels().all(|p| p.0[..3] == [0; 3]) {
                    return None;
                }
                img
            }
            Picture::Finished { coat, glow, opaque } => {
                let (color, mask, (w, h)) = coat.sources(files, edge);
                let lit = glow.as_ref().and_then(|g| Some((g, pixels(&g.mask, files, edge)?)));
                let (w, h) = lit.as_ref().map_or((w, h), |(_, i)| (w.max(i.width()), h.max(i.height())));
                // A colour that cannot be read leaves its place empty.
                if coat.file.is_some() && color.is_none() {
                    return None;
                }
                let lin = decoded();
                RgbaImage::from_fn(w, h, |x, y| {
                    let c = color.as_ref().map_or([255; 4], |i| sample(i, x, y, w, h));
                    let mut out = coat.at(c, mask.as_ref().map(|i| sample(i, x, y, w, h)[0]), &lin);
                    if let Some((glow, i)) = &lit {
                        out = glow.under(out, f32::from(sample(i, x, y, w, h)[0]) / 255.0);
                    }
                    let [r, g, b] = out.map(encoded);
                    image::Rgba([r, g, b, if *opaque { 255 } else { c[3] }])
                })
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
        paths.iter().map(|p| files.resolve(&compiled(p)).and_then(|b| Material::parse(&b).ok().map(|m| look(&m))).unwrap_or_default()).collect();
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
            assert_eq!(of("pbr.vfx", &[(f, 1)]).at("alphaMode"), "BLEND", "{f}");
        }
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
        assert_eq!(of("pbr.vfx", &[("F_ADDITIVE_BLEND", 1), ("F_UNLIT", 1)]), (true, Some(4.0)));
        // A flag this shader does not have.
        assert_eq!(of("pbr.vfx", &[("F_TRANSLUCENT", 1), ("F_ADDITIVE", 1), ("F_UNLIT", 1)]), (false, None));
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
        assert_eq!(m.picture("emissiveTexture").unwrap().1[3], 128);
        let x = m.at("extras/source2");
        assert_eq!(x["floats"], json!({ "g_flSelfIllumFresnelMaskExponent1": 2.0 }));
        assert_eq!(x["vectors"], json!({ "g_vSelfIllumFresnelMaskTint1": [0.0, 0.0, 1.0, 0.0], "g_vSelfIllumFresnelMaskRange1": [0.25, 0.75, 0.0, 0.0] }));
        let white = of([1.0; 4], 1);
        assert_eq!(white.picture("emissiveTexture").unwrap().1[3], 255);
        assert!(white.at("extras").is_null() && of([0.0; 4], 0).at("extras").is_null());
    }

    #[test]
    fn opacity_by_the_angle_of_view_needs_a_use_for_alpha() {
        let of = |shader: &str, flag: &str, power: f32| {
            let m = made(material(shader, &[(flag, 1)], &[("g_flAlphaAnglePower1", power)], &[], &[]), &[]);
            m.at("extras/source2/floats/g_flAlphaAnglePower1").as_f64()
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

    /// Numbers of the game build of 2026-12.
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
            let Ok(m) = Material::parse(&bytes) else { continue };
            let (p, Some(lit)) = (Params(&m), look(&m).lit) else { continue };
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
        assert_eq!((played, kept, seen.len()), (57, 349, want.len()));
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
    fn extras_hold_only_what_the_page_reads() {
        let ints = [("F_USE_NPR_LIGHTING", 1), ("F_DISABLE_NPR_OUTLINE", 1), ("F_GLASS", 0)];
        let vectors =
            [("g_vSolidOutlineTint1", [0.5; 4]), ("TextureNprOutlineMask1", [1.0; 4]), ("TextureRimLightMask1", [0.0; 4]), ("g_vColorTint1", [1.0; 4])];
        let slots = [("g_tNprOutlineMask", "t.vtex"), ("g_tTintMaskRimLightMask", "t.vtex"), ("g_tNprTransmissiveColor", "n.vtex"), ("g_tColor", "t.vtex")];
        let m = made(material("pbr.vfx", &ints, &[], &vectors, &slots), &[("t", 8, RED), ("n", 8, FLAT)]);
        let x = m.at("extras/source2");
        assert_eq!(x["ints"], json!({ "F_USE_NPR_LIGHTING": 1, "F_DISABLE_NPR_OUTLINE": 1 }));
        assert_eq!(x["vectors"]["g_vSolidOutlineTint1"], json!([0.5, 0.5, 0.5, 0.5]));
        assert_eq!(x["vectors"].as_object().unwrap().len(), 3);
        assert_eq!(x["textures"].as_object().unwrap().len(), 3);
        assert_eq!(m.picture("extras/source2/textures/g_tNprTransmissiveColor"), Some((8, FLAT)));
        // One picture for both masks.
        assert_eq!(x["textures"]["g_tNprOutlineMask"], x["textures"]["g_tTintMaskRimLightMask"]);
        assert!(made(material("pbr.vfx", &[], &[], &[], &[]), &[]).at("extras").is_null());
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
