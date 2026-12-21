//! "Temperature" colours: every particle of an effect gets a colour that changes over its life
//! (white-hot, then yellow, orange, red, dark), the way the game's own effects do it.
//!
//! The game does this with one operator: `C_OP_SetVec` writing the tint from a gradient
//! (`PVEC_TYPE_FLOAT_INTERP_GRADIENT`) read at the particle's normalized age. An effect that has
//! such an operator gets its stops replaced; one that has none gets one added at the end of its
//! operators, so it decides the final colour.

use s2_particle::typed::{Color, EnumValue, FloatInput, FloatMap, FloatSource, Gradient, GradientStop, Value, ValueError, VecInput, TINT_RGB};
use s2_particle::{Function, List};

use crate::particle::{open, write_checked};

/// One color of the gradient: `pos` 0..=1 over the particle's life, `rgb` 0..=255.
#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize)]
pub struct Stop {
    pub pos: f64,
    pub rgb: [u8; 3],
}

const AGE: &str = "PF_TYPE_PARTICLE_AGE_NORMALIZED";

/// The input and range of a `C_OP_SetVec` that writes the tint from a gradient over the particle's normalized age.
fn age_gradient(f: Function<'_>) -> Option<(FloatInput, [f64; 2])> {
    if f.class() != "C_OP_SetVec" {
        return None;
    }
    let o = f.typed().ok()?;
    if o.effective("m_nOutputField").ok()?.value() != Some(&Value::Int(TINT_RGB)) {
        return None;
    }
    match o.get("m_InputValue").ok()?? {
        Value::VecInput(VecInput::Gradient { input, range, .. }) if matches!(&input.source, FloatSource::Other(e) if e.name == Some(AGE)) => {
            Some((*input, range))
        }
        _ => None,
    }
}

/// Give the particles of `bytes` (a `.vpcf_c`) a color over their life from `stops`.
/// Returns the new file and whether an operator was added (false = an existing one changed).
pub fn heat_vpcf(bytes: &[u8], stops: &[Stop]) -> Result<(Vec<u8>, bool), String> {
    if stops.len() < 2 {
        return Err("pick at least two colors".into());
    }
    let mut stops = stops.to_vec();
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let gradient =
        Gradient { stops: stops.iter().map(|s| GradientStop { position: s.pos.clamp(0.0, 1.0), color: Color::rgb(s.rgb[0], s.rgb[1], s.rgb[2]) }).collect() };
    let before = open(bytes)?;
    if before.system().get(List::Operators.key()).is_none() {
        return Err("this part of the effect has no operators to add colors to".into());
    }
    let found: Vec<(usize, FloatInput, [f64; 2])> = before
        .system()
        .functions(List::Operators)
        .into_iter()
        .filter_map(|e| e.function())
        .filter_map(|f| age_gradient(f).map(|(input, range)| (f.index, input, range)))
        .collect();
    let err = |e: ValueError| e.to_string();
    let mut file = before.clone();
    for (i, input, range) in &found {
        let v = Value::VecInput(VecInput::Gradient { input: Box::new(input.clone()), range: *range, gradient: gradient.clone() });
        file.function_mut(List::Operators, *i).map_err(err)?.set("m_InputValue", &v).map_err(err)?;
    }
    let added = found.is_empty();
    if added {
        let input = Box::new(FloatInput { source: FloatSource::Other(EnumValue::named("ParticleFloatType_t", AGE).map_err(err)?), map: FloatMap::Direct });
        let v = Value::VecInput(VecInput::Gradient { input, range: [0.0, 1.0], gradient });
        file.insert_function(List::Operators, usize::MAX, "C_OP_SetVec").map_err(err)?.set("m_InputValue", &v).map_err(err)?;
    }
    Ok((write_checked(&before, &file)?, added))
}
