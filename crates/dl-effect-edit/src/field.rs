//! What a field holds, in a form that goes to the page and into a save and comes back the same.

use std::collections::BTreeMap;

use s2_particle::schema::{schema, Type};
use s2_particle::typed as t;
use s2_particle::typed::{EnumValue, FloatSource, ObjectValue, Value, ValueError, VecInput};
use serde::{Deserialize, Serialize};

const FLOAT: &str = "CParticleFloatInput";
const VEC: &str = "CParticleVecInput";
const TRANSFORM: &str = "CParticleTransformInput";
const MODEL: &str = "CParticleModelInput";

/// A choice by its name, or by its number when no name has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Choice {
    Name(String),
    Number(i64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Field {
    Bool {
        on: bool,
    },
    Int {
        value: i64,
    },
    Float {
        value: f64,
    },
    Choice {
        choice: Choice,
    },
    Vector {
        value: [f64; 3],
    },
    /// Red, green, blue and, when stored, alpha.
    Color {
        color: Vec<u8>,
    },
    Text {
        text: String,
    },
    /// Another file of the game, by the name effects use; empty for none.
    File {
        name: String,
    },
    FloatInput(FloatIn),
    VecInput {
        input: VecIn,
    },
    Transform {
        #[serde(rename = "type")]
        kind: Choice,
        point: i64,
        use_orientation: bool,
        range_max: i64,
        growth_time: f64,
        name: String,
    },
    Model {
        #[serde(rename = "type")]
        kind: Choice,
        point: i64,
    },
    Curve(Curve),
    Gradient {
        stops: Vec<Stop>,
    },
    List {
        items: Vec<Field>,
    },
    /// The stored fields of an object.
    Object {
        class: String,
        fields: BTreeMap<String, Field>,
    },
    Null,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub position: f64,
    pub color: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub x: f64,
    pub y: f64,
    pub slope_in: f64,
    pub slope_out: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Curve {
    pub keys: Vec<Key>,
    /// Incoming and outgoing tangent of each key.
    pub tangents: Vec<(String, String)>,
    pub min: [f64; 2],
    pub max: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bias {
    pub shape: Choice,
    pub parameter: f64,
}

/// How a number is decided, and what is done with it then.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloatIn {
    pub source: Source,
    #[serde(default)]
    pub map: Map,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Noise {
    pub position_attribute: i64,
    pub point: i64,
    pub output: [f64; 2],
    pub scale: f64,
    pub offset_rate: [f64; 3],
    pub offset: f64,
    pub octaves: i64,
    pub turbulence: Choice,
    pub turbulence_scale: f64,
    pub turbulence_mix: f64,
    pub shape: Choice,
    pub modifier: Choice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum Source {
    Unset,
    Literal { value: f64 },
    Random { min: f64, max: f64, mode: Choice, seed: i64, sign_flip: bool },
    RandomBiased { min: f64, max: f64, mode: Choice, seed: i64, sign_flip: bool, bias: Bias },
    EffectAge,
    EndcapAge,
    Point { point: i64, component: i64 },
    PointChangeAge { point: i64 },
    PointSpeed { point: i64 },
    PointDistance { point: i64 },
    Noise(Noise),
    ParticleAge,
    ParticleLife,
    Attribute { attribute: i64 },
    AttributeAtBirth { attribute: i64 },
    VectorAttribute { attribute: i64, component: i64 },
    ParticleSpeed,
    ParticleNumber { reverse: bool },
    ParticleNumberShare,
    RopePlace { reverse: bool },
    RopeShare,
    Other { choice: Choice },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "map", rename_all = "snake_case")]
pub enum Map {
    #[default]
    Direct,
    Times {
        factor: f64,
    },
    Remap {
        input: [f64; 2],
        output: [f64; 2],
        mode: Choice,
    },
    RemapBiased {
        input: [f64; 2],
        output: [f64; 2],
        mode: Choice,
        bias: Bias,
    },
    Curve {
        curve: Curve,
        mode: Choice,
    },
    Notched {
        range: [f64; 2],
        outside: f64,
        inside: f64,
    },
    Round {
        how: Choice,
    },
    Mod {
        divisor: f64,
    },
    Other {
        choice: Choice,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "from", rename_all = "snake_case")]
pub enum VecIn {
    Unset,
    Literal { value: [f64; 3] },
    Color { color: Vec<u8> },
    Attribute { attribute: i64, scale: [f64; 3] },
    AttributeAtBirth { attribute: i64, scale: [f64; 3] },
    Velocity { scale: [f64; 3] },
    Point { point: i64, scale: [f64; 3] },
    PointPosition { point: i64, position: [f64; 3] },
    PointDirection { point: i64, direction: [f64; 3] },
    PointDelta { point: i64, to: i64 },
    Components { parts: Box<[FloatIn; 3]> },
    Between { input: Box<FloatIn>, range: [f64; 2], output: [[f64; 3]; 2], clamped: bool },
    Gradient { input: Box<FloatIn>, range: [f64; 2], stops: Vec<Stop> },
    Random { min: [f64; 3], max: [f64; 3] },
    RandomOffset { min: [f64; 3], max: [f64; 3], attribute: i64, scale: [f64; 3] },
    Other { choice: Choice },
}

fn choice(e: &EnumValue) -> Choice {
    e.name.map_or(Choice::Number(e.value), |n| Choice::Name(n.to_owned()))
}

fn color(c: &t::Color) -> Vec<u8> {
    c.rgb.iter().chain(&c.alpha).copied().collect()
}

fn stops(g: &t::Gradient) -> Vec<Stop> {
    g.stops.iter().map(|s| Stop { position: s.position, color: color(&s.color) }).collect()
}

fn curve(c: &t::Curve) -> Curve {
    let keys = c.keys.iter().map(|k| Key { x: k.x, y: k.y, slope_in: k.slope_in, slope_out: k.slope_out }).collect();
    Curve { keys, tangents: c.tangents.clone(), min: c.domain_min, max: c.domain_max }
}

fn bias(b: &t::Bias) -> Bias {
    Bias { shape: choice(&b.kind), parameter: b.parameter }
}

impl FloatIn {
    pub fn literal(value: f64) -> FloatIn {
        FloatIn { source: Source::Literal { value }, map: Map::Direct }
    }

    fn of(f: &t::FloatInput) -> Option<FloatIn> {
        use FloatSource as S;
        let source = match &f.source {
            S::Invalid => Source::Unset,
            S::Literal(value) => Source::Literal { value: *value },
            S::Random { min, max, mode, seed, sign_flip } => Source::Random { min: *min, max: *max, mode: choice(mode), seed: *seed, sign_flip: *sign_flip },
            S::RandomBiased { min, max, mode, seed, sign_flip, bias: b } => {
                Source::RandomBiased { min: *min, max: *max, mode: choice(mode), seed: *seed, sign_flip: *sign_flip, bias: bias(b) }
            }
            S::CollectionAge => Source::EffectAge,
            S::EndcapAge => Source::EndcapAge,
            S::ControlPoint { control_point, component } => Source::Point { point: *control_point, component: *component },
            S::ControlPointChangeAge { control_point } => Source::PointChangeAge { point: *control_point },
            S::ControlPointSpeed { control_point } => Source::PointSpeed { point: *control_point },
            S::ControlPointDistance { control_point } => Source::PointDistance { point: *control_point },
            S::Noise(n) => Source::Noise(Noise {
                position_attribute: n.position_attribute,
                point: n.control_point,
                output: n.output,
                scale: n.scale,
                offset_rate: n.offset_rate,
                offset: n.offset,
                octaves: n.octaves,
                turbulence: choice(&n.turbulence),
                turbulence_scale: n.turbulence_scale,
                turbulence_mix: n.turbulence_mix,
                shape: choice(&n.noise_type),
                modifier: choice(&n.modifier),
            }),
            S::ParticleAge => Source::ParticleAge,
            S::ParticleAgeNormalized => Source::ParticleLife,
            S::ParticleFloat { attribute } => Source::Attribute { attribute: *attribute },
            S::ParticleInitialFloat { attribute } => Source::AttributeAtBirth { attribute: *attribute },
            S::ParticleVectorComponent { attribute, component } => Source::VectorAttribute { attribute: *attribute, component: *component },
            S::ParticleSpeed => Source::ParticleSpeed,
            S::ParticleNumber { reverse } => Source::ParticleNumber { reverse: *reverse },
            S::ParticleNumberNormalized => Source::ParticleNumberShare,
            S::RopeSegment { reverse } => Source::RopePlace { reverse: *reverse },
            S::RopeSegmentNormalized => Source::RopeShare,
            S::Other(e) => Source::Other { choice: choice(e) },
            _ => return None,
        };
        use t::FloatMap as M;
        let map = match &f.map {
            M::Direct => Map::Direct,
            M::Mult { factor } => Map::Times { factor: *factor },
            M::Remap { input, output, mode } => Map::Remap { input: *input, output: *output, mode: choice(mode) },
            M::RemapBiased { input, output, mode, bias: b } => Map::RemapBiased { input: *input, output: *output, mode: choice(mode), bias: bias(b) },
            M::Curve { curve: c, mode } => Map::Curve { curve: curve(c), mode: choice(mode) },
            M::Notched { range, outside, inside } => Map::Notched { range: *range, outside: *outside, inside: *inside },
            M::Round { kind } => Map::Round { how: choice(kind) },
            M::Mod { divisor } => Map::Mod { divisor: *divisor },
            M::Other(e) => Map::Other { choice: choice(e) },
            _ => return None,
        };
        Some(FloatIn { source, map })
    }

    fn typed(&self) -> Result<t::FloatInput, ValueError> {
        use FloatSource as S;
        let pick = |c: &Choice, field: &str| c.of_field(FLOAT, field);
        let bias = |b: &Bias| Ok::<_, ValueError>(t::Bias::new(pick(&b.shape, "m_nBiasType")?, b.parameter));
        let source = match &self.source {
            Source::Unset => S::Invalid,
            Source::Literal { value } => S::Literal(*value),
            Source::Random { min, max, mode, seed, sign_flip } => {
                S::Random { min: *min, max: *max, mode: pick(mode, "m_nRandomMode")?, seed: *seed, sign_flip: *sign_flip }
            }
            Source::RandomBiased { min, max, mode, seed, sign_flip, bias: b } => {
                S::RandomBiased { min: *min, max: *max, mode: pick(mode, "m_nRandomMode")?, seed: *seed, sign_flip: *sign_flip, bias: bias(b)? }
            }
            Source::EffectAge => S::CollectionAge,
            Source::EndcapAge => S::EndcapAge,
            Source::Point { point, component } => S::ControlPoint { control_point: *point, component: *component },
            Source::PointChangeAge { point } => S::ControlPointChangeAge { control_point: *point },
            Source::PointSpeed { point } => S::ControlPointSpeed { control_point: *point },
            Source::PointDistance { point } => S::ControlPointDistance { control_point: *point },
            Source::Noise(n) => {
                let mut x = t::Noise::new()?;
                (x.position_attribute, x.control_point, x.output, x.scale) = (n.position_attribute, n.point, n.output, n.scale);
                (x.offset_rate, x.offset, x.octaves) = (n.offset_rate, n.offset, n.octaves);
                (x.turbulence_scale, x.turbulence_mix) = (n.turbulence_scale, n.turbulence_mix);
                x.turbulence = pick(&n.turbulence, "m_nNoiseTurbulence")?;
                x.noise_type = pick(&n.shape, "m_nNoiseType")?;
                x.modifier = pick(&n.modifier, "m_nNoiseModifier")?;
                S::Noise(Box::new(x))
            }
            Source::ParticleAge => S::ParticleAge,
            Source::ParticleLife => S::ParticleAgeNormalized,
            Source::Attribute { attribute } => S::ParticleFloat { attribute: *attribute },
            Source::AttributeAtBirth { attribute } => S::ParticleInitialFloat { attribute: *attribute },
            Source::VectorAttribute { attribute, component } => S::ParticleVectorComponent { attribute: *attribute, component: *component },
            Source::ParticleSpeed => S::ParticleSpeed,
            Source::ParticleNumber { reverse } => S::ParticleNumber { reverse: *reverse },
            Source::ParticleNumberShare => S::ParticleNumberNormalized,
            Source::RopePlace { reverse } => S::RopeSegment { reverse: *reverse },
            Source::RopeShare => S::RopeSegmentNormalized,
            Source::Other { choice } => S::Other(pick(choice, "m_nType")?),
        };
        use t::FloatMap as M;
        let map = match &self.map {
            Map::Direct => M::Direct,
            Map::Times { factor } => M::Mult { factor: *factor },
            Map::Remap { input, output, mode } => M::Remap { input: *input, output: *output, mode: pick(mode, "m_nInputMode")? },
            Map::RemapBiased { input, output, mode, bias: b } => {
                M::RemapBiased { input: *input, output: *output, mode: pick(mode, "m_nInputMode")?, bias: bias(b)? }
            }
            Map::Curve { curve, mode } => M::Curve { curve: curve.typed(), mode: pick(mode, "m_nInputMode")? },
            Map::Notched { range, outside, inside } => M::Notched { range: *range, outside: *outside, inside: *inside },
            Map::Round { how } => M::Round { kind: pick(how, "m_nRoundType")? },
            Map::Mod { divisor } => M::Mod { divisor: *divisor },
            Map::Other { choice } => M::Other(pick(choice, "m_nMapType")?),
        };
        Ok(t::FloatInput { source, map })
    }
}

impl VecIn {
    fn of(v: &VecInput) -> Option<VecIn> {
        use VecInput as V;
        let input = |f: &t::FloatInput| FloatIn::of(f).map(Box::new);
        Some(match v {
            V::Invalid => VecIn::Unset,
            V::Literal(value) => VecIn::Literal { value: *value },
            V::LiteralColor(c) => VecIn::Color { color: color(c) },
            V::ParticleVector { attribute, scale } => VecIn::Attribute { attribute: *attribute, scale: *scale },
            V::ParticleInitialVector { attribute, scale } => VecIn::AttributeAtBirth { attribute: *attribute, scale: *scale },
            V::ParticleVelocity { scale } => VecIn::Velocity { scale: *scale },
            V::ControlPoint { control_point, scale } => VecIn::Point { point: *control_point, scale: *scale },
            V::ControlPointRelativePosition { control_point, position } => VecIn::PointPosition { point: *control_point, position: *position },
            V::ControlPointRelativeDir { control_point, direction } => VecIn::PointDirection { point: *control_point, direction: *direction },
            V::ControlPointDelta { control_point, delta_control_point } => VecIn::PointDelta { point: *control_point, to: *delta_control_point },
            V::Components(c) => {
                let [x, y, z] = &**c;
                VecIn::Components { parts: Box::new([FloatIn::of(x)?, FloatIn::of(y)?, FloatIn::of(z)?]) }
            }
            V::InterpClamped { input: f, range, output } => VecIn::Between { input: input(f)?, range: *range, output: *output, clamped: true },
            V::InterpOpen { input: f, range, output } => VecIn::Between { input: input(f)?, range: *range, output: *output, clamped: false },
            V::Gradient { input: f, range, gradient } => VecIn::Gradient { input: input(f)?, range: *range, stops: stops(gradient) },
            V::Random { min, max } => VecIn::Random { min: *min, max: *max },
            V::RandomOffset { min, max, attribute, scale } => VecIn::RandomOffset { min: *min, max: *max, attribute: *attribute, scale: *scale },
            V::Other(e) => VecIn::Other { choice: choice(e) },
            _ => return None,
        })
    }

    fn typed(&self) -> Result<VecInput, ValueError> {
        use VecInput as V;
        let input = |f: &FloatIn| f.typed().map(Box::new);
        Ok(match self {
            VecIn::Unset => V::Invalid,
            VecIn::Literal { value } => V::Literal(*value),
            VecIn::Color { color } => V::LiteralColor(typed_color(color)?),
            VecIn::Attribute { attribute, scale } => V::ParticleVector { attribute: *attribute, scale: *scale },
            VecIn::AttributeAtBirth { attribute, scale } => V::ParticleInitialVector { attribute: *attribute, scale: *scale },
            VecIn::Velocity { scale } => V::ParticleVelocity { scale: *scale },
            VecIn::Point { point, scale } => V::ControlPoint { control_point: *point, scale: *scale },
            VecIn::PointPosition { point, position } => V::ControlPointRelativePosition { control_point: *point, position: *position },
            VecIn::PointDirection { point, direction } => V::ControlPointRelativeDir { control_point: *point, direction: *direction },
            VecIn::PointDelta { point, to } => V::ControlPointDelta { control_point: *point, delta_control_point: *to },
            VecIn::Components { parts } => {
                let [x, y, z] = &**parts;
                V::Components(Box::new([x.typed()?, y.typed()?, z.typed()?]))
            }
            VecIn::Between { input: f, range, output, clamped: true } => V::InterpClamped { input: input(f)?, range: *range, output: *output },
            VecIn::Between { input: f, range, output, clamped: false } => V::InterpOpen { input: input(f)?, range: *range, output: *output },
            VecIn::Gradient { input: f, range, stops } => V::Gradient { input: input(f)?, range: *range, gradient: typed_stops(stops)? },
            VecIn::Random { min, max } => V::Random { min: *min, max: *max },
            VecIn::RandomOffset { min, max, attribute, scale } => V::RandomOffset { min: *min, max: *max, attribute: *attribute, scale: *scale },
            VecIn::Other { choice } => V::Other(choice.of_field(VEC, "m_nType")?),
        })
    }
}

impl Curve {
    fn typed(&self) -> t::Curve {
        let keys = self.keys.iter().map(|k| t::CurveKey { x: k.x, y: k.y, slope_in: k.slope_in, slope_out: k.slope_out }).collect();
        t::Curve { keys, tangents: self.tangents.clone(), domain_min: self.min, domain_max: self.max }
    }
}

fn finite(n: &[f64]) -> bool {
    n.iter().all(|n| n.is_finite())
}

impl Curve {
    fn is_finite(&self) -> bool {
        self.keys.iter().all(|k| finite(&[k.x, k.y, k.slope_in, k.slope_out])) && finite(&self.min) && finite(&self.max)
    }
}

impl FloatIn {
    fn is_finite(&self) -> bool {
        let source = match &self.source {
            Source::Literal { value } => value.is_finite(),
            Source::Random { min, max, .. } => finite(&[*min, *max]),
            Source::RandomBiased { min, max, bias, .. } => finite(&[*min, *max, bias.parameter]),
            Source::Noise(n) => finite(&n.output) && finite(&n.offset_rate) && finite(&[n.scale, n.offset, n.turbulence_scale, n.turbulence_mix]),
            _ => true,
        };
        source
            && match &self.map {
                Map::Direct | Map::Round { .. } | Map::Other { .. } => true,
                Map::Times { factor: n } | Map::Mod { divisor: n } => n.is_finite(),
                Map::Remap { input, output, .. } => finite(input) && finite(output),
                Map::RemapBiased { input, output, bias, .. } => finite(input) && finite(output) && bias.parameter.is_finite(),
                Map::Curve { curve, .. } => curve.is_finite(),
                Map::Notched { range, outside, inside } => finite(range) && finite(&[*outside, *inside]),
            }
    }
}

impl VecIn {
    fn is_finite(&self) -> bool {
        match self {
            VecIn::Unset | VecIn::Color { .. } | VecIn::PointDelta { .. } | VecIn::Other { .. } => true,
            VecIn::Literal { value: v } | VecIn::PointPosition { position: v, .. } | VecIn::PointDirection { direction: v, .. } => finite(v),
            VecIn::Attribute { scale, .. } | VecIn::AttributeAtBirth { scale, .. } | VecIn::Velocity { scale } | VecIn::Point { scale, .. } => finite(scale),
            VecIn::Components { parts } => parts.iter().all(FloatIn::is_finite),
            VecIn::Between { input, range, output, .. } => input.is_finite() && finite(range) && output.iter().all(|v| finite(v)),
            VecIn::Gradient { input, range, stops } => input.is_finite() && finite(range) && stops.iter().all(|s| s.position.is_finite()),
            VecIn::Random { min, max } => finite(min) && finite(max),
            VecIn::RandomOffset { min, max, scale, .. } => finite(min) && finite(max) && finite(scale),
        }
    }
}

fn typed_color(c: &[u8]) -> Result<t::Color, ValueError> {
    match *c {
        [r, g, b] => Ok(t::Color::rgb(r, g, b)),
        [r, g, b, a] => Ok(t::Color::rgba(r, g, b, a)),
        _ => Err(ValueError::OutOfRange { what: "a color", value: format!("of {} numbers", c.len()) }),
    }
}

fn typed_stops(s: &[Stop]) -> Result<t::Gradient, ValueError> {
    let stops = s.iter().map(|s| Ok(t::GradientStop { position: s.position, color: typed_color(&s.color)? })).collect::<Result<_, ValueError>>()?;
    Ok(t::Gradient { stops })
}

impl Choice {
    fn of_enum(&self, name: &str) -> Result<EnumValue, ValueError> {
        match self {
            Choice::Name(n) => EnumValue::named(name, n),
            Choice::Number(value) => Ok(EnumValue { value: *value, name: schema().enum_named(name).and_then(|e| e.name_of(*value)) }),
        }
    }

    fn of_field(&self, class: &str, field: &str) -> Result<EnumValue, ValueError> {
        match schema().field(class, field).map(|(_, f)| f.ty) {
            Some(Type::Enum(name)) => self.of_enum(name),
            _ => Err(ValueError::UnknownField { class: "an input class", field: field.to_owned() }),
        }
    }
}

impl Field {
    /// `None` for a kind of value this version does not know, and for one with a number that is none: a save cannot hold it.
    pub fn of(v: &Value) -> Option<Field> {
        Field::any(v).filter(Field::is_finite)
    }

    fn any(v: &Value) -> Option<Field> {
        Some(match v {
            Value::Bool(on) => Field::Bool { on: *on },
            Value::Int(value) => Field::Int { value: *value },
            Value::Float(value) => Field::Float { value: *value },
            Value::Enum(e) => Field::Choice { choice: choice(e) },
            Value::Vector(value) => Field::Vector { value: *value },
            Value::Color(c) => Field::Color { color: color(c) },
            Value::String(text) => Field::Text { text: text.clone() },
            Value::Resource(name) => Field::File { name: name.clone() },
            Value::FloatInput(f) => Field::FloatInput(FloatIn::of(f)?),
            Value::VecInput(v) => Field::VecInput { input: VecIn::of(v)? },
            Value::Transform(x) => Field::Transform {
                kind: choice(&x.kind),
                point: x.control_point,
                use_orientation: x.use_orientation,
                range_max: x.range_max,
                growth_time: x.growth_time,
                name: x.name.clone(),
            },
            Value::Model(m) => Field::Model { kind: choice(&m.kind), point: m.control_point },
            Value::Curve(c) => Field::Curve(curve(c)),
            Value::Gradient(g) => Field::Gradient { stops: stops(g) },
            Value::List(items) => Field::List { items: items.iter().map(Field::any).collect::<Option<_>>()? },
            Value::Object(o) => {
                let fields = o.fields().map(|(k, v)| Some((k.to_owned(), Field::any(v)?))).collect::<Option<_>>()?;
                Field::Object { class: o.class().to_owned(), fields }
            }
            Value::Null => Field::Null,
            _ => return None,
        })
    }

    fn is_finite(&self) -> bool {
        match self {
            Field::Float { value } => value.is_finite(),
            Field::Vector { value } => finite(value),
            Field::FloatInput(f) => f.is_finite(),
            Field::VecInput { input } => input.is_finite(),
            Field::Transform { growth_time, .. } => growth_time.is_finite(),
            Field::Curve(c) => c.is_finite(),
            Field::Gradient { stops } => stops.iter().all(|s| s.position.is_finite()),
            Field::List { items } => items.iter().all(Field::is_finite),
            Field::Object { fields, .. } => fields.values().all(Field::is_finite),
            Field::Bool { .. } | Field::Int { .. } | Field::Choice { .. } | Field::Color { .. } => true,
            Field::Text { .. } | Field::File { .. } | Field::Model { .. } | Field::Null => true,
        }
    }

    /// The value for a field of this type. One of another kind comes back as it is: setting it is refused.
    pub fn value(&self, ty: Type) -> Result<Value, ValueError> {
        Ok(match self {
            Field::Bool { on } => Value::Bool(*on),
            Field::Int { value } => Value::Int(*value),
            Field::Float { value } => Value::Float(*value),
            Field::Choice { choice } => match ty {
                Type::Enum(name) => Value::Enum(choice.of_enum(name)?),
                _ => return Err(ValueError::WrongType { field: "value", ty, wanted: "enum value" }),
            },
            Field::Vector { value } => Value::Vector(*value),
            Field::Color { color } => Value::Color(typed_color(color)?),
            Field::Text { text } => Value::String(text.clone()),
            Field::File { name } => Value::Resource(name.clone()),
            Field::FloatInput(f) => Value::FloatInput(f.typed()?),
            Field::VecInput { input } => Value::VecInput(input.typed()?),
            Field::Transform { kind, point, use_orientation, range_max, growth_time, name } => {
                let mut x = t::TransformInput::control_point(*point)?;
                x.kind = kind.of_field(TRANSFORM, "m_nType")?;
                (x.use_orientation, x.range_max, x.growth_time) = (*use_orientation, *range_max, *growth_time);
                x.name.clone_from(name);
                Value::Transform(x)
            }
            Field::Model { kind, point } => Value::Model(t::ModelInput { kind: kind.of_field(MODEL, "m_nType")?, control_point: *point }),
            Field::Curve(c) => Value::Curve(c.typed()),
            Field::Gradient { stops } => Value::Gradient(typed_stops(stops)?),
            Field::List { items } => match ty {
                Type::Vec(item) => Value::List(items.iter().map(|i| i.value(*item)).collect::<Result<_, _>>()?),
                _ => return Err(ValueError::WrongType { field: "value", ty, wanted: "list" }),
            },
            Field::Object { class, fields } => {
                let mut o = ObjectValue::new(class)?;
                for (k, v) in fields {
                    let unknown = || ValueError::UnknownField { class: o.class(), field: k.clone() };
                    let (_, f) = schema().field(class, k).ok_or_else(unknown)?;
                    o.set(k, v.value(f.ty)?)?;
                }
                Value::Object(o)
            }
            Field::Null => Value::Null,
        })
    }
}
