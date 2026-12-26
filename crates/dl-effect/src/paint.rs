//! The materials of models and cables: what never changes is for the page, the numbers are worked out for each particle.

use s2_material::expr::{attribute_hash, evaluate, matrix_color_tint3, param_of, Context, ParamValue, Slot, Want};
use s2_material::{Kind, Material, Value};

use crate::info::{Alpha, Surface};

/// Floats of one [`Paint::values`]: the tint's three rows, contrast, saturation and brightness, the strength of the
/// particle's colour, the glow's tint, scale and share of the colour under it, its tint, range and exponent towards the
/// middle, where the alpha is cut, the opacity, the gain, the power by the angle, and two rows for each [`Flow`].
pub(crate) const VALUES: usize = 55;

/// A number of the shader: its name, what it is when the material has none, and the bounds the engine keeps it in.
pub(crate) type Number = (&'static str, [f32; 4], [f32; 2]);
pub(crate) const FREE: [f32; 2] = [f32::NEG_INFINITY, f32::INFINITY];
const fn all(v: f32) -> [f32; 4] {
    [v; 4]
}

const TINT: Number = ("g_vColorTint1", all(1.0), FREE);
const LEVELS: Number = ("g_vAlbedoContrastSaturationBrightness1", all(1.0), [0.0, 2.0]);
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
const SCALE: [f32; 2] = [0.0, 8.0];
const TURN: [f32; 2] = [0.0, 360.0];
const OFFSET: [f32; 2] = [-1.0, 1.0];
const FLOWS: [Flow; 4] = [
    [
        ("g_vAlbedoScrollSpeed1", all(0.0), SPEED),
        ("g_flAlbedoScrollQuantize1", all(0.0), FREE),
        ("g_vAlbedoTexcoordScale1", all(1.0), SCALE),
        ("g_flAlbedoTexcoordRotation1", all(0.0), TURN),
        ("g_vAlbedoTexcoordOffset1", all(0.0), OFFSET),
    ],
    [
        ("g_vTranslucentScrollSpeed0_1", all(0.0), SPEED),
        ("g_flTranslucentScrollQuantize0_1", all(0.0), FREE),
        ("g_vTranslucentTexcoordScale0_1", all(1.0), SCALE),
        ("g_flTranslucentTexcoordRotation0_1", all(0.0), TURN),
        ("g_vTranslucentTexcoordOffset0_1", all(0.0), OFFSET),
    ],
    [
        ("g_vTranslucentScrollSpeed1_1", all(0.0), SPEED),
        ("g_flTranslucentScrollQuantize1_1", all(0.0), FREE),
        ("g_vTranslucentTexcoordScale1_1", all(1.0), SCALE),
        ("g_flTranslucentTexcoordRotation1_1", all(0.0), TURN),
        ("g_vTranslucentTexcoordOffset1_1", all(0.0), OFFSET),
    ],
    [
        ("g_vSelfIllumScrollSpeed1", all(0.0), SPEED),
        ("g_flSelfIllumScrollQuantize1", all(0.0), FREE),
        ("g_vSelfIllumTexcoordScale1", all(1.0), SCALE),
        ("g_flSelfIllumTexcoordRotation1", all(0.0), TURN),
        ("g_vSelfIllumTexcoordOffset1", all(0.0), OFFSET),
    ],
];

/// Whether a material that takes no light glows when it asks to. Measured: one such ball (`archer_guided_arrow_explosion_sphere`)
/// matches four frames of the game only without its glow. Not known: why, and whether it holds for others, as the shader itself
/// mixes the glow in.
const UNLIT_GLOWS: bool = false;

/// What the page does not do for a feature that is on.
const LEFT_OUT: [(&str, &str); 10] = [
    ("F_JITTER_VERTICES", "its surface does not shake"),
    ("F_GLASS", "it does not bend what is behind it"),
    ("F_CLOAK", "it does not bend what is behind it"),
    ("F_DETAIL", "its texture of details is not drawn"),
    ("F_SHEEN", "its sheen is not drawn"),
    ("F_FRESNEL_GLOW", "the glow at its edges is not drawn"),
    ("F_SOLID_COLOR_OUTLINE", "its outline is not drawn"),
    ("F_OVERRIDE_NPR_OUTLINE", "its outline is not drawn"),
    ("F_SECONDARY_UV", "it lies as its first set of texture coordinates says"),
    ("F_USE_STATUS_EFFECTS_PROXY", "it does not change into its other colour"),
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
        self.attributes.iter().find(|(h, _)| *h == hash).map(|(_, v)| Slot::Value(*v))
    }

    fn param(&self, hash: u32) -> Option<ParamValue<'_>> {
        self.params.iter().find(|p| p.hash == hash).map(|p| ParamValue { constant: p.constant.clone(), expression: p.code.as_deref() })
    }

    fn time(&self) -> f32 {
        self.time
    }
}

pub(crate) use s2_material::expr::attribute_hash as named;

/// Whether the game counts a material as seen through: an attribute of its shader, not of what the page draws.
pub(crate) fn is_translucent(bytes: &[u8]) -> bool {
    let Ok(m) = Material::parse(bytes) else { return false };
    let on = |n: &&str| matches!(m.get(Kind::Int, n), Some(Value::Int(v)) if v > 0);
    match m.shader().to_ascii_lowercase().as_str() {
        "pbr.vfx" => ["F_TRANSLUCENT", "F_CLOAK", "F_GLASS"].iter().any(on),
        "zipline.vfx" => on(&"F_TRANSLUCENT"),
        "generic.vfx" | "refract.vfx" | "cosmic_veil.vfx" | "spritecard.vfx" => true,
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
    /// It asks for a glow that [`UNLIT_GLOWS`] leaves out.
    withheld: bool,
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
        Paint { params: hashes.into_iter().filter_map(param).collect(), tint_mode: 0, placed: false, cable: false, withheld: false, fixed: None }
    }

    #[cfg(test)]
    pub fn empty() -> Paint {
        Paint { params: Vec::new(), tint_mode: 0, placed: false, cable: false, withheld: false, fixed: None }
    }

    /// With what the page needs to know, its textures numbered by `texture`; or why it is not drawn.
    pub fn read(name: &str, bytes: &[u8], mut texture: impl FnMut(&str) -> Option<usize>) -> Result<(Paint, Surface), String> {
        let m = Material::parse(bytes).map_err(|e| e.to_string())?;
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
        paint.withheld = !cable && on("F_SELF_ILLUM") && on("F_UNLIT") && !UNLIT_GLOWS;
        let glows = on("F_SELF_ILLUM") && !paint.withheld || cable;
        let two = on("F_ADVANCED_TRANSLUCENCY") && alpha != Alpha::None;
        let mut slot = |used: bool, name: &str| used.then(|| paint.texture(name)).flatten().and_then(|t| texture(&t));
        let [colour, other, mask, glow] = [
            (true, "g_tColor"),
            (two, "g_tAltTranslucency"),
            (!cable, if npr { "g_tTintMaskRimLightMask" } else { "g_tTintMask" }),
            (glows && !cable, "g_tSelfIllumMask"),
        ]
        .map(|(used, name)| slot(used, name));
        let surface = Surface {
            name: name.to_owned(),
            textures: [colour, other, mask, glow],
            mean: [0.0; 3],
            alpha,
            additive: on("F_ADDITIVE_BLEND"),
            both_sides: on("F_RENDER_BACKFACES"),
            // Sprites are seen inside a dome that asks for no such thing.
            keeps_depth: alpha == Alpha::Blend && !on("F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING"),
            depth_first: alpha == Alpha::Blend && on("F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING"),
            lit: !on("F_UNLIT"),
            glows,
            two_alphas: two.then(|| int("g_nTranslucencyBlendMode1").unwrap_or(0)),
            masks_tint: int("g_bMaskColorTint1") != Some(0),
            masks_particle: int("g_bMaskVertexColorTint1") != Some(0),
            particle_first: int("g_bApplyTintToVertexColors1").is_some_and(|v| v != 0),
            painted: on("F_VERTEX_COLOR") || on("F_PAINT_VERTEX_COLORS"),
            levels: false,
            left_out: LEFT_OUT.iter().filter(|(f, _)| on(f)).map(|(_, why)| (*why).into()).collect(),
        };
        let levels = paint.param(LEVELS.0).is_some_and(|p| p.code.is_some() || paint.number(LEVELS, &[], 0.0)[..3] != [1.0; 3]);
        if paint.is_still() {
            paint.fixed = Some(paint.work_out(&[], 0.0));
        }
        Ok((paint, Surface { levels, ..surface }))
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

    /// Whether a glow is left out that could be seen, when a renderer sets the attributes `given`.
    pub fn misses_glow(&self, given: &[u32]) -> bool {
        let shows = |v: [f32; 4], time: f32| {
            let set: Vec<_> = given.iter().map(|h| (*h, v)).collect();
            let get = |n: Number| self.number(n, &set, time);
            let plain = get(GLOW_TINT)[..3] == [1.0; 3] && get(GLOW_SHARE)[0] == 1.0;
            get(EDGE_TINT)[..3] != [1.0; 3] || get(GLOW)[0] > 0.0 && !plain
        };
        let tried = [[0.0; 4], [1.0; 4], [0.25, 0.5, 0.75, 0.5]];
        self.withheld && tried.iter().any(|v| [0.0, 0.7].iter().any(|t| shows(*v, *t)))
    }

    /// Whether nothing changes its numbers.
    fn is_still(&self) -> bool {
        let numbers = [TINT, LEVELS, PARTICLE, GLOW_TINT, GLOW, GLOW_SHARE, EDGE_TINT, EDGE_RANGE, EDGE_POWER, CUT, OPACITY, GAIN, ANGLE, CABLE_GLOW];
        let all = || numbers.iter().chain(FLOWS.iter().flatten());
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
        let (s, c) = turn[0].to_radians().sin_cos();
        let row = |k: f32, a: f32, b: f32, shift: f32| [k * a, k * b, k * (a * u + b * v) + shift + 0.5 - 0.5 * k * (a + b)];
        let ([a, b, x], [d, e, y]) = (row(scale[0], c, -s, offset[0]), row(scale[1], s, c, offset[1]));
        [a, b, x, d, e, y]
    }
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
        Paint { params, tint_mode: 0, placed, cable: false, withheld: false, fixed: None }
    }

    #[test]
    fn a_material_without_numbers_changes_nothing() {
        let p = paint(false, &[]);
        let v = p.values(&[], 3.0);
        assert!(p.is_still());
        assert_eq!((v[15], v[19], v[28], v[29]), (1.0, 0.0, 1.0, 1.0));
        assert_eq!(v[31..37], [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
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

    #[test]
    fn the_shader_says_what_is_seen_through() {
        let clear = |shader: &str, on: &[&str]| is_translucent(&crate::testutil::material(shader, &on.iter().map(|n| (*n, 1)).collect::<Vec<_>>(), &[]));
        for on in ["F_TRANSLUCENT", "F_CLOAK", "F_GLASS"] {
            assert_eq!((clear("pbr.vfx", &[on]), clear("zipline.vfx", &[on])), (true, on == "F_TRANSLUCENT"), "{on}");
        }
        assert!(!clear("pbr.vfx", &["F_ADDITIVE_BLEND", "F_ALPHA_TEST"]) && !clear("environment_texture_set.vfx", &["F_TRANSLUCENT"]));
        assert!(["generic.vfx", "refract.vfx", "cosmic_veil.vfx", "spritecard.vfx"].iter().all(|s| clear(s, &[])) && !is_translucent(b"torn"));
    }

    #[test]
    fn a_glow_that_is_left_out_is_known() {
        let read = |on: &[&str]| {
            let bytes = crate::testutil::material("pbr.vfx", &on.iter().map(|n| (*n, 1)).collect::<Vec<_>>(), &[]);
            let (p, s) = Paint::read("m", &bytes, |_| None).unwrap();
            (s.glows, p.withheld)
        };
        assert_eq!(
            [read(&["F_SELF_ILLUM"]), read(&["F_UNLIT"]), read(&["F_SELF_ILLUM", "F_UNLIT"])],
            [(true, false), (false, false), (UNLIT_GLOWS, !UNLIT_GLOWS)]
        );
        let misses = |numbers: &[(&str, [f32; 4])]| Paint { withheld: true, ..paint(false, numbers) }.misses_glow(&[]);
        let (scale, tint) = (("g_flSelfIllumScale1", [1.0; 4]), ("g_vSelfIllumTint1", [0.5; 4]));
        assert!(misses(&[scale, tint]) && misses(&[("g_vSelfIllumFresnelMaskTint1", [0.5; 4])]));
        assert!(!misses(&[scale]) && !misses(&[tint]) && !paint(false, &[scale, tint]).misses_glow(&[]), "a white glow in the colour below changes nothing");
    }
}
