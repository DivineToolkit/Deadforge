//! What the numbers of a function are measured in, by what the engine's code of its class does with them. A class or field
//! that is not here has no unit: its name alone proves nothing.

use s2_particle::typed::{ObjectRef, Value};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// A part of the particle's life.
    Life,
    /// A part of the time in which the function comes and goes again.
    Period,
    Seconds,
    Inches,
    /// Inches a second.
    Speed,
    /// Inches a second, each second.
    Pull,
    /// Times the radius of the particle.
    Radii,
    Degrees,
    DegreesPerSecond,
    Radians,
    RadiansPerSecond,
    /// A number each second, such as particles.
    PerSecond,
    /// Times what is there.
    Times,
    /// Degrees a second in the file; the engine turns a whole circle in radians (2π) times as fast.
    Spin,
}

use Unit::{Degrees, DegreesPerSecond, Inches, Life, PerSecond, Pull, Radians, RadiansPerSecond, Radii, Seconds, Speed, Spin, Times};

const LIFETIME: i64 = 1;
const ROLL_SPEED: i64 = 5;
/// Position, the position before and the radius.
const LENGTHS: [i64; 3] = [0, 2, 3];
/// Roll, yaw and pitch.
const ANGLES: [i64; 3] = [4, 12, 20];

fn number(o: &ObjectRef<'_>, field: &str) -> Option<f64> {
    match o.effective(field).ok()?.value()? {
        Value::Int(v) => Some(*v as f64),
        Value::Enum(e) => Some(e.value as f64),
        Value::Float(v) => Some(*v),
        _ => None,
    }
}

fn is(o: &ObjectRef<'_>, field: &str) -> bool {
    matches!(o.effective(field).ok().as_ref().and_then(|e| e.value()), Some(Value::Bool(true)))
}

/// What the attribute a function works on is stored in. `degrees`: the class takes degrees and turns them into radians.
fn attribute(o: &ObjectRef<'_>, field: &str, degrees: bool) -> Option<Unit> {
    Some(match number(o, field)? as i64 {
        LIFETIME => Seconds,
        ROLL_SPEED if degrees => DegreesPerSecond,
        ROLL_SPEED => RadiansPerSecond,
        a if LENGTHS.contains(&a) => Inches,
        a if ANGLES.contains(&a) && degrees => Degrees,
        a if ANGLES.contains(&a) => Radians,
        _ => return None,
    })
}

/// How fast a value of this unit grows.
fn rate(unit: Option<Unit>) -> Unit {
    match unit {
        Some(Inches) => Speed,
        Some(Degrees) => DegreesPerSecond,
        Some(Radians) => RadiansPerSecond,
        _ => PerSecond,
    }
}

/// The unit of what `m_nSetMethod` puts into the attribute.
fn set(o: &ObjectRef<'_>, unit: Option<Unit>) -> Option<Unit> {
    match number(o, "m_nSetMethod").map(|m| m as i64) {
        Some(1 | 4) => Some(Times),
        Some(3) => Some(rate(unit)),
        _ => unit,
    }
}

/// What `field` of the function `o`, or of a part of it, is measured in.
pub(crate) fn of(o: &ObjectRef<'_>, field: &str) -> Option<Unit> {
    let share = |yes: bool| Some(if yes { Life } else { Seconds });
    Some(match (o.class().name, field) {
        (_, "m_flOpStartFadeInTime" | "m_flOpEndFadeInTime" | "m_flOpStartFadeOutTime" | "m_flOpEndFadeOutTime") => {
            if number(o, "m_flOpFadeOscillatePeriod").is_some_and(|p| p > 0.0) {
                Unit::Period
            } else {
                Seconds
            }
        }
        (_, "m_flOpFadeOscillatePeriod" | "m_flOpTimeOffsetMin" | "m_flOpTimeOffsetMax") => Seconds,

        ("C_OP_ContinuousEmitter", "m_flEmitRate") => PerSecond,
        ("C_OP_ContinuousEmitter" | "C_OP_NoiseEmitter", "m_flEmissionDuration" | "m_flStartTime") => Seconds,
        ("C_OP_InstantaneousEmitter", "m_flStartTime") => Seconds,
        ("C_OP_NoiseEmitter", "m_flOutputMin" | "m_flOutputMax") => PerSecond,
        ("C_OP_NoiseEmitter" | "C_INIT_CreationNoise" | "C_INIT_InitialVelocityNoise", "m_flOffset") => Seconds,
        ("C_OP_NoiseEmitter" | "C_INIT_CreationNoise" | "C_INIT_InitialVelocityNoise", "m_vecOffsetLoc") => Inches,

        ("C_OP_AttractToControlPoint", "m_fMinimumDistance") => Inches,
        ("C_OP_BasicMovement", "m_Gravity") => Pull,
        ("C_OP_DampenToCP" | "C_OP_PositionLock", "m_flRange") | ("C_OP_PositionLock", "m_flJumpThreshold") => Inches,
        ("C_OP_MovementRotateParticleAroundAxis", "m_flRotRate") => DegreesPerSecond,

        (
            "C_INIT_CreateAlongPath" | "C_INIT_CreateSequentialPathV2" | "C_OP_MaintainSequentialPath" | "C_OP_LockToSavedSequentialPathV2",
            "m_fMaxDistance" | "m_vStartPointOffset" | "m_vMidPointOffset" | "m_vEndOffset",
        ) => Inches,
        ("C_INIT_CreateWithinBox", "m_vecMin" | "m_vecMax") => Inches,
        ("C_INIT_CreateWithinSphereTransform", "m_fRadiusMin" | "m_fRadiusMax") => Inches,
        (
            "C_INIT_CreateWithinSphereTransform" | "C_INIT_VelocityRandom",
            "m_fSpeedMin" | "m_fSpeedMax" | "m_LocalCoordinateSystemSpeedMin" | "m_LocalCoordinateSystemSpeedMax",
        ) => Speed,
        ("C_INIT_InitialVelocityNoise", "m_vecOutputMin" | "m_vecOutputMax") => Speed,
        ("C_INIT_PositionOffset", "m_OffsetMin" | "m_OffsetMax") => {
            if is(o, "m_bProportional") {
                Radii
            } else {
                Inches
            }
        }
        ("C_INIT_PositionWarp", "m_flWarpTime" | "m_flWarpStartTime") => Seconds,
        ("C_INIT_RingWave", "m_flInitialRadius" | "m_flThickness") => Inches,
        ("C_INIT_RingWave", "m_flInitialSpeedMin" | "m_flInitialSpeedMax") => Speed,
        ("C_INIT_RingWave", "m_flPitch" | "m_flYaw" | "m_flRoll") => Degrees,
        ("C_INIT_RemapTransformToVector", "m_flStartTime" | "m_flEndTime") => Seconds,
        ("C_INIT_RemapTransformToVector", "m_vInputMin" | "m_vInputMax") => Inches,
        ("C_INIT_DistanceToCPInit" | "C_OP_DistanceToTransform", "m_flInputMin" | "m_flInputMax" | "m_flMaxTraceLength") => Inches,

        (
            "C_INIT_RemapInitialDirectionToTransformToVector" | "C_INIT_RemapInitialTransformDirectionToRotation" | "C_OP_RemapDirectionToCPToVector",
            "m_flOffsetRot",
        )
        | ("C_INIT_Orient2DRelToCP" | "C_OP_Orient2DRelToCP", "m_flRotOffset")
        | ("C_INIT_RemapTransformOrientationToRotations" | "C_OP_RemapTransformOrientationToRotations", "m_vecRotation")
        | ("C_OP_SetControlPointOrientation", "m_vecRotation" | "m_vecRotationB") => Degrees,

        ("C_OP_ColorInterpolate", "m_flFadeStartTime" | "m_flFadeEndTime") => Life,
        ("C_OP_FadeAndKill", "m_flStartFadeInTime" | "m_flEndFadeInTime" | "m_flStartFadeOutTime" | "m_flEndFadeOutTime") => Life,
        ("C_OP_FadeInSimple", "m_flFadeInTime") | ("C_OP_FadeOutSimple", "m_flFadeOutTime") => Life,
        ("C_OP_FadeIn", "m_flFadeInTimeMin" | "m_flFadeInTimeMax") | ("C_OP_FadeOut", "m_flFadeOutTimeMin" | "m_flFadeOutTimeMax") => {
            return share(is(o, "m_bProportional"));
        }
        ("C_OP_InterpolateRadius" | "C_OP_LerpScalar" | "C_OP_RampScalarLinearSimple", "m_flStartTime" | "m_flEndTime") => Life,
        ("C_OP_PositionLock", "m_flStartTime_min" | "m_flStartTime_max" | "m_flEndTime_min" | "m_flEndTime_max") => Life,
        (
            "C_OP_OscillateScalar" | "C_OP_OscillateVector" | "C_OP_RampScalarLinear",
            "m_flStartTime_min" | "m_flStartTime_max" | "m_flEndTime_min" | "m_flEndTime_max",
        ) => return share(is(o, "m_bProportionalOp")),
        ("C_OP_EndCapTimedDecay", "m_flDecayTime") | ("C_OP_LerpEndCapScalar", "m_flLerpTime") | ("C_OP_StopAfterCPDuration", "m_flDuration") => Seconds,

        ("C_OP_Spin", "m_nSpinRateDegrees" | "m_nSpinRateMinDegrees") => Spin,
        ("C_OP_Spin", "m_fSpinRateStopTime") => Life,

        ("C_INIT_InitFloat" | "C_OP_SetFloat", "m_InputValue") => return set(o, attribute(o, "m_nOutputField", true)),
        ("C_INIT_InitVec" | "C_OP_SetVec", "m_InputValue") => return set(o, attribute(o, "m_nOutputField", false)),
        ("C_INIT_CreationNoise", "m_flOutputMin" | "m_flOutputMax") => {
            return attribute(o, "m_nFieldOutput", number(o, "m_nFieldOutput") != Some(ROLL_SPEED as f64))
        }
        ("C_OP_ClampScalar", "m_flOutputMin" | "m_flOutputMax") | ("C_OP_LerpScalar" | "C_OP_LerpEndCapScalar", "m_flOutput") => {
            return attribute(o, "m_nFieldOutput", false);
        }
        (
            "C_INIT_DistanceToCPInit" | "C_OP_DistanceToTransform" | "C_INIT_RemapParticleCountToScalar" | "C_OP_RemapSpeed",
            "m_flOutputMin" | "m_flOutputMax",
        )
        | ("C_INIT_RemapTransformToVector", "m_vOutputMin" | "m_vOutputMax") => return set(o, attribute(o, "m_nFieldOutput", false)),
        ("C_OP_RemapSpeed", "m_flInputMin" | "m_flInputMax") => {
            if is(o, "m_bIgnoreDelta") {
                Inches
            } else {
                Speed
            }
        }
        ("C_OP_VectorNoise", "m_vecOutputMin" | "m_vecOutputMax") => {
            let unit = attribute(o, "m_nFieldOutput", false);
            return if is(o, "m_bAdditive") { Some(rate(unit)) } else { unit };
        }
        ("C_OP_RampScalarLinear" | "C_OP_OscillateScalar" | "C_OP_OscillateVector", "m_RateMin" | "m_RateMax")
        | ("C_OP_RampScalarLinearSimple" | "C_OP_OscillateScalarSimple", "m_Rate") => rate(attribute(o, "m_nField", false)),

        ("C_OP_RenderSprites", "m_flCenterXOffset" | "m_flCenterYOffset") => Radii,
        ("C_OP_RenderSprites", "m_flDepthBias") => Inches,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{arr, burst, class, effect, int, num, s, yes, GLOW};
    use s2_kv3::Node;
    use s2_particle::{List, ParticleFile};

    fn units(name: &str, members: Vec<(&str, Node)>, fields: &[&str]) -> Vec<Option<Unit>> {
        let mut m = burst(1, GLOW);
        m.retain(|(k, _)| *k != "m_Operators");
        m.push(("m_Operators", arr(vec![class(name, members)])));
        let file = ParticleFile::read(&effect(m)).unwrap();
        let f = file.system().functions(List::Operators)[0].function().unwrap();
        let o = f.typed().unwrap();
        fields.iter().map(|f| of(&o, f)).collect()
    }

    // The toolkit's own code of each class divides the age by the lifetime, or does not.
    #[test]
    fn a_part_of_a_life_is_not_seconds() {
        let life = Some(Life);
        assert_eq!(units("C_OP_FadeOutSimple", vec![], &["m_flFadeOutTime"]), [life]);
        assert_eq!(units("C_OP_FadeInSimple", vec![], &["m_flFadeInTime"]), [life]);
        assert_eq!(units("C_OP_RampScalarLinearSimple", vec![], &["m_flStartTime", "m_flEndTime"]), [life; 2]);
        assert_eq!(units("C_OP_InterpolateRadius", vec![], &["m_flStartTime", "m_flEndTime"]), [life; 2]);
        assert_eq!(units("C_OP_ColorInterpolate", vec![], &["m_flFadeStartTime", "m_flFadeEndTime"]), [life; 2]);
        let four = ["m_flStartFadeInTime", "m_flEndFadeInTime", "m_flStartFadeOutTime", "m_flEndFadeOutTime"];
        assert_eq!(units("C_OP_FadeAndKill", vec![], &four), [life; 4]);
        assert_eq!(units("C_OP_EndCapTimedDecay", vec![], &["m_flDecayTime"]), [Some(Seconds)]);
        assert_eq!(units("C_OP_LerpEndCapScalar", vec![], &["m_flLerpTime"]), [Some(Seconds)]);
    }

    #[test]
    fn some_say_themselves_which_it_is() {
        let no = || Node::new(s2_kv3::WireType::False, s2_kv3::Val::None);
        let out = ["m_flFadeOutTimeMin", "m_flFadeOutTimeMax"];
        assert_eq!(units("C_OP_FadeOut", vec![("m_bProportional", yes())], &out), [Some(Life); 2]);
        assert_eq!(units("C_OP_FadeOut", vec![("m_bProportional", no())], &out), [Some(Seconds); 2]);
        assert_eq!(units("C_OP_FadeIn", vec![], &["m_flFadeInTimeMin"]), [Some(Life)], "as usual");
        assert_eq!(units("C_OP_FadeIn", vec![("m_bProportional", no())], &["m_flFadeInTimeMin"]), [Some(Seconds)]);
        let osc = |v| vec![("m_bProportionalOp", v), ("m_nField", int(4))];
        assert_eq!(units("C_OP_OscillateScalar", osc(yes()), &["m_flEndTime_max", "m_RateMin"]), [Some(Life), Some(RadiansPerSecond)]);
        assert_eq!(units("C_OP_OscillateScalar", osc(no()), &["m_flEndTime_max"]), [Some(Seconds)]);
        let fade = ["m_flOpEndFadeInTime", "m_flOpTimeOffsetMax"];
        assert_eq!(units("C_OP_Decay", vec![], &fade), [Some(Seconds); 2]);
        assert_eq!(units("C_OP_Decay", vec![("m_flOpFadeOscillatePeriod", num(2.0))], &fade), [Some(Unit::Period), Some(Seconds)]);
    }

    #[test]
    fn a_spin_is_a_rate() {
        let all = ["m_nSpinRateDegrees", "m_nSpinRateMinDegrees", "m_fSpinRateStopTime"];
        assert_eq!(units("C_OP_Spin", vec![], &all), [Some(Spin), Some(Spin), Some(Life)]);
    }

    #[test]
    fn what_is_set_goes_by_the_attribute_and_the_way_it_is_set() {
        let set = |field, method: &str| units("C_OP_SetFloat", vec![("m_nOutputField", int(field)), ("m_nSetMethod", s(method))], &["m_InputValue"])[0];
        assert_eq!([set(1, "PARTICLE_SET_REPLACE_VALUE"), set(3, "PARTICLE_SET_REPLACE_VALUE")], [Some(Seconds), Some(Inches)]);
        assert_eq!([set(4, "PARTICLE_SET_ADD_TO_CURRENT_VALUE"), set(4, "PARTICLE_SET_SCALE_CURRENT_VALUE")], [Some(Degrees), Some(Times)]);
        assert_eq!([set(4, "PARTICLE_SET_RAMP_CURRENT_VALUE"), set(7, "PARTICLE_SET_REPLACE_VALUE")], [Some(DegreesPerSecond), None]);
        assert_eq!(units("C_OP_SetFloat", vec![], &["m_InputValue"]), [Some(Inches)], "the radius is the usual one");
        // This one leaves an angle as it is stored.
        assert_eq!(units("C_OP_RampScalarLinearSimple", vec![("m_nField", int(4))], &["m_Rate"]), [Some(RadiansPerSecond)]);
    }

    #[test]
    fn a_name_alone_gives_no_unit() {
        assert_eq!(units("C_OP_NormalLock", vec![], &["m_flFadeInTime", "m_flRadius", "m_flDegrees"]), [None; 3]);
        assert_eq!(units("C_OP_VelocityDecay", vec![], &["m_flMinVelocityTime"]), [None]);
    }
}
