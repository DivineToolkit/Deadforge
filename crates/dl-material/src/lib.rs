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
use Why::{With, Without};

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

/// Why a feature is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// This one is on.
    With(&'static str),
    /// None of these is on.
    Without(&'static [&'static str]),
}

impl std::fmt::Display for Why {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            With(one) => write!(f, "the shader does not allow it with {one}"),
            Without(all) => write!(f, "the shader allows it only with {}", all.join(" or ")),
        }
    }
}

/// The engine's own limit.
const ROUNDS: usize = 100;

/// Reads a material to draw it. To change a file, read it as it is.
pub fn read(bytes: &[u8]) -> Result<Material<'_>> {
    let mut m = Material::parse(bytes)?;
    settle(&mut m)?;
    Ok(m)
}

/// Turns off what the rules of its shader do not allow, and says what (`14AB0`, before anything reads a feature). Only the
/// rules of `pbr.vfx` are known here: a material of another shader stays as it is, and none of the game's breaks a rule.
pub fn settle(m: &mut Material<'_>) -> Result<Vec<(&'static str, Why)>> {
    let mut off: Vec<(&'static str, Why)> = Vec::new();
    if !m.shader().eq_ignore_ascii_case("pbr.vfx") {
        return Ok(off);
    }
    for _ in 0..ROUNDS {
        let before = off.len();
        for rule in PBR {
            let is_set = |f: &&&'static str| !off.iter().any(|(o, _)| o == *f) && matches!(m.get(Kind::Int, f), Some(Value::Int(v)) if v > 0);
            let gone: Vec<(&'static str, Why)> = match rule {
                Allow(n, features) => {
                    let on: Vec<&'static str> = features.iter().filter(is_set).copied().collect();
                    on.iter().skip(n).map(|f| (*f, With(on[0]))).collect()
                }
                Requires(n, [first, others @ ..]) if is_set(&first) && others.iter().filter(is_set).count() < n => vec![(*first, Without(others))],
                Requires(..) => Vec::new(),
            };
            off.extend(gone);
        }
        if off.len() == before {
            break;
        }
    }
    for (f, _) in &off {
        m.set(Kind::Int, f, Value::Int(0))?;
    }
    Ok(off)
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Value as Kv3, Version};
    use s2_resource::{FourCC, ResourceBuf};

    /// What is turned off of a material with these features.
    fn off(shader: &str, on: &[&str]) -> Vec<(&'static str, Why)> {
        let obj = |all: Vec<(&str, Kv3)>| Kv3::Object(all.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
        let ints = on.iter().map(|f| obj(vec![("m_name", Kv3::String((*f).into())), ("m_nValue", Kv3::Int(1))])).collect();
        let mut all = vec![("m_materialName", Kv3::String("a.vmat".into())), ("m_shaderName", Kv3::String(shader.into())), ("m_intParams", Kv3::Array(ints))];
        let params = ["m_floatParams", "m_vectorParams", "m_textureParams", "m_dynamicParams", "m_dynamicTextureParams", "m_intAttributes"];
        let attributes = ["m_floatAttributes", "m_vectorAttributes", "m_textureAttributes", "m_stringAttributes", "m_renderAttributesUsed"];
        all.extend(params.into_iter().chain(attributes).map(|n| (n, Kv3::Array(Vec::new()))));
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        let mut buf = ResourceBuf::new(1);
        buf.push(FourCC::DATA, Document::new(header, Node::from_value(&obj(all), Version::V5).unwrap()).encode().unwrap()).unwrap();
        let bytes = buf.encode();
        let mut m = Material::parse(&bytes).unwrap();
        let off = settle(&mut m).unwrap();
        let read = read(&bytes).unwrap();
        for f in on {
            let left = i32::from(!off.iter().any(|(o, _)| o == f));
            assert_eq!([&m, &read].map(|m| m.get(Kind::Int, f)), [Some(Value::Int(left)), Some(Value::Int(left))], "{f}");
        }
        off
    }

    #[test]
    fn what_the_rules_forbid_is_turned_off() {
        assert_eq!(off("pbr.vfx", &["F_SELF_ILLUM", "F_UNLIT"]), [("F_SELF_ILLUM", With("F_UNLIT"))]);
        assert_eq!(off("pbr.vfx", &["F_ADDITIVE_BLEND"]), [("F_ADDITIVE_BLEND", Without(&["F_TRANSLUCENT"]))]);
        assert_eq!(off("pbr.vfx", &["F_ADDITIVE_BLEND", "F_TRANSLUCENT", "F_SELF_ILLUM"]), []);
        // An earlier rule sees on the next round what a later one took.
        let chain = off("pbr.vfx", &["F_USE_FRONT_FACE_NORMALS_FOR_BACK_FACES", "F_ALPHA_TEST", "F_UNLIT", "F_USE_NPR_LIGHTING", "F_DISABLE_NPR_OUTLINE"]);
        assert_eq!(
            chain,
            [
                ("F_USE_FRONT_FACE_NORMALS_FOR_BACK_FACES", Without(&["F_RENDER_BACKFACES"])),
                ("F_USE_NPR_LIGHTING", With("F_UNLIT")),
                ("F_DISABLE_NPR_OUTLINE", Without(&["F_USE_NPR_LIGHTING"])),
            ]
        );
        assert_eq!(off("generic.vfx", &["F_SELF_ILLUM", "F_UNLIT"]), [], "only the rules of one shader are known");
    }
}
