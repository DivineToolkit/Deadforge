//! Materials as the engine sets them up: without the features that the rules of their shader turn off.

use s2_material::{Kind, Material, Result, Value};

/// A rule between features, as `materialsystem2` applies it (`A5E80`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Rule {
    /// The first so many that are set stay, each later one is turned off.
    Allow(usize, &'static [&'static str]),
    /// The first is turned off unless at least so many of the others are set.
    Requires(usize, &'static [&'static str]),
}

use Rule::{Allow, Requires};

/// Those of `pbr.vfx`, in the order of its features file. The game's shaders are not at hand where a material is read.
pub const PBR: [Rule; 26] = [
    Allow(1, &["F_TRANSLUCENT", "F_ALPHA_TEST"]),
    Requires(1, &["F_ADDITIVE_BLEND", "F_TRANSLUCENT"]),
    Requires(1, &["F_ADVANCED_TRANSLUCENCY", "F_TRANSLUCENT", "F_ALPHA_TEST"]),
    Allow(1, &["F_VERTEX_COLOR", "F_PAINT_VERTEX_COLORS"]),
    Requires(1, &["F_WRITE_DEPTH_BEFORE_ALPHA_BLENDING", "F_TRANSLUCENT"]),
    Requires(1, &["F_NO_SPECULAR_AT_FULL_ROUGHNESS", "F_USE_NPR_LIGHTING"]),
    Requires(1, &["F_OVERRIDE_NPR_OUTLINE", "F_USE_NPR_LIGHTING"]),
    Requires(1, &["F_DISABLE_NPR_OUTLINE", "F_USE_NPR_LIGHTING"]),
    Allow(1, &["F_DISABLE_NPR_OUTLINE", "F_OVERRIDE_NPR_OUTLINE"]),
    Requires(1, &["F_SOLID_COLOR_OUTLINE", "F_USE_NPR_LIGHTING"]),
    Allow(1, &["F_SOLID_COLOR_OUTLINE", "F_OVERRIDE_NPR_OUTLINE"]),
    Requires(1, &["F_USE_STATUS_EFFECTS_PROXY", "F_USE_NPR_LIGHTING", "F_UNLIT", "F_SELF_ILLUM"]),
    Allow(1, &["F_OVERRIDE_BLOOM_AMOUNT", "F_TRANSLUCENT"]),
    Allow(1, &["F_SHEEN", "F_GLASS", "F_CLOAK", "F_PAINT_VERTEX_COLORS"]),
    Allow(1, &["F_SHEEN", "F_GLASS", "F_CLOAK", "F_TRANSLUCENT"]),
    Allow(1, &["F_SHEEN", "F_GLASS", "F_CLOAK", "F_ADVANCED_TRANSLUCENCY"]),
    Allow(1, &["F_SHEEN", "F_GLASS", "F_CLOAK", "F_DETAIL"]),
    Allow(1, &["F_SHEEN", "F_GLASS", "F_CLOAK", "F_UNLIT"]),
    Allow(1, &["F_PAINT_VERTEX_COLORS", "F_DETAIL"]),
    Requires(1, &["F_USE_FRONT_FACE_NORMALS_FOR_BACK_FACES", "F_ALPHA_TEST"]),
    Requires(1, &["F_USE_FRONT_FACE_NORMALS_FOR_BACK_FACES", "F_RENDER_BACKFACES"]),
    Allow(1, &["F_CLOAK", "F_USE_STATUS_EFFECTS_PROXY"]),
    Allow(1, &["F_UNLIT", "F_DETAIL"]),
    Allow(1, &["F_UNLIT", "F_PAINT_VERTEX_COLORS"]),
    Allow(1, &["F_UNLIT", "F_USE_NPR_LIGHTING"]),
    Allow(1, &["F_UNLIT", "F_SELF_ILLUM"]),
];

/// The engine's own limit.
const ROUNDS: usize = 100;

/// Reads a material to draw it. To change a file, read it as it is.
pub fn read(bytes: &[u8]) -> Result<Material<'_>> {
    let mut m = Material::parse(bytes)?;
    settle(&mut m)?;
    Ok(m)
}

/// Turns off what the rules of its shader do not allow, and says what (`14AB0`, before anything reads a feature).
pub fn settle(m: &mut Material<'_>) -> Result<Vec<&'static str>> {
    let mut off = Vec::new();
    if !m.shader().eq_ignore_ascii_case("pbr.vfx") {
        return Ok(off);
    }
    for _ in 0..ROUNDS {
        let before = off.len();
        for rule in PBR {
            let is_set = |f: &&&'static str| !off.contains(*f) && matches!(m.get(Kind::Int, f), Some(Value::Int(v)) if v > 0);
            let gone: Vec<&'static str> = match rule {
                Allow(n, features) => features.iter().filter(is_set).skip(n).copied().collect(),
                Requires(n, [first, others @ ..]) if is_set(&first) && others.iter().filter(is_set).count() < n => vec![first],
                Requires(..) => Vec::new(),
            };
            off.extend(gone);
        }
        if off.len() == before {
            break;
        }
    }
    for f in &off {
        m.set(Kind::Int, f, Value::Int(0))?;
    }
    Ok(off)
}
