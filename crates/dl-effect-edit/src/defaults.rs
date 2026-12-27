//! What the game uses for settings of drawing parts that no file stores and the schema does not tell: the numbers its
//! constructors write, read from particles.dll of game build 6916.

use s2_particle::schema::{schema, Type};

use crate::field::{Choice, Field, FloatIn, VecIn};

enum Own {
    On(bool),
    Whole(i64),
    Number(f64),
    /// The colour white.
    White,
    Empty,
}
use Own::{Empty, Number, On, White, Whole};

/// By the class that declares the setting. Choices are by number.
const OWN: [(&str, &[(&str, Own)]); 3] = [
    // `1802C6520`
    ("CParticleFunctionRenderer", &[("m_bCannotBeRefracted", On(true))]),
    // `1802C6520`
    (
        "CBaseRendererSource2",
        &[
            ("m_flRadiusScale", Number(1.0)),
            ("m_flAlphaScale", Number(1.0)),
            ("m_flRollScale", Number(1.0)),
            ("m_nAlpha2Field", Whole(16)),
            ("m_vecColorScale", White),
            ("m_nColorBlendType", Whole(0)),
            ("m_nShaderType", Whole(0)),
            ("m_strShaderOverride", Empty),
            ("m_flCenterXOffset", Number(0.0)),
            ("m_flCenterYOffset", Number(0.0)),
            ("m_flBumpStrength", Number(1.0)),
            ("m_nCropTextureOverride", Whole(-1)),
            ("m_vecTexturesInput", Empty),
            ("m_flAnimationRate", Number(0.1)),
            ("m_nAnimationType", Whole(0)),
            ("m_bAnimateInFPS", On(false)),
            ("m_flMotionVectorScaleU", Number(1.0)),
            ("m_flMotionVectorScaleV", Number(1.0)),
            ("m_flSelfIllumAmount", Number(0.0)),
            ("m_flDiffuseAmount", Number(1.0)),
            ("m_flDiffuseClamp", Number(-1.0)),
            ("m_nLightingControlPoint", Whole(-1)),
            ("m_nOutputBlendMode", Whole(0)),
            ("m_bGammaCorrectVertexColors", On(true)),
            ("m_bSaturateColorPreAlphaBlend", On(true)),
            ("m_flAddSelfAmount", Number(0.0)),
            ("m_flDesaturation", Number(0.0)),
            ("m_flOverbrightFactor", Number(1.0)),
            ("m_nHSVShiftControlPoint", Whole(-1)),
            ("m_nFogType", Whole(0)),
            ("m_flFogAmount", Number(1.0)),
            ("m_bTintByFOW", On(false)),
            ("m_bTintByGlobalLight", On(false)),
            ("m_nPerParticleAlphaReference", Whole(0)),
            ("m_nPerParticleAlphaRefWindow", Whole(0)),
            ("m_nAlphaReferenceType", Whole(0)),
            ("m_flAlphaReferenceSoftness", Number(0.0)),
            ("m_flSourceAlphaValueToMapToZero", Number(0.0)),
            ("m_flSourceAlphaValueToMapToOne", Number(1.0)),
            ("m_bRefract", On(false)),
            ("m_bRefractSolid", On(false)),
            ("m_bRefract2Passes", On(false)),
            ("m_flRefractAmount", Number(1.0)),
            ("m_nRefractBlurRadius", Whole(0)),
            ("m_nRefractBlurType", Whole(0)),
            ("m_bOnlyRenderInEffectsBloomPass", On(false)),
            ("m_bOnlyRenderInEffectsWaterPass", On(false)),
            ("m_bUseMixedResolutionRendering", On(false)),
            ("m_bOnlyRenderInEffecsGameOverlay", On(false)),
            ("m_stencilTestID", Empty),
            ("m_bStencilTestExclude", On(false)),
            ("m_stencilWriteID", Empty),
            ("m_bWriteStencilOnDepthPass", On(true)),
            ("m_bWriteStencilOnDepthFail", On(false)),
            ("m_bReverseZBuffering", On(false)),
            ("m_bDisableZBuffering", On(false)),
            ("m_nFeatheringMode", Whole(0)),
            ("m_flFeatheringMinDist", Number(0.0)),
            ("m_flFeatheringMaxDist", Number(15.0)),
            ("m_flFeatheringFilter", Number(0.0)),
            ("m_flFeatheringDepthMapFilter", Number(0.0)),
            ("m_flDepthBias", Number(0.0)),
            ("m_nSortMethod", Whole(0)),
            ("m_bBlendFramesSeq0", On(true)),
            ("m_bMaxLuminanceBlendingSequence0", On(false)),
        ],
    ),
    // Of `C_OP_RenderTrails`, the only class made of it.
    (
        "CBaseTrailRenderer",
        &[
            ("m_nOrientationType", Whole(0)),
            ("m_nOrientationControlPoint", Whole(-1)),
            ("m_flMinSize", Number(0.0)),
            ("m_flMaxSize", Number(2000.0)),
            ("m_flStartFadeSize", Number(1000.0)),
            ("m_flEndFadeSize", Number(2000.0)),
            ("m_bClampV", On(false)),
            ("m_flSubPixelAAScale", Number(1.0)),
        ],
    ),
];

/// What the game uses for a setting of `owner` that is not stored; `None` when it was not looked up.
pub(crate) fn own(owner: &str, field: &str, ty: Type) -> Option<Field> {
    let (_, all) = OWN.iter().find(|(c, _)| *c == owner)?;
    let (_, own) = all.iter().find(|(f, _)| *f == field)?;
    Some(match (own, ty) {
        (On(on), Type::Bool) => Field::Bool { on: *on },
        (Whole(value), Type::Int32 | Type::AttributeIndex) => Field::Int { value: *value },
        (Whole(n), Type::Enum(name)) => {
            let known = schema().enum_named(name).into_iter().flat_map(|e| e.values).find(|(_, v)| v == n);
            Field::Choice { choice: known.map_or(Choice::Number(*n), |(name, _)| Choice::Name((*name).to_owned())) }
        }
        (Number(value), Type::Float32) => Field::Float { value: *value },
        (Number(value), Type::FloatInput(_)) => Field::FloatInput(FloatIn::literal(*value)),
        (White, Type::VecInput(_)) => Field::VecInput { input: VecIn::Color { color: vec![255; 3] } },
        (Empty, Type::Vec(_)) => Field::List { items: Vec::new() },
        (Empty, Type::String | Type::FixedString(_)) => Field::Text { text: String::new() },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_one_of_its_class_and_no_other_source_knows_it() {
        for (class, all) in &OWN {
            for (field, _) in *all {
                let (owner, f) = schema().field(class, field).unwrap();
                assert_eq!(owner.name, *class, "{field}");
                assert!(own(class, field, f.ty).is_some(), "{class}.{field}");
                assert!(s2_particle::typed::default_node(owner, f).is_none(), "{class}.{field} is told by the schema now");
            }
        }
    }
}
