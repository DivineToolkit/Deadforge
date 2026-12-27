//! The effect as the page shows it for editing.

use s2_kv3::{Node, NodeRef, Val};
use s2_particle::schema::{schema, Type};
use s2_particle::typed::{default_node, Effective, ObjectRef, Value};
use s2_particle::List;
use serde::Serialize;

use crate::field::Field;
use crate::op::{is_on, look, At, Change, On, Step, VERSION};
use crate::places::{PlacesView, WRITES};
use crate::refusal::{field_name, list_name, part_name, Refusal};
use crate::session::Session;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Doc {
    pub path: String,
    /// What is different from the file it started from.
    pub changes: Vec<Change>,
    /// Older versions leave out or read some parts differently.
    pub behavior_version: i64,
    /// All seven, empty ones too.
    pub lists: Vec<ListView>,
    pub children: Vec<ChildView>,
    pub points: Vec<PointView>,
    /// Where new particles start.
    pub places: PlacesView,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ListView {
    /// The member of the file that holds it.
    pub list: &'static str,
    pub name: &'static str,
    pub parts: Vec<PartView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartView {
    pub index: usize,
    pub class: String,
    pub name: String,
    pub enabled: bool,
    /// The particle attribute it writes, when it names one.
    pub writes: Option<i64>,
    /// The first texture it draws.
    pub texture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChildView {
    pub index: usize,
    pub name: String,
    pub enabled: bool,
    pub delay: f64,
    pub end_cap: bool,
}

/// A control point the file names.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PointView {
    pub point: i64,
    /// What the game's code sets it to, when it does as a rule. Then a start value in the file may not count.
    pub code: Option<&'static str>,
    pub places: Vec<PlaceView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceView {
    /// The part's list and position; `None` for the emitter itself.
    pub part: Option<(&'static str, usize)>,
    /// Where in the file.
    pub path: String,
    /// False when it is the default of a field that is not stored.
    pub stored: bool,
    /// It only gives the point a start value.
    pub is_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueState {
    Stored,
    Default,
    /// Not stored, and what the game uses then is not known.
    Unknown,
    /// Stored in a way this version cannot show: it can only be replaced.
    Unreadable,
}

/// What a setting takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Takes {
    Bool,
    Int,
    Attribute,
    Float,
    Vector,
    Color,
    Text,
    File,
    Choice,
    FloatInput,
    VecInput,
    Transform,
    Model,
    Curve,
    Gradient,
    List,
    Object,
    Unknown,
}

/// One setting with what it takes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldView {
    pub field: &'static str,
    pub name: String,
    pub takes: Takes,
    /// What the items of a list are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub items: Option<Takes>,
    /// The kind of file a "file" is, by its ending.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ending: Option<&'static str>,
    /// It is decided for each particle, so a particle's age and values can decide it.
    pub per_particle: bool,
    pub state: ValueState,
    pub value: Option<Field>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<&'static str>,
}

/// What the game's code sets a control point to, as a rule.
pub fn code_point(point: i64) -> Option<&'static str> {
    Some(match point {
        0 => "the place of the effect",
        1 => "the hero's ability attachment or, for an effect at a place, numbers with the radius in x",
        15 | 16 | 60..=62 => "colours and switches",
        30 => "an end of a beam",
        32 => "the radius of an aura",
        _ => return None,
    })
}

/// The kind of [`Field`] a type takes.
fn takes(ty: Type) -> Takes {
    match ty {
        Type::Bool | Type::Bitfield => Takes::Bool,
        Type::Int32 | Type::UInt32 | Type::UInt16 => Takes::Int,
        Type::AttributeIndex => Takes::Attribute,
        Type::Float32 => Takes::Float,
        Type::Vector | Type::QAngle => Takes::Vector,
        Type::Color => Takes::Color,
        Type::String | Type::FixedString(_) | Type::NamedValueRef => Takes::Text,
        Type::Resource(_) => Takes::File,
        Type::Enum(_) => Takes::Choice,
        Type::FloatInput(_) => Takes::FloatInput,
        Type::VecInput(_) => Takes::VecInput,
        Type::TransformInput => Takes::Transform,
        Type::ModelInput => Takes::Model,
        Type::Curve => Takes::Curve,
        Type::Gradient => Takes::Gradient,
        Type::Vec(_) => Takes::List,
        Type::Class(_) | Type::Pointer(_) => Takes::Object,
        _ => Takes::Unknown,
    }
}

fn per_particle(ty: Type) -> bool {
    matches!(ty, Type::FloatInput(c) | Type::VecInput(c) if c.starts_with("CPerParticle"))
}

fn choices(ty: Type) -> Vec<&'static str> {
    match ty {
        Type::Enum(name) => schema().enum_named(name).into_iter().flat_map(|e| e.values).map(|(n, _)| *n).collect(),
        Type::Vec(item) => choices(*item),
        _ => Vec::new(),
    }
}

fn first_texture(layers: NodeRef<'_>) -> Option<String> {
    let (_, name) = layers.items().next()?.members().find(|(k, _)| *k == "m_hTexture")?;
    name.as_str().filter(|n| !n.is_empty()).map(str::to_owned)
}

fn written(o: ObjectRef<'_>) -> Option<i64> {
    WRITES.iter().find_map(|f| match o.effective(f).ok()?.value()? {
        Value::Int(i) => Some(*i),
        _ => None,
    })
}

impl Session {
    pub fn doc(&self) -> Doc {
        let system = self.file().system();
        let part = |f: s2_particle::Function<'_>| PartView {
            index: f.index,
            class: f.class().to_owned(),
            name: part_name(f.class()),
            enabled: is_on(f.typed().ok().and_then(|o| o.get("m_bDisableOperator").ok()?)),
            writes: f.typed().ok().and_then(written),
            texture: f.get("m_vecTexturesInput").and_then(first_texture),
        };
        let list = |l: List| {
            let parts = system.functions(l).into_iter().filter_map(|e| e.function()).map(part).collect();
            ListView { list: l.key(), name: list_name(l), parts }
        };
        let child = |c: &s2_particle::Child<'_>| ChildView {
            index: c.index,
            name: c.name().unwrap_or_default().to_owned(),
            enabled: !c.get("m_bDisableChild").and_then(|n| n.as_bool()).unwrap_or(false),
            delay: c.delay(),
            end_cap: c.end_cap(),
        };
        Doc {
            path: self.path().to_owned(),
            changes: self.changes(),
            behavior_version: system.behavior_version(),
            lists: List::ALL.map(list).into(),
            children: system.children().iter().map(child).collect(),
            points: self.points(),
            places: self.places(),
        }
    }

    fn points(&self) -> Vec<PointView> {
        let mut out: Vec<PointView> = Vec::new();
        for u in self.file().system().points().unwrap_or_default() {
            let place =
                PlaceView { part: u.function().map(|(l, i)| (l.key(), i)), path: u.path.to_string(), stored: u.stored, is_start: u.configuration().is_some() };
            match out.iter_mut().find(|p| p.point == u.point) {
                Some(p) => p.places.push(place),
                None => out.push(PointView { point: u.point, code: code_point(u.point), places: vec![place] }),
            }
        }
        out.sort_by_key(|p| p.point);
        out
    }

    /// Every setting of what `at` leads to, those at their default too. An empty path is the part, child or emitter itself.
    pub fn fields(&self, at: &At) -> Result<Vec<FieldView>, Refusal> {
        let top = at.on == On::System && at.path.is_empty();
        let mut out = look(self.file(), at, |o| views(o.as_ref(), |name| top && (name == "m_Children" || name == VERSION || List::from_key(name).is_some())))?;
        let Some((Step::Field(name), above)) = at.path.split_last() else { return Ok(out) };
        let own = look(self.file(), &At { on: at.on.clone(), path: above.to_vec() }, |o| defaults_inside(o.class().name, name))?;
        for f in out.iter_mut().filter(|f| f.state == ValueState::Default) {
            if let Some((_, value)) = own.iter().find(|(k, _)| *k == f.field) {
                f.value = Some(value.clone());
            }
        }
        Ok(out)
    }
}

/// What a part starts the settings inside its setting `name` with: that can differ from what their own class does.
fn defaults_inside(class: &str, name: &str) -> Vec<(&'static str, Field)> {
    let Some((owner, field)) = schema().field(class, name) else { return Vec::new() };
    let Type::Class(inside) = field.ty else { return Vec::new() };
    let Some((node, _)) = default_node(owner, field) else { return Vec::new() };
    let Val::Object(members) = &node.value else { return Vec::new() };
    let one = |(k, n): &(String, Node)| {
        let (_, f) = schema().field(inside, k)?;
        Some((f.name, Field::of(&Value::read(f.ty, n.into()).ok()?)?))
    };
    members.iter().filter_map(one).collect()
}

/// Every setting of an object but those `left_out` names.
pub(crate) fn views(o: ObjectRef<'_>, left_out: impl Fn(&str) -> bool) -> Vec<FieldView> {
    let mut out: Vec<FieldView> = Vec::new();
    for (owner, f) in schema().fields(o.class().name) {
        if left_out(f.name) || out.iter().any(|x| x.field == f.name) {
            continue;
        }
        let (state, value) = match o.effective(f.name) {
            Ok(Effective::Stored(v)) => (ValueState::Stored, Field::of(&v)),
            Ok(Effective::Default(v, _)) => (ValueState::Default, Field::of(&v)),
            Ok(Effective::Unknown) => match crate::defaults::own(owner.name, f.name, f.ty) {
                Some(value) => (ValueState::Default, Some(value)),
                None => (ValueState::Unknown, None),
            },
            Err(_) => (ValueState::Unreadable, None),
        };
        // Stored as something this version has no form for.
        let state = if value.is_none() && state != ValueState::Unknown { ValueState::Unreadable } else { state };
        let items = if let Type::Vec(item) = f.ty { Some(takes(*item)) } else { None };
        out.push(FieldView {
            field: f.name,
            name: field_name(f.name),
            takes: takes(f.ty),
            items,
            ending: f.ty.resource_extension(),
            per_particle: per_particle(f.ty),
            state,
            value,
            choices: choices(f.ty),
        });
    }
    out
}
