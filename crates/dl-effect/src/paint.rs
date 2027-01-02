//! The materials of models and cables: what never changes is for the page, the numbers are worked out for each particle.

use s2_material::expr::{attribute_hash, evaluate, matrix_color_tint3, param_of, Context, ParamValue, Slot, Want};
use s2_material::{Kind, Material, Value};

use crate::info::{Alpha, Jitter, ModelOutline, Surface, Wave};

/// Floats of one [`Paint::values`]: the tint's three rows, contrast, saturation and brightness, the strength of the
/// particle's colour, the glow's tint, scale and share of the colour under it, its tint, range and exponent towards the
/// middle, where the alpha is cut, the opacity, the gain, the power by the angle, two rows for each [`Flow`], and of the details how
/// strong they are, their tint and two rows.
pub(crate) const VALUES: usize = 65;

/// A number of the shader: its name, what it is when the material has none, and the bounds the engine keeps it in.
pub(crate) type Number = (&'static str, [f32; 4], [f32; 2]);
pub(crate) const FREE: [f32; 2] = [f32::NEG_INFINITY, f32::INFINITY];
const fn all(v: f32) -> [f32; 4] {
    [v; 4]
}

const TINT: Number = ("g_vColorTint1", all(1.0), FREE);
const LEVELS: Number = ("g_vAlbedoContrastSaturationBrightness1", all(1.0), FREE);
const PARTICLE: Number = ("g_fVertexColorStrength1", all(1.0), [0.0, 1.0]);
const GLOW_TINT: Number = ("g_vSelfIllumTint1", all(1.0), FREE);
const GLOW: Number = ("g_flSelfIllumScale1", all(0.0), [0.0, 10.0]);
const GLOW_SHARE: Number = ("g_flSelfIllumAlbedoFactor1", all(1.0), [0.0, 1.0]);
const EDGE_TINT: Number = ("g_vSelfIllumFresnelMaskTint1", all(1.0), FREE);
const EDGE_RANGE: Number = ("g_vSelfIllumFresnelMaskRange1", [0.0, 1.0, 0.0, 0.0], [0.0, 1.0]);
const EDGE_POWER: Number = ("g_flSelfIllumFresnelMaskExponent1", all(5.0), [0.001, 10.0]);
const CUT: Number = ("g_flAlphaTestReference1", all(0.5), [0.01, 0.99]);
const OPACITY: Number = ("g_flOpacityScale1", all(1.0), [0.0, 1.0]);
const GAIN: Number = ("g_flUnlitAdditiveScale1", all(1.0), [0.0, 32.0]);
const ANGLE: Number = ("g_flAlphaAnglePower1", all(0.0), [-8.0, 8.0]);
/// The glow of a cable.
const CABLE_GLOW: Number = ("g_flSelfIllumAmount", all(0.0), FREE);

/// How one texture lies on the surface and scrolls: speed, steps of time, scale, degrees, offset.
type Flow = [Number; 5];
const SPEED: [f32; 2] = [-10.0, 10.0];
/// Of a detail where the textures are not placed. What the shader works a place out of has no bounds.
const SCALE: [f32; 2] = [0.0, 8.0];
const FLOWS: [Flow; 4] = [
    [
        ("g_vAlbedoScrollSpeed1", all(0.0), SPEED),
        ("g_flAlbedoScrollQuantize1", all(0.0), FREE),
        ("g_vAlbedoTexcoordScale1", all(1.0), FREE),
        ("g_flAlbedoTexcoordRotation1", all(0.0), FREE),
        ("g_vAlbedoTexcoordOffset1", all(0.0), FREE),
    ],
    [
        ("g_vTranslucentScrollSpeed0_1", all(0.0), SPEED),
        ("g_flTranslucentScrollQuantize0_1", all(0.0), FREE),
        ("g_vTranslucentTexcoordScale0_1", all(1.0), FREE),
        ("g_flTranslucentTexcoordRotation0_1", all(0.0), FREE),
        ("g_vTranslucentTexcoordOffset0_1", all(0.0), FREE),
    ],
    [
        ("g_vTranslucentScrollSpeed1_1", all(0.0), SPEED),
        ("g_flTranslucentScrollQuantize1_1", all(0.0), FREE),
        ("g_vTranslucentTexcoordScale1_1", all(1.0), FREE),
        ("g_flTranslucentTexcoordRotation1_1", all(0.0), FREE),
        ("g_vTranslucentTexcoordOffset1_1", all(0.0), FREE),
    ],
    [
        ("g_vSelfIllumScrollSpeed1", all(0.0), SPEED),
        ("g_flSelfIllumScrollQuantize1", all(0.0), FREE),
        ("g_vSelfIllumTexcoordScale1", all(1.0), FREE),
        ("g_flSelfIllumTexcoordRotation1", all(0.0), FREE),
        ("g_vSelfIllumTexcoordOffset1", all(0.0), FREE),
    ],
];

const DETAIL: Number = ("g_flDetailBlendFactor1", all(1.0), [0.0, 1.0]);
const DETAIL_TINT: Number = ("g_vDetailColorTint1", all(1.0), FREE);
const DETAIL_PLACE: [Number; 3] =
    [("g_vDetailTexCoordScale1", all(1.0), FREE), ("g_flDetailTexCoordRotation1", all(0.0), FREE), ("g_vDetailTexCoordOffset1", all(0.0), FREE)];

const EDGE: Number = ("g_flOverrideNprOutlineThickness1", all(0.2), [0.0, 2.0]);
/// How wide an outline is when the material does not say.
const EDGE_WIDTH: f32 = 0.1;
const SOLID_TINT: Number = ("g_vSolidOutlineTint1", all(0.1), FREE);
const SOLID_PAINT: Number = ("g_fSolidOutlineVertexColorTint1", all(0.0), [0.0, 1.0]);

const STRONG: [f32; 2] = [0.0, 64.0];
const FAST: [f32; 2] = [0.0, 40.0];
const OFTEN: [f32; 2] = [-0.5, 0.5];
const JITTER_EVERY: Number = ("g_flJitterQuantizeTime1", all(0.0), FREE);
const JITTER_STEPS: Number = ("g_flJitterQuantizeDisplacement1", all(0.0), FREE);
const JITTER_ADDED: Number = ("g_vJitterExpression1", all(0.0), [-1024.0, 1024.0]);
/// How often, how fast, and how far along x, y and z.
const WAVES: [[Number; 5]; 2] = [
    [
        ("g_vJitterFrequenciesA1", [0.02, 0.04, 0.08, 0.0], OFTEN),
        ("g_flJitterSpeedA1", all(10.0), FAST),
        ("g_vJitterAmplitudesXA1", [4.0, 0.0, 0.0, 0.0], STRONG),
        ("g_vJitterAmplitudesYA1", [0.0, 4.0, 0.0, 0.0], STRONG),
        ("g_vJitterAmplitudesZA1", [0.0, 0.0, 4.0, 0.0], STRONG),
    ],
    [
        ("g_vJitterFrequenciesB1", [0.05, 0.09, 0.17, 0.0], OFTEN),
        ("g_flJitterSpeedB1", all(7.0), FAST),
        ("g_vJitterAmplitudesXB1", all(0.0), STRONG),
        ("g_vJitterAmplitudesYB1", all(0.0), STRONG),
        ("g_vJitterAmplitudesZB1", all(0.0), STRONG),
    ],
];
const SHAKES_ALIKE: &str = "its surface does not shake more or less over time";

/// By [`Surface::textures`], what the switch of each for the second set of texture coordinates is called.
const SECOND_UV: [Option<&str>; 8] =
    [Some("Translucency"), Some("AltTranslucency"), None, Some("SelfIllum"), Some("NprOutlineMask"), Some("Detail"), None, Some("JitterMask")];

/// What the page does not do for a feature that is on.
const LEFT_OUT: [(&str, &str); 4] = [
    ("F_GLASS", "it does not bend what is behind it"),
    ("F_CLOAK", "the game can cloak it, and then it bends what is behind it"),
    ("F_SHEEN", "its sheen is not drawn"),
    ("F_USE_STATUS_EFFECTS_PROXY", "the game can give it another color while something works on the hero"),
];

/// A parameter as the engine holds it.
struct Param {
    hash: u32,
    constant: Slot,
    code: Option<Vec<u8>>,
}

/// What the expressions of a material read.
struct Reads<'a> {
    params: &'a [Param],
    /// By the hash of the name.
    attributes: &'a [(u32, [f32; 4])],
    time: f32,
}

impl Context for Reads<'_> {
    fn attribute(&self, hash: u32) -> Option<Slot> {
        let given = self.attributes.iter().find(|(h, _)| *h == hash).map(|(_, v)| *v);
        // The engine sets the clock for every view.
        given.or_else(|| (hash == CLOCK).then_some([self.time; 4])).map(Slot::Value)
    }

    fn param(&self, hash: u32) -> Option<ParamValue<'_>> {
        self.params.iter().find(|p| p.hash == hash).map(|p| ParamValue { constant: p.constant.clone(), expression: p.code.as_deref() })
    }

    fn time(&self) -> f32 {
        self.time
    }
}

/// The attribute `time`.
const CLOCK: u32 = 0x9644_85CC;

pub(crate) use s2_material::expr::attribute_hash as named;

/// Whether the game counts a material as seen through: an attribute of its shader, not of what the page draws.
pub(crate) fn is_translucent(bytes: &[u8]) -> bool {
    let Ok(m) = dl_material::read(bytes) else { return false };
    let on = |n: &&str| matches!(m.get(Kind::Int, n), Some(Value::Int(v)) if v > 0);
    match m.shader().to_ascii_lowercase().as_str() {
        "pbr.vfx" => ["F_TRANSLUCENT", "F_CLOAK", "F_GLASS"].iter().any(on),
        "generic.vfx" | "zipline.vfx" => on(&"F_TRANSLUCENT"),
        "refract.vfx" | "cosmic_veil.vfx" | "spritecard.vfx" => true,
        _ => false,
    }
}

/// A material that the page can draw.
pub(crate) struct Paint {
    params: Vec<Param>,
    tint_mode: i32,
    /// The textures are turned, moved and scaled.
    placed: bool,
    cable: bool,
    /// Its numbers when no expression and no clock changes them.
    fixed: Option<[f32; VALUES]>,
}

impl Paint {
    /// Only the parameters of `m`.
    pub fn plain(m: &Material<'_>) -> Paint {
        let mut hashes: Vec<u32> = Vec::new();
        for k in [Kind::Int, Kind::Float, Kind::Vector, Kind::Texture, Kind::Dynamic, Kind::DynamicTexture] {
            hashes.extend(m.params(k).map(|p| attribute_hash(p.name)));
        }
        hashes.sort_unstable();
        hashes.dedup();
        let param = |h: u32| param_of(m, h).map(|p| Param { hash: h, constant: p.constant, code: p.expression.map(<[u8]>::to_vec) });
        Paint { params: hashes.into_iter().filter_map(param).collect(), tint_mode: 0, placed: false, cable: false, fixed: None }
    }

    #[cfg(test)]
    pub fn empty() -> Paint {
        Paint { params: Vec::new(), tint_mode: 0, placed: false, cable: false, fixed: None }
    }

    /// With what the page needs to know, its textures numbered by `texture`; or why it is not drawn.
    pub fn read(name: &str, bytes: &[u8], mut texture: impl FnMut(&str) -> Option<usize>) -> Result<(Paint, Surface), String> {
        let m = dl_material::read(bytes).map_err(|e| e.to_string())?;
        let shader = m.shader().to_ascii_lowercase();
        let cable = shader == "cables.vfx";
        if !cable && shader != "pbr.vfx" {
            return Err(format!("how {shader} draws is not known to the preview yet"));
        }
        let int = |n: &str| if let Some(Value::Int(v)) = m.get(Kind::Int, n) { Some(v) } else { None };
        let on = |n: &str| int(n).is_some_and(|v| v > 0);
        let mut paint = Paint { tint_mode: int("g_nTextureColorTintMode1").unwrap_or(0), placed: on("F_ENABLE_TEXTURE_TRANSFORMS"), cable, ..Paint::plain(&m) };
        let translucent = on("F_TRANSLUCENT") || on("F_ADDITIVE_BLEND");
        let alpha = match (translucent, on("F_ALPHA_TEST")) {
            _ if cable => Alpha::None,
            (true, _) => Alpha::Blend,
            (_, true) => Alpha::Cut,
            _ => Alpha::None,
        };
        let npr = on("F_USE_NPR_LIGHTING");
        let glows = on("F_SELF_ILLUM") || cable;
        let two = on("F_ADVANCED_TRANSLUCENCY") && alpha != Alpha::None;
        let mut slot = |used: bool, name: &str| used.then(|| paint.texture(name)).flatten().and_then(|t| texture(&t));
        let shakes = int("F_JITTER_VERTICES").filter(|v| *v > 0 && !cable);
        // The rule of the shader's own attributes.
        let outlined = npr && !["F_DISABLE_NPR_OUTLINE", "F_TRANSLUCENT", "F_UNLIT", "F_CLOAK", "F_GLASS"].iter().any(|f| on(f));
        let textures = [
            (true, "g_tColor"),
            (two, "g_tAltTranslucency"),
            (!cable, if npr { "g_tTintMaskRimLightMask" } else { "g_tTintMask" }),
            (glows && !cable, "g_tSelfIllumMask"),
            (outlined, "g_tNprOutlineMask"),
            (on("F_DETAIL") && !cable, "g_tDetail"),
            (on("F_DETAIL") && !cable, "g_tMasks1"),
            (shakes.is_some(), "g_tJitterMask"),
        ]
        .map(|(used, name)| slot(used, name));
        let by_second = |i: usize| on("F_SECONDARY_UV") && !cable && (i > 0 || two) && SECOND_UV[i].is_some_and(|n| on(&format!("g_bUseSecondaryUvFor{n}1")));
        let surface = Surface {
            name: name.to_owned(),
            textures,
            second_uv: std::array::from_fn(|i| textures[i].is_some() && by_second(i)),
            mean: [0.0; 3],
            alpha,
            additive: on("F_ADDITIVE_BLEND"),
            both_sides: on("F_RENDER_BACKFACES"),
            keeps_depth: alpha == Alpha::Blend && on("F_DISABLE_DEPTH_WRITE"),
            depth_first: alpha == Alpha::Blend && on("F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING"),
            lit: !on("F_UNLIT"),
            glows,
            two_alphas: two.then(|| int("g_nTranslucencyBlendMode1").unwrap_or(0)),
            masks_tint: int("g_bMaskColorTint1") != Some(0),
            masks_particle: int("g_bMaskVertexColorTint1") != Some(0),
            particle_first: int("g_bApplyTintToVertexColors1").is_some_and(|v| v != 0),
            painted: on("F_VERTEX_COLOR") || on("F_PAINT_VERTEX_COLORS"),
            levels: false,
            details: textures[5].map(|_| int("g_nDetailBlendMode1").unwrap_or(0)),
            outline: outlined.then(|| paint.outline(on("F_SOLID_COLOR_OUTLINE"), on("F_OVERRIDE_NPR_OUTLINE"))),
            jitter: shakes.map(|mode| paint.jitter(mode == 1)),
            left_out: LEFT_OUT.iter().filter(|(f, _)| on(f)).map(|(_, why)| (*why).into()).collect(),
        };
        let mut surface = surface;
        let undrawn = [
            (on("F_DETAIL") && surface.details.is_none(), "its texture of details is not drawn"),
            (on("F_JITTER_VERTICES") && surface.jitter.is_none(), "its surface does not shake"),
            (cable && (on("F_SOLID_COLOR_OUTLINE") || on("F_OVERRIDE_NPR_OUTLINE")), "its outline is not drawn"),
        ];
        surface.left_out.extend(undrawn.into_iter().filter(|(on, _)| *on).map(|(_, why)| why.to_owned()));
        if shakes.is_some() && jitter().any(|n| paint.param(n.0).is_some_and(|p| p.code.is_some())) {
            surface.left_out.push(SHAKES_ALIKE.into());
        }
        let levels = paint.param(LEVELS.0).is_some_and(|p| p.code.is_some() || paint.number(LEVELS, &[], 0.0)[..3] != [1.0; 3]);
        if paint.is_still() {
            paint.fixed = Some(paint.work_out(&[], 0.0));
        }
        Ok((paint, Surface { levels, ..surface }))
    }

    fn outline(&self, solid: bool, wide: bool) -> ModelOutline {
        let get = |n| self.number(n, &[], 0.0);
        let [r, g, b, _] = get(SOLID_TINT);
        ModelOutline { solid, width: if wide { get(EDGE)[0] } else { EDGE_WIDTH }, tint: [r, g, b].map(linear), painted: get(SOLID_PAINT)[0] }
    }

    fn jitter(&self, in_world: bool) -> Jitter {
        let one = |n| self.number(n, &[], 0.0)[0];
        let three = |n| {
            let [x, y, z, _] = self.number(n, &[], 0.0);
            [x, y, z]
        };
        let waves = WAVES.map(|[often, speed, x, y, z]| Wave { often: three(often), speed: one(speed), far: [x, y, z].map(three) });
        Jitter { in_world, every: one(JITTER_EVERY), steps: one(JITTER_STEPS), added: three(JITTER_ADDED), waves }
    }

    fn param(&self, name: &str) -> Option<&Param> {
        let hash = attribute_hash(name);
        self.params.iter().find(|p| p.hash == hash)
    }

    /// The texture of a slot. An expression that needs what only the game knows leaves the stored one.
    pub fn texture(&self, slot: &str) -> Option<String> {
        let p = self.param(slot)?;
        let given = p.code.as_deref().and_then(|c| evaluate(c, &Reads { params: &self.params, attributes: &[], time: 0.0 }, Want::Texture).ok());
        let file = |s: &Slot| if let Slot::Texture(t) = s { Some(t.clone()).filter(|t| !t.is_empty()) } else { None };
        given.and_then(|e| file(&e.value)).or_else(|| file(&p.constant))
    }

    /// Whether nothing changes its numbers.
    fn is_still(&self) -> bool {
        let numbers = [
            TINT,
            LEVELS,
            PARTICLE,
            GLOW_TINT,
            GLOW,
            GLOW_SHARE,
            EDGE_TINT,
            EDGE_RANGE,
            EDGE_POWER,
            CUT,
            OPACITY,
            GAIN,
            ANGLE,
            CABLE_GLOW,
            DETAIL,
            DETAIL_TINT,
        ];
        let all = || numbers.iter().chain(FLOWS.iter().flatten()).chain(&DETAIL_PLACE);
        let scrolls = |f: &Flow| self.number(f[0], &[], 0.0)[..2] != [0.0; 2];
        all().filter_map(|n| self.param(n.0)).all(|p| p.code.is_none()) && !FLOWS.iter().any(scrolls)
    }

    pub fn number(&self, (name, none, [low, high]): Number, attributes: &[(u32, [f32; 4])], time: f32) -> [f32; 4] {
        let Some(p) = self.param(name) else { return none };
        let cx = Reads { params: &self.params, attributes, time };
        let given = p.code.as_deref().and_then(|c| match evaluate(c, &cx, Want::Value).ok()?.value {
            Slot::Value(v) => Some(v),
            Slot::Texture(_) => None,
        });
        let v = given.unwrap_or(if let Slot::Value(v) = p.constant { v } else { none });
        // As the engine does it: no number stays none.
        v.map(|v| {
            if v < low {
                low
            } else if v > high {
                high
            } else {
                v
            }
        })
    }

    /// Its numbers for a particle with these attributes at `time`.
    pub fn values(&self, attributes: &[(u32, [f32; 4])], time: f32) -> [f32; VALUES] {
        self.fixed.unwrap_or_else(|| self.work_out(attributes, time))
    }

    fn work_out(&self, attributes: &[(u32, [f32; 4])], time: f32) -> [f32; VALUES] {
        let get = |n: Number| self.number(n, attributes, time);
        let one = |n: Number| get(n)[0];
        let [r, g, b, _] = get(TINT);
        let tint = matrix_color_tint3([r, g, b].map(linear), 0.85, self.tint_mode);
        let mut out = Vec::with_capacity(VALUES);
        tint.iter().take(3).for_each(|row| out.extend(row));
        out.extend(&get(LEVELS)[..3]);
        out.push(one(PARTICLE));
        out.extend(&get(GLOW_TINT)[..3]);
        out.extend([one(if self.cable { CABLE_GLOW } else { GLOW }), one(GLOW_SHARE)]);
        out.extend(&get(EDGE_TINT)[..3]);
        out.extend(&get(EDGE_RANGE)[..2]);
        out.extend([EDGE_POWER, CUT, OPACITY, GAIN, ANGLE].map(one));
        for f in FLOWS {
            out.extend(self.flow(f.map(get), time));
        }
        let [r, g, b, _] = get(DETAIL_TINT);
        out.push(one(DETAIL));
        out.extend([r, g, b].map(linear));
        let [scale, turn, offset] = DETAIL_PLACE.map(get);
        out.extend(if self.placed {
            self.flow([[0.0; 4], [0.0; 4], scale, turn, offset], 0.0)
        } else {
            let [x, y, ..] = scale.map(|v| v.clamp(SCALE[0], SCALE[1]));
            [x, 0.0, 0.0, 0.0, y, 0.0]
        });
        let mut all = [0.0; VALUES];
        all.iter_mut().zip(out).for_each(|(a, v)| *a = v);
        all
    }

    /// The two rows that take a vertex's texture coordinates to where the texture is read.
    fn flow(&self, [speed, every, scale, turn, offset]: [[f32; 4]; 5], time: f32) -> [f32; 6] {
        let t = if every[0] == 0.0 { time } else { (time / every[0]).round_ties_even() * every[0] };
        let [u, v] = [speed[0], speed[1]].map(|s| (s * t) - (s * t).floor());
        if !self.placed {
            return [1.0, 0.0, u, 0.0, 1.0, v];
        }
        // Whole lengths of a texture that repeats only cost precision.
        let offset = offset.map(|v| v % 1.0);
        let (s, c) = turn[0].to_radians().sin_cos();
        let row = |k: f32, a: f32, b: f32, shift: f32| [k * a, k * b, k * (a * u + b * v) + shift + 0.5 - 0.5 * k * (a + b)];
        let ([a, b, x], [d, e, y]) = (row(scale[0], c, -s, offset[0]), row(scale[1], s, c, offset[1]));
        [a, b, x, d, e, y]
    }
}

/// Every number that says how a surface shakes.
fn jitter() -> impl Iterator<Item = &'static Number> {
    [&JITTER_EVERY, &JITTER_STEPS, &JITTER_ADDED].into_iter().chain(WAVES.iter().flatten())
}

/// Of an sRGB value; one past 0 to 1 is taken into it, as the engine's own function does.
pub(crate) fn linear(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint(placed: bool, params: &[(&str, [f32; 4])]) -> Paint {
        let params = params.iter().map(|(n, v)| Param { hash: attribute_hash(n), constant: Slot::Value(*v), code: None }).collect();
        Paint { params, tint_mode: 0, placed, cable: false, fixed: None }
    }

    #[test]
    fn a_material_without_numbers_changes_nothing() {
        let p = paint(false, &[]);
        let v = p.values(&[], 3.0);
        assert!(p.is_still());
        assert_eq!((v[15], v[19], v[28], v[29]), (1.0, 0.0, 1.0, 1.0));
        assert_eq!(v[31..37], [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
        assert_eq!(v[55..], [1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    }

    #[test]
    fn the_clock_is_an_attribute_too() {
        use s2_material::expr::{Expr, Op};
        let mut p = paint(false, &[("g_flSelfIllumScale1", [5.0; 4])]);
        p.params[0].code = Some(Expr::from_ops([Op::Attribute(attribute_hash("time")), Op::End]).encode());
        assert_eq!([0.0, 3.0].map(|t| p.values(&[], t)[19]), [0.0, 3.0]);
        assert_eq!(p.values(&[(CLOCK, [7.0; 4])], 3.0)[19], 7.0, "what a renderer sets comes first");
    }

    #[test]
    fn numbers_stay_in_their_bounds_and_textures_scroll() {
        let p = paint(true, &[("g_flSelfIllumScale1", [30.0; 4]), ("g_vAlbedoScrollSpeed1", [0.5, -0.25, 0.0, 0.0]), ("g_vAlbedoTexcoordScale1", [2.0; 4])]);
        assert!(!p.is_still());
        let v = p.values(&[], 1.0);
        assert_eq!(v[19], 10.0);
        // Scaled about the middle: 2 * (0.5 - 0.5) + 0.5 + 2 * scrolled.
        assert_eq!(v[31..37], [2.0, 0.0, 0.5, 0.0, 2.0, 1.0]);
    }

    /// As the glow of the sapphire shrine has it.
    #[test]
    fn a_formula_moves_a_texture_without_end() {
        use s2_material::expr::{Expr, Function, Op};
        let call = |name| Op::Func(Function::by_name(name).unwrap());
        let clock = Op::Attribute(attribute_hash("time"));
        let ops = [clock, Op::Float(-0.1), Op::Mul, clock, Op::Float(0.4), Op::Mul, call("float2"), Op::End];
        let mut p = paint(true, &[("g_vDetailTexCoordOffset1", [0.0; 4])]);
        p.params[0].code = Some(Expr::from_ops(ops).encode());
        for t in [60.0, 3600.0] {
            let [a, b] = [t, t + 0.5].map(|t| p.values(&[], t));
            for (i, by) in [(61, -0.05), (64, 0.2)] {
                let moved = b[i] - a[i] - by;
                assert!((moved - moved.round()).abs() < 1e-3, "{} to {} at {t}", a[i], b[i]);
                assert!(a[i].abs() <= 1.0 && b[i].abs() <= 1.0, "whole lengths of the texture go off");
            }
        }
    }

    #[test]
    fn only_what_a_register_holds_is_bounded() {
        let numbers = [
            ("g_vAlbedoContrastSaturationBrightness1", [3.0; 4]),
            ("g_vAlbedoTexcoordScale1", [9.0; 4]),
            ("g_flAlbedoTexcoordRotation1", [450.0; 4]),
            ("g_vDetailTexCoordScale1", [9.0; 4]),
        ];
        let [loose, placed] = [false, true].map(|on| paint(on, &numbers).values(&[], 0.0));
        assert_eq!((&loose[12..15], loose[59], placed[59]), (&[3.0; 3][..], 8.0, 9.0));
        assert!((placed[32] + 9.0).abs() < 1e-3, "a turn of 450 degrees is one of 90: {}", placed[32]);
    }

    #[test]
    fn details_are_scaled_about_the_corner_unless_the_textures_are_placed() {
        let numbers = [("g_vDetailTexCoordScale1", [4.0, 2.0, 0.0, 0.0]), ("g_flDetailBlendFactor1", [3.0; 4]), ("g_vDetailColorTint1", [0.0, 0.5, 1.0, 0.0])];
        let v = paint(false, &numbers).values(&[], 0.0);
        assert_eq!((v[55], v[56], v[58]), (1.0, 0.0, 1.0));
        assert!((v[57] - 0.214).abs() < 1e-3, "{}", v[57]);
        assert_eq!(v[59..], [4.0, 0.0, 0.0, 0.0, 2.0, 0.0]);
        assert_eq!(paint(true, &numbers).values(&[], 0.0)[59..], [4.0, 0.0, -1.5, 0.0, 2.0, -0.5]);
    }

    #[test]
    fn outlines_and_shaking_come_from_the_features() {
        let read = |on: &[(&str, i64)]| Paint::read("m", &crate::testutil::material("pbr.vfx", on, &[]), |_| None).unwrap().1;
        let npr = ("F_USE_NPR_LIGHTING", 1);
        let of = |more: &[(&str, i64)]| read(&[&[npr], more].concat()).outline.map(|o| (o.solid, o.width));
        assert_eq!(
            [of(&[]), of(&[("F_SOLID_COLOR_OUTLINE", 1)]), of(&[("F_OVERRIDE_NPR_OUTLINE", 1)])],
            [Some((false, 0.1)), Some((true, 0.1)), Some((false, 0.2))]
        );
        for off in ["F_DISABLE_NPR_OUTLINE", "F_TRANSLUCENT", "F_UNLIT", "F_CLOAK", "F_GLASS"] {
            assert_eq!(of(&[(off, 1)]), None, "{off}");
        }
        assert!(read(&[]).outline.is_none() && read(&[]).jitter.is_none());
        let j = [1, 2].map(|mode| read(&[("F_JITTER_VERTICES", mode)]).jitter.unwrap());
        assert_eq!((j[0].in_world, j[1].in_world), (true, false));
        assert_eq!((j[0].waves[0].often, j[0].waves[0].speed, j[0].waves[1].far), ([0.02, 0.04, 0.08], 10.0, [[0.0; 3]; 3]));
    }

    #[test]
    fn textures_say_which_lie_by_the_second_set() {
        let names = ["Translucency", "AltTranslucency", "SelfIllum", "NprOutlineMask", "Detail", "JitterMask", "AmbientOcclusion"];
        let switches: Vec<String> = names.iter().map(|n| format!("g_bUseSecondaryUvFor{n}1")).collect();
        let slots = ["g_tColor", "g_tAltTranslucency", "g_tTintMask", "g_tSelfIllumMask", "g_tNprOutlineMask", "g_tDetail", "g_tMasks1", "g_tJitterMask"];
        let read = |shader: &str, on: &[&str]| {
            let ints: Vec<(&str, i64)> = on.iter().copied().chain(switches.iter().map(String::as_str)).map(|n| (n, 1)).collect();
            let surface = Paint::read("m", &crate::testutil::material(shader, &ints, &slots.map(|s| (s, "t.vtex"))), |_| Some(0)).unwrap().1;
            assert!(!surface.left_out.iter().any(|l| l.contains("texture coordinates")));
            surface.second_uv.map(u8::from)
        };
        let all = ["F_ADVANCED_TRANSLUCENCY", "F_ALPHA_TEST", "F_SELF_ILLUM", "F_USE_NPR_LIGHTING", "F_DETAIL", "F_JITTER_VERTICES"];
        let with = [&["F_SECONDARY_UV"], &all[..]].concat();
        assert_eq!(read("pbr.vfx", &with), [1, 1, 0, 1, 1, 1, 0, 1]);
        assert_eq!([read("pbr.vfx", &all), read("cables.vfx", &with)], [[0; 8]; 2], "the switches count with the feature only");
        assert_eq!(read("pbr.vfx", &["F_SECONDARY_UV", "F_ALPHA_TEST"]), [0; 8], "and each where its texture is used");
    }

    #[test]
    fn the_shader_says_what_is_seen_through() {
        let clear = |shader: &str, on: &[&str]| is_translucent(&crate::testutil::material(shader, &on.iter().map(|n| (*n, 1)).collect::<Vec<_>>(), &[]));
        for on in ["F_TRANSLUCENT", "F_CLOAK", "F_GLASS"] {
            assert_eq!(
                (clear("pbr.vfx", &[on]), clear("zipline.vfx", &[on]), clear("generic.vfx", &[on])),
                (true, on == "F_TRANSLUCENT", on == "F_TRANSLUCENT"),
                "{on}"
            );
        }
        assert!(!clear("pbr.vfx", &["F_ADDITIVE_BLEND", "F_ALPHA_TEST"]) && !clear("environment_texture_set.vfx", &["F_TRANSLUCENT"]));
        assert!(["refract.vfx", "cosmic_veil.vfx", "spritecard.vfx"].iter().all(|s| clear(s, &[])) && !is_translucent(b"torn"));
    }

    #[test]
    fn the_rules_of_the_shader_come_first() {
        let read = |on: &[&str]| {
            let bytes = crate::testutil::material("pbr.vfx", &on.iter().map(|n| (*n, 1)).collect::<Vec<_>>(), &[]);
            Paint::read("m", &bytes, |_| None).unwrap().1
        };
        assert!(read(&["F_SELF_ILLUM"]).glows);
        let ball = read(&["F_SELF_ILLUM", "F_UNLIT"]);
        assert!(!ball.glows && !ball.lit);
        let alone = read(&["F_ADDITIVE_BLEND", "F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING"]);
        assert!(alone.alpha == Alpha::None && !alone.additive && !alone.depth_first);
        let both = read(&["F_ADDITIVE_BLEND", "F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING", "F_TRANSLUCENT"]);
        assert!(both.alpha == Alpha::Blend && both.additive && both.depth_first);
        // What is seen through still hides what comes after it, unless told otherwise.
        assert!(!both.keeps_depth && read(&["F_TRANSLUCENT", "F_DISABLE_DEPTH_WRITE"]).keeps_depth);
    }
}
