//! What a function's fields hold, as the file stores them, in a form the page can show.

use s2_kv3::NodeRef;
use s2_particle::schema::{schema, Type};
use s2_particle::typed::{Color, Curve, EnumValue, FloatInput, FloatMap, FloatSource, Gradient, ObjectRef, TransformInput, Value, VecInput};
use s2_particle::Function;
use serde::Serialize;

use crate::units::{self, Unit};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Setting {
    pub field: String,
    pub value: Shown,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<Unit>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shown {
    Flag {
        on: bool,
    },
    Number {
        value: f64,
    },
    Text {
        text: String,
    },
    Vector {
        value: Vec<f64>,
    },
    Color {
        color: [u8; 4],
    },
    /// Another value for each particle or play, from `min` to `max`.
    Random {
        min: Vec<f64>,
        max: Vec<f64>,
    },
    /// Worked out while the effect plays.
    Input {
        from: String,
        map: Option<String>,
        /// Keys: x, y, slope in, slope out.
        curve: Option<Vec<[f64; 4]>>,
        /// The lowest and the highest number it gives, when the curve itself goes past them.
        #[serde(skip_serializing_if = "Option::is_none")]
        cut: Option<[f64; 2]>,
    },
    Gradient {
        from: Option<String>,
        /// Place from 0 to 1 and colour.
        stops: Vec<(f64, [u8; 4])>,
    },
    Point {
        point: i64,
        what: String,
    },
    /// Another file of the game: a texture, a material, a model.
    File {
        name: String,
    },
    Group {
        fields: Vec<Setting>,
    },
    List {
        items: Vec<Shown>,
    },
}

/// Deeper than any file nests its settings.
const MOST_NESTED: usize = 8;

/// The stored fields of a function.
pub(crate) fn of(f: &Function<'_>) -> Vec<Setting> {
    match f.typed() {
        Ok(o) => object(&o, &o, 0),
        Err(_) => f.fields().map(|(k, n)| Setting { field: k.to_owned(), value: raw(n, 0), unit: None }).collect(),
    }
}

/// `top` is the function `o` is of, or itself.
fn object(top: &ObjectRef<'_>, o: &ObjectRef<'_>, depth: usize) -> Vec<Setting> {
    let one = |(k, n): (&str, _)| Setting { field: k.to_owned(), value: field(top, o, k, n, depth), unit: units::of(top, k) };
    o.stored().filter(|(k, _)| *k != "_class").map(one).collect()
}

fn field(top: &ObjectRef<'_>, o: &ObjectRef<'_>, key: &str, n: NodeRef<'_>, depth: usize) -> Shown {
    if depth >= MOST_NESTED {
        return text("…");
    }
    let Ok(f) = o.field(key) else { return raw(n, depth) };
    match f.field.ty {
        Type::AttributeIndex => text(attribute(n.as_i64().unwrap_or(-1))),
        Type::Class(_) | Type::Pointer(_) => o.object(key).map_or_else(|_| raw(n, depth), |o| Shown::Group { fields: object(top, &o, depth + 1) }),
        Type::Vec(Type::Class(_) | Type::Pointer(_)) => {
            let items = |list: Vec<ObjectRef<'_>>| list.iter().map(|o| Shown::Group { fields: object(top, o, depth + 1) }).collect();
            o.objects(key).map_or_else(|_| raw(n, depth), |l| Shown::List { items: items(l) })
        }
        ty => Value::read(ty, n).ok().and_then(|v| value(v, ty)).unwrap_or_else(|| raw(n, depth)),
    }
}

fn text(s: impl Into<String>) -> Shown {
    Shown::Text { text: s.into() }
}

fn value(v: Value, ty: Type) -> Option<Shown> {
    Some(match v {
        Value::Bool(on) => Shown::Flag { on },
        Value::Int(v) => Shown::Number { value: v as f64 },
        Value::Float(value) => Shown::Number { value },
        Value::Enum(e) => text(choice(&e, ty)),
        Value::Vector(v) => Shown::Vector { value: v.to_vec() },
        Value::Color(c) => Shown::Color { color: rgba(&c) },
        Value::String(s) => text(s),
        Value::Resource(name) => Shown::File { name },
        Value::FloatInput(f) => float(&f)?,
        Value::VecInput(v) => vector(v)?,
        Value::Transform(t) => transform(&t)?,
        Value::Model(m) => Shown::Point { point: m.control_point, what: "the model at".into() },
        Value::Curve(c) => Shown::Input { from: "a curve".into(), map: None, curve: Some(keys(&c)), cut: cut(&c) },
        Value::Gradient(g) => Shown::Gradient { from: None, stops: stops(&g) },
        _ => return None,
    })
}

/// A name of an enum without what all its names start with.
fn choice(e: &EnumValue, ty: Type) -> String {
    let Some(name) = e.name else { return e.value.to_string() };
    let Type::Enum(of) = ty else { return words(name) };
    let names: Vec<Vec<&str>> = schema().enum_named(of).into_iter().flat_map(|e| e.values).map(|(n, _)| n.split('_').collect()).collect();
    let mine: Vec<&str> = name.split('_').collect();
    let same = (0..mine.len()).take_while(|i| names.len() > 1 && names.iter().all(|n| n.get(*i) == mine.get(*i))).count();
    words(&mine[same.min(mine.len() - 1)..].join("_"))
}

fn words(name: &str) -> String {
    name.to_lowercase().replace('_', " ")
}

fn rgba(c: &Color) -> [u8; 4] {
    let [r, g, b] = c.rgb;
    [r, g, b, c.a()]
}

fn keys(c: &Curve) -> Vec<[f64; 4]> {
    c.keys.iter().map(|k| [k.x, k.y, k.slope_in, k.slope_out]).collect()
}

/// The heights the engine keeps a curve between, when some of it may lie beyond them.
fn cut(c: &Curve) -> Option<[f64; 2]> {
    let [low, high] = [c.domain_min[1], c.domain_max[1]];
    let beyond = |y: f64| y < low || y > high;
    let ends = c.keys.iter().any(|k| beyond(k.y));
    let between = c.keys.windows(2).any(|w| {
        let third = (w[1].x - w[0].x) / 3.0;
        beyond(w[0].y + w[0].slope_out * third) || beyond(w[1].y - w[1].slope_in * third)
    });
    (ends || between).then_some([low, high])
}

fn stops(g: &Gradient) -> Vec<(f64, [u8; 4])> {
    g.stops.iter().map(|s| (s.position, rgba(&s.color))).collect()
}

/// At most three digits after the point.
fn number(v: f64) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0" } else { s }.to_owned()
}

fn numbers(v: &[f64]) -> String {
    v.iter().map(|v| number(*v)).collect::<Vec<_>>().join(", ")
}

fn component(c: i64) -> &'static str {
    match c {
        0 => "x",
        1 => "y",
        2 => "z",
        _ => "?",
    }
}

fn source(s: &FloatSource) -> Option<String> {
    Some(match s {
        FloatSource::ControlPoint { control_point, component: c } => format!("control point {control_point}, {}", component(*c)),
        FloatSource::CollectionAge => "seconds since the effect began".into(),
        FloatSource::EndcapAge => "seconds since the effect was told to end".into(),
        FloatSource::ControlPointChangeAge { control_point } => format!("seconds since control point {control_point} moved"),
        FloatSource::ControlPointSpeed { control_point } => format!("speed of control point {control_point}"),
        FloatSource::ControlPointDistance { control_point } => format!("distance to control point {control_point}"),
        FloatSource::Noise(_) => "noise".into(),
        FloatSource::ParticleAge => "particle's age in seconds".into(),
        FloatSource::ParticleAgeNormalized => "particle's life, 0 to 1".into(),
        FloatSource::ParticleFloat { attribute: a } => format!("particle's {}", attribute(*a)),
        FloatSource::ParticleInitialFloat { attribute: a } => format!("particle's {} at birth", attribute(*a)),
        FloatSource::ParticleVectorComponent { attribute: a, component: c } => format!("particle's {}, {}", attribute(*a), component(*c)),
        FloatSource::ParticleSpeed => "particle's speed".into(),
        FloatSource::ParticleNumber { reverse: false } => "particle's number".into(),
        FloatSource::ParticleNumber { reverse: true } => "particle's number, from the last".into(),
        FloatSource::ParticleNumberNormalized => "particle's number, 0 to 1".into(),
        FloatSource::RopeSegment { reverse: false } => "particle's place in its rope".into(),
        FloatSource::RopeSegment { reverse: true } => "particle's place in its rope, from the last".into(),
        FloatSource::RopeSegmentNormalized => "place along the rope, 0 to 1".into(),
        FloatSource::Invalid => "nothing".into(),
        _ => return None,
    })
}

fn float(f: &FloatInput) -> Option<Shown> {
    let (map, curve, cut) = match &f.map {
        FloatMap::Curve { curve, .. } => (None, Some(keys(curve)), cut(curve)),
        m => (mapping(m)?, None, None),
    };
    Some(match &f.source {
        // The engine maps neither of these.
        FloatSource::Literal(v) => Shown::Number { value: *v },
        FloatSource::Random { min, max, .. } | FloatSource::RandomBiased { min, max, .. } => Shown::Random { min: vec![*min], max: vec![*max] },
        s => Shown::Input { from: source(s)?, map, curve, cut },
    })
}

fn mapping(m: &FloatMap) -> Option<Option<String>> {
    let range = |[a, b]: &[f64; 2]| format!("{} to {}", number(*a), number(*b));
    Some(match m {
        FloatMap::Direct => None,
        FloatMap::Mult { factor } => Some(format!("times {}", number(*factor))),
        FloatMap::Remap { input, output, .. } | FloatMap::RemapBiased { input, output, .. } => Some(format!("{} becomes {}", range(input), range(output))),
        FloatMap::Notched { range: r, outside, inside } => Some(format!("{} between {}, else {}", number(*inside), range(r), number(*outside))),
        FloatMap::Round { kind } => Some(kind.name.map_or_else(|| "rounded".into(), |n| words(n.rsplit("ROUND_TYPE_").next().unwrap_or(n)))),
        FloatMap::Mod { divisor } => Some(format!("repeats every {}", number(*divisor))),
        _ => return None,
    })
}

fn vector(v: VecInput) -> Option<Shown> {
    let scaled =
        |from: String, scale: [f64; 3]| Shown::Input { from, map: (scale != [1.0; 3]).then(|| format!("times {}", numbers(&scale))), curve: None, cut: None };
    let between = |input: &FloatInput, range: [f64; 2], output: [[f64; 3]; 2]| {
        let map = format!("{} to {} becomes {} to {}", number(range[0]), number(range[1]), numbers(&output[0]), numbers(&output[1]));
        Some(Shown::Input { from: said(input)?, map: Some(map), curve: None, cut: None })
    };
    Some(match v {
        VecInput::Literal(v) => Shown::Vector { value: v.to_vec() },
        VecInput::LiteralColor(c) => Shown::Color { color: rgba(&c) },
        VecInput::ControlPoint { control_point, scale } => scaled(format!("control point {control_point}"), scale),
        VecInput::Random { min, max } | VecInput::RandomOffset { min, max, .. } => Shown::Random { min: min.to_vec(), max: max.to_vec() },
        VecInput::Components(parts) => Shown::List { items: parts.iter().map(float).collect::<Option<_>>()? },
        VecInput::Gradient { input, gradient, .. } => Shown::Gradient { from: Some(said(&input)?), stops: stops(&gradient) },
        VecInput::Invalid => text("nothing"),
        VecInput::ParticleVector { attribute: a, scale } => scaled(format!("particle's {}", attribute(a)), scale),
        VecInput::ParticleInitialVector { attribute: a, scale } => scaled(format!("particle's {} at birth", attribute(a)), scale),
        VecInput::ParticleVelocity { scale } => scaled("particle's velocity".into(), scale),
        VecInput::ControlPointRelativePosition { control_point, position } => {
            Shown::Point { point: control_point, what: format!("{} as seen from", numbers(&position)) }
        }
        VecInput::ControlPointRelativeDir { control_point, direction } => {
            Shown::Point { point: control_point, what: format!("{} turned with", numbers(&direction)) }
        }
        VecInput::InterpClamped { input, range, output } | VecInput::InterpOpen { input, range, output } => between(&input, range, output)?,
        VecInput::ControlPointDelta { control_point, delta_control_point } => text(format!("from control point {control_point} to {delta_control_point}")),
        _ => return None,
    })
}

/// A float input in words, as part of another value.
fn said(f: &FloatInput) -> Option<String> {
    Some(match float(f)? {
        Shown::Number { value } => number(value),
        Shown::Random { min, max } => format!("random, {} to {}", numbers(&min), numbers(&max)),
        Shown::Input { from, map, .. } => map.map_or(from.clone(), |m| format!("{from}, {m}")),
        _ => return None,
    })
}

fn transform(t: &TransformInput) -> Option<Shown> {
    let what = if t.use_orientation { "place and direction of" } else { "place of" };
    match t.kind.name? {
        "PT_TYPE_CONTROL_POINT" => Some(Shown::Point { point: t.control_point, what: what.into() }),
        "PT_TYPE_CONTROL_POINT_RANGE" => Some(text(format!("control points {} to {}", t.control_point, t.range_max))),
        "PT_TYPE_NAMED_VALUE" => Some(text(format!("the value {}", t.name))),
        "PT_TYPE_INVALID" => Some(text("nothing")),
        _ => None,
    }
}

/// What a modder calls an attribute.
fn attribute(i: i64) -> String {
    let name = match i {
        -1 => "nothing",
        0 => "position",
        1 => "lifetime",
        2 => "position before",
        3 => "radius",
        4 => "roll",
        5 => "roll speed",
        6 => "color",
        7 => "opacity",
        8 => "time of birth",
        9 => "sequence",
        10 => "trail length",
        11 => "id",
        12 => "yaw",
        13 => "second sequence",
        14 => "hitbox",
        15 => "place on the hitbox",
        16 => "second opacity",
        17 => "spare vector",
        18 => "spare number",
        20 => "pitch",
        21 => "normal",
        22 => "glow color",
        23 => "glow opacity",
        26 => "spare number 1",
        27 => "spare number 2",
        30 => "spare vector 2",
        34 => "force scale",
        38 => "animation frame",
        39 => "extra shader value 1",
        40 => "extra shader value 2",
        _ => return format!("attribute {i}"),
    };
    name.into()
}

/// A value the typed reader does not know.
fn raw(n: NodeRef<'_>, depth: usize) -> Shown {
    if depth >= MOST_NESTED {
        return text("…");
    }
    if let Some(s) = n.as_str() {
        return text(s);
    }
    if let Some(on) = n.as_bool() {
        return Shown::Flag { on };
    }
    if let Some(value) = n.as_f64() {
        return Shown::Number { value };
    }
    let fields: Vec<Setting> = n.members().map(|(k, n)| Setting { field: k.to_owned(), value: raw(n, depth + 1), unit: None }).collect();
    if !fields.is_empty() {
        return Shown::Group { fields };
    }
    let items: Vec<NodeRef<'_>> = n.items().collect();
    let plain: Option<Vec<f64>> = items.iter().map(|n| n.as_f64()).collect();
    match plain.filter(|v| !v.is_empty()) {
        Some(value) => Shown::Vector { value },
        None => Shown::List { items: items.into_iter().map(|n| raw(n, depth + 1)).collect() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_lose_what_all_names_share() {
        let blend = |name| choice(&EnumValue::named("ParticleOutputBlendMode_t", name).unwrap(), Type::Enum("ParticleOutputBlendMode_t"));
        assert_eq!(blend("PARTICLE_OUTPUT_BLEND_MODE_ADD"), "add");
        assert_eq!(blend("PARTICLE_OUTPUT_BLEND_MODE_HALF_BLEND_ADD"), "half blend add");
    }

    #[test]
    fn a_curve_is_cut_where_it_leaves_its_bounds() {
        let key = |x, y, slope| s2_particle::typed::CurveKey { x, y, slope_in: slope, slope_out: slope };
        let of = |keys: Vec<_>, high| cut(&Curve { keys, domain_min: [0.0, 0.0], domain_max: [1.0, high], ..Curve::default() });
        assert_eq!(of(vec![key(0.0, 0.0, 1.0), key(1.0, 1.0, 1.0)], 1.0), None);
        assert_eq!(of(vec![key(0.0, 0.0, 0.0), key(1.0, 3.0, 0.0)], 2.0), Some([0.0, 2.0]));
        assert_eq!(of(vec![key(0.0, 1.0, 9.0), key(1.0, 1.0, -9.0)], 1.0), Some([0.0, 1.0]), "between its points");
    }

    #[test]
    fn every_way_to_decide_a_number_has_words() {
        let mut typed = 0;
        for (name, _) in schema().enum_named("ParticleFloatType_t").unwrap().values {
            let stored = crate::testutil::obj(vec![("m_nType", crate::testutil::s(name))]);
            let n = NodeRef { ty: stored.ty, flag: stored.flag, value: &stored.value };
            let Value::FloatInput(f) = Value::read(Type::FloatInput("CPerParticleFloatInput"), n).unwrap() else { panic!("{name}") };
            // One the reader has no kind for is shown as it is stored.
            if matches!(f.source, FloatSource::Other(_)) {
                continue;
            }
            typed += 1;
            assert!(float(&f).is_some(), "{name} has no words here");
        }
        assert!(typed > 20, "{typed}");
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!([0.1, 2.0, -0.00001, 1234.56789].map(number), ["0.1", "2", "0", "1234.568"]);
    }
}
