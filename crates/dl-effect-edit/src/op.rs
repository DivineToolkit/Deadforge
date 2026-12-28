//! The changes a step is made of.

use base64::{engine::general_purpose::STANDARD, Engine as _};
use s2_kv3::{same_values, NodeRef, Val};
use s2_particle::schema::{schema, Type};
use s2_particle::typed::{default_node, FloatMap, FloatSource, ObjectMut, ObjectRef, Part, Value, ValueError};
use s2_particle::{List, ParticleFile};
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

use crate::field::Field;
use crate::refusal::{field_name, file_name, part_name, quoted, Refusal, Why};
use crate::session::{read, Bytes, Starts};

const OFF: &str = "m_bDisableOperator";
/// The version of the rules an effect is read by.
pub(crate) const VERSION: &str = "m_nBehaviorVersion";
const CHILD_OFF: &str = "m_bDisableChild";
const CHILDREN: &str = "m_Children";
/// Where points start, by the names of whole sets.
const STARTS: &str = "m_controlPointConfigurations";
const DRIVERS: &str = "m_drivers";
const NO_SETTING: &str = "parts and children are changed one by one, not as a setting";

/// What a change is made to. Class and name say which part or child the page means: at another place now, it is not touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum On {
    /// The emitter's own settings.
    System,
    Part {
        #[serde(with = "list_key")]
        list: List,
        index: usize,
        class: String,
    },
    Child {
        index: usize,
        name: String,
    },
}

/// One step into nested settings: a field, or an item of a list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Step {
    Item(usize),
    Field(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct At {
    #[serde(flatten)]
    pub on: On,
    pub path: Vec<Step>,
}

/// A part, child or list item as stored; goes as text.
#[derive(Debug, Clone, PartialEq)]
pub struct PartData(pub Part);

/// The setting of a child that names its file.
const CHILD_FILE: &str = "m_ChildRef";

/// Positions are those when the change is made: after the ones before it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Set {
        at: At,
        value: Field,
    },
    /// Takes the stored value out, so the game uses its own default.
    Reset {
        at: At,
    },
    /// The engine's own switch of a part or child.
    Turn {
        target: On,
        enabled: bool,
    },
    /// Puts in a whole part; past the end is the end.
    Insert {
        #[serde(with = "list_key")]
        list: List,
        index: usize,
        part: PartData,
    },
    InsertChild {
        index: usize,
        child: PartData,
    },
    /// Starts another effect with this one.
    AddChild {
        index: usize,
        name: String,
    },
    /// Copies a part or child to the place after it.
    Duplicate {
        target: On,
    },
    Remove {
        target: On,
    },
    Move {
        target: On,
        to: usize,
    },
    /// Adds an item to the list at `at`: an empty one without `item`.
    AddItem {
        at: At,
        index: usize,
        item: Option<PartData>,
    },
    RemoveItem {
        at: At,
        index: usize,
    },
    MoveItem {
        at: At,
        index: usize,
        to: usize,
    },
    /// Gives control points other numbers, all at once: old and new.
    Renumber {
        points: Vec<(i64, i64)>,
    },
    /// Puts another effect in the place of the whole file; `name` is what it was called.
    Replace {
        name: String,
        file: WholeFile,
    },
}

/// The file of an effect; goes as text.
#[derive(Debug, Clone, PartialEq)]
pub struct WholeFile(pub Bytes);

/// What was stored before a value was changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Original {
    /// Nothing: the game used its default.
    Unset,
    Stored {
        value: Box<Field>,
    },
    /// Something this version cannot show.
    Unreadable,
}

/// A change that was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    #[serde(flatten)]
    pub op: Op,
    /// For a changed value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<Original>,
    /// The class of a part that was put in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_class: Option<String>,
}

impl Change {
    pub(crate) fn new(op: Op, was: Option<Original>) -> Change {
        let part_class = match &op {
            Op::Insert { part, .. } => Some(part.0.class().name.to_owned()),
            _ => None,
        };
        Change { op, was, part_class }
    }
}

mod list_key {
    use super::*;

    pub fn serialize<S: Serializer>(l: &List, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(l.key())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<List, D::Error> {
        let key = String::deserialize(d)?;
        List::from_key(&key).ok_or_else(|| de::Error::custom(format!("{key} is no list of parts")))
    }
}

impl Serialize for PartData {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let bytes = self.0.to_bytes().map_err(serde::ser::Error::custom)?;
        s.serialize_str(&STANDARD.encode(bytes))
    }
}

impl<'de> Deserialize<'de> for PartData {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let bytes = STANDARD.decode(String::deserialize(d)?).map_err(de::Error::custom)?;
        Part::from_bytes(&bytes).map(PartData).map_err(|e| de::Error::custom(format_args!("What was to be put in is no part of an effect: {e}")))
    }
}

impl Serialize for WholeFile {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for WholeFile {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        STANDARD.decode(String::deserialize(d)?).map(|b| WholeFile(b.into())).map_err(de::Error::custom)
    }
}

impl PartData {
    pub(crate) fn name(&self) -> String {
        let class = match &self.0.node().value {
            Val::Object(m) => m.iter().find(|(k, _)| k == "_class").and_then(|(_, n)| NodeRef::from(n).as_str().map(part_name)),
            _ => None,
        };
        class.unwrap_or_else(|| "The part".into())
    }
}

/// An error and the type of the field it is about.
struct Fault(ValueError, Option<Type>);

impl From<ValueError> for Fault {
    fn from(e: ValueError) -> Self {
        Fault(e, None)
    }
}

/// Runs `f` on the object a path leads to. An embedded object that is not stored is stored as its default first.
fn within<R>(o: &mut ObjectMut<'_>, path: &[Step], f: impl FnOnce(&mut ObjectMut<'_>) -> Result<R, Fault>) -> Result<R, Fault> {
    match path {
        [] => f(o),
        [Step::Field(k), Step::Item(i), rest @ ..] => within(&mut o.item(k, *i)?, rest, f),
        [Step::Field(k), rest @ ..] => within(&mut o.object(k)?, rest, f),
        [Step::Item(i), ..] => Err(ValueError::NotAnObject(format!("[{i}]")).into()),
    }
}

/// Whether every object on the way `path` is stored.
pub(crate) fn leads(o: &ObjectRef<'_>, path: &[Step]) -> bool {
    match path {
        [] => true,
        [Step::Field(k), Step::Item(i), rest @ ..] => o.objects(k).is_ok_and(|l| l.get(*i).is_some_and(|o| leads(o, rest))),
        [Step::Field(k), rest @ ..] => o.field(k).is_ok_and(|f| f.node.is_some()) && o.object(k).is_ok_and(|o| leads(&o, rest)),
        [Step::Item(_), ..] => false,
    }
}

const BOLT: &str = "C_OP_LightningSnapshotGenerator";
pub(crate) const PATH: &str = "m_PathParams";
const PATH_END: &str = "m_nEndControlPointNumber";
/// Where lightning without a path ends.
pub(crate) const END: Field = Field::Int { value: 1 };

/// Whether a setting lies in the path of a part. Unset there is not what holds without a path.
pub(crate) fn is_in_path(at: &At) -> bool {
    matches!(at.path.as_slice(), [Step::Field(k), _, ..] if k == PATH)
}

/// Whether it is the end of a bolt.
pub(crate) fn is_end(at: &At) -> bool {
    matches!((&at.on, at.path.as_slice()), (On::Part { class, .. }, [Step::Field(k), Step::Field(e)]) if class == BOLT && k == PATH && e == PATH_END)
}

/// Takes away the path of lightning that says only what holds without one.
fn without_said(o: &mut ObjectMut<'_>) -> Result<(), ValueError> {
    let Some((owner, field)) = schema().field(o.class().name, PATH).filter(|(c, _)| c.name == BOLT) else { return Ok(()) };
    let same = o.as_ref().field(PATH)?.node.zip(default_node(owner, field)).is_some_and(|(n, (d, _))| same_values(n, &d));
    if same {
        o.reset(PATH)?;
    }
    Ok(())
}

fn drop_said(file: &mut ParticleFile, on: &On, above: &[Step]) -> Result<(), Why> {
    if !matches!((on, above), (On::Part { .. }, [Step::Field(k), ..]) if k == PATH) {
        return Ok(());
    }
    on_object(file, on, &[], |o| Ok(without_said(o)?))
}

/// The parts and children have changes of their own.
fn is_own_list(on: &On, path: &[Step]) -> bool {
    matches!((on, path), (On::System, [Step::Field(k), ..]) if k == CHILDREN || List::from_key(k).is_some())
}

/// Runs `f` on the object `path` leads to in what `on` names.
fn on_object<R>(file: &mut ParticleFile, on: &On, path: &[Step], f: impl FnOnce(&mut ObjectMut<'_>) -> Result<R, Fault>) -> Result<R, Why> {
    on.check(file)?;
    if is_own_list(on, path) {
        return Err(Why::stale(NO_SETTING));
    }
    let object = match on {
        On::System => file.definition_mut(),
        On::Part { list, index, .. } => file.function_mut(*list, *index),
        On::Child { index, .. } => file.child_mut(*index),
    };
    let r = object.map_err(Fault::from).and_then(|mut o| within(&mut o, path, f));
    r.map_err(|Fault(e, ty)| Why::value(&e, ty, file))
}

/// Gives `f` the object at a place, to look at.
pub(crate) fn look<R>(file: &ParticleFile, at: &At, f: impl FnOnce(&ObjectMut<'_>) -> R) -> Result<R, Refusal> {
    let mut copy = file.clone();
    on_object(&mut copy, &at.on, &at.path, |o| Ok(f(o))).map_err(|w| w.refuse("These settings cannot be shown."))
}

/// Whether the game can hold every number: it keeps 32 bits.
fn holds(n: NodeRef<'_>) -> bool {
    match n.value {
        Val::Double(d) => (*d as f32).is_finite(),
        Val::Float(f) => f.is_finite(),
        Val::Object(m) => m.iter().all(|(_, n)| holds(n.into())),
        _ => n.items().all(holds),
    }
}

fn original(o: &ObjectMut<'_>, field: &str) -> Original {
    match o.as_ref().get(field) {
        Ok(None) => Original::Unset,
        Ok(Some(v)) => Field::of(&v).map_or(Original::Unreadable, |value| Original::Stored { value: value.into() }),
        Err(_) => Original::Unreadable,
    }
}

fn set(o: &mut ObjectMut<'_>, name: &str, value: &Field) -> Result<Original, Fault> {
    let class = o.class().name;
    let (_, field) = schema().field(class, name).ok_or_else(|| ValueError::UnknownField { class, field: name.to_owned() })?;
    let typed = |e| Fault(e, Some(field.ty));
    let was = original(o, name);
    let v = value.value(field.ty).map_err(typed)?;
    o.set(name, &v).map_err(typed)?;
    let now = o.as_ref();
    let reads = now.effective(name).map_err(typed)?.value() == Some(&v);
    if !reads || !now.field(name)?.node.is_none_or(holds) {
        return Err(typed(ValueError::OutOfRange { what: field.name, value: format!("{v:?}") }));
    }
    Ok(was)
}

impl On {
    /// Refuses when there is another part or child there now.
    pub(crate) fn check(&self, file: &ParticleFile) -> Result<(), Why> {
        let system = file.system();
        let (there, meant) = match self {
            On::System => return Ok(()),
            On::Part { list, index, class } => (system.functions(*list).get(*index).and_then(|e| e.function()).map(|f| f.class().to_owned()), class),
            On::Child { index, name } => (system.children().get(*index).map(|c| c.name().unwrap_or_default().to_owned()), name),
        };
        if there.as_ref() == Some(meant) {
            return Ok(());
        }
        Err(Why::stale(format_args!("{self:?} is {}", there.as_deref().unwrap_or("not there"))))
    }

    fn name(&self) -> String {
        match self {
            On::System => "the emitter".into(),
            On::Part { class, .. } => quoted(class),
            On::Child { name, .. } if name.is_empty() => "an emitter without a file".into(),
            On::Child { name, .. } => format!("“{}”", file_name(name)),
        }
    }
}

impl At {
    /// The setting `name` of what this leads to.
    pub(crate) fn then(&self, name: &str) -> At {
        At { on: self.on.clone(), path: self.path.iter().cloned().chain([Step::Field(name.to_owned())]).collect() }
    }

    fn split(&self) -> Result<(&[Step], &str), Why> {
        if is_own_list(&self.on, &self.path) {
            return Err(Why::stale(NO_SETTING));
        }
        match self.path.split_last() {
            Some((Step::Field(name), [])) if self.on == On::System && name == VERSION => Err(Why::plain(
                "It tells the game by which rules to read everything in this effect. With another number the same settings would do something else.",
            )),
            Some((Step::Field(name), above)) => Ok((above, name)),
            _ => Err(Why::stale("the path ends in no field")),
        }
    }

    /// The field in words, and where it is.
    fn name(&self) -> String {
        let field = self.path.iter().rev().find_map(|s| match s {
            Step::Field(f) => Some(field_name(f)),
            Step::Item(_) => None,
        });
        format!("“{}” of {}", field.unwrap_or_default(), self.on.name())
    }
}

impl Op {
    /// Lets the child at `index`, which starts `from` now, start `to`.
    pub fn repoint(index: usize, from: &str, to: &str) -> Op {
        let at = At { on: On::Child { index, name: from.to_owned() }, path: vec![Step::Field(CHILD_FILE.into())] };
        Op::Set { at, value: Field::File { name: to.trim_end_matches("_c").to_owned() } }
    }

    /// What was not done, when it is refused.
    pub(crate) fn lead(&self) -> String {
        match self {
            Op::Set { at, .. } | Op::Reset { at } => format!("The {} was not changed.", at.name()),
            Op::Turn { target, enabled } => format!("{} was not turned {}.", capital(&target.name()), if *enabled { "on" } else { "off" }),
            Op::Insert { part, .. } => format!("“{}” was not added.", part.name()),
            Op::InsertChild { .. } => "The emitter was not added.".into(),
            Op::AddChild { name, .. } => format!("“{}” was not added.", file_name(name)),
            Op::Duplicate { target } => format!("{} was not copied.", capital(&target.name())),
            Op::Remove { target } => format!("{} was not removed.", capital(&target.name())),
            Op::Move { target, .. } => format!("{} was not moved.", capital(&target.name())),
            Op::AddItem { at, .. } => format!("Nothing was added to the {}.", at.name()),
            Op::RemoveItem { at, .. } => format!("Nothing was removed from the {}.", at.name()),
            Op::MoveItem { at, .. } => format!("Nothing was moved in the {}.", at.name()),
            Op::Renumber { .. } => "The control points kept their numbers.".into(),
            Op::Replace { name, .. } => format!("“{}” was not put here.", file_name(name)),
        }
    }

    /// The value it changes, when it changes one.
    pub(crate) fn value_at(&self) -> Option<(&On, &[Step])> {
        match self {
            Op::Set { at, .. } | Op::Reset { at } => Some((&at.on, &at.path)),
            Op::Turn { target, .. } => Some((target, &[])),
            _ => None,
        }
    }

    /// Whether it leads back to what was there.
    pub(crate) fn restores(&self, was: &Original) -> bool {
        match self {
            Op::Set { value, .. } => matches!(was, Original::Stored { value: old } if **old == *value),
            Op::Reset { .. } => *was == Original::Unset,
            Op::Turn { enabled, .. } => *enabled != (matches!(was, Original::Stored { value } if **value == Field::Bool { on: true })),
            _ => false,
        }
    }

    /// Makes the change. After a refusal `file` may be half changed: work on a copy.
    pub(crate) fn apply(&self, file: &mut ParticleFile, starts: Starts) -> Result<Option<Original>, Refusal> {
        self.run(file, starts).map_err(|w| w.refuse(&self.lead()))
    }

    fn run(&self, file: &mut ParticleFile, starts: Starts) -> Result<Option<Original>, Why> {
        let value = |file: &ParticleFile, e: ValueError| Why::value(&e, None, file);
        match self {
            Op::Set { at, value } => {
                let (above, name) = at.split()?;
                if name == "m_nMaxParticles" && matches!(value, Field::Int { value } if *value < 0) {
                    return Err(Why::plain("There cannot be fewer than 0 particles."));
                }
                let was = on_object(file, &at.on, above, |o| set(o, name, value))?;
                drop_said(file, &at.on, above)?;
                return Ok(Some(was));
            }
            Op::Reset { at } => {
                let (above, name) = at.split()?;
                let reset = |o: &mut ObjectMut<'_>| {
                    let was = original(o, name);
                    o.reset(name)?;
                    Ok(was)
                };
                let mut before = file.clone();
                let was = on_object(file, &at.on, above, reset)?;
                let is_there = on_object(&mut before, &at.on, &[], |o| Ok(leads(&o.as_ref(), above)))?;
                if was == Original::Unset || !is_there {
                    // The objects on the way may have been stored to get there.
                    *file = before;
                    return Ok(Some(Original::Unset));
                }
                drop_said(file, &at.on, above)?;
                return Ok(Some(was));
            }
            Op::Turn { target, enabled } => {
                let field = match target {
                    On::System => return Err(Why::stale("an emitter has no switch of its own")),
                    On::Part { .. } => OFF,
                    On::Child { .. } => CHILD_OFF,
                };
                return on_object(file, target, &[], |o| set(o, field, &Field::Bool { on: !enabled })).map(Some);
            }
            Op::Insert { list, index, part } => file.insert_part(*list, *index, &part.0).map(drop).map_err(|e| value(file, e))?,
            Op::InsertChild { index, child } => file.insert_child(*index, &child.0).map(drop).map_err(|e| value(file, e))?,
            Op::AddChild { index, name } => {
                let name = name.trim_end_matches("_c");
                if !name.ends_with(".vpcf") {
                    return Err(Why::plain("It is no effect file."));
                }
                file.add_child(*index, name).map(drop).map_err(|e| value(file, e))?;
            }
            Op::Duplicate { target } => {
                target.check(file)?;
                match target {
                    On::System => return Err(Why::stale("no part to copy")),
                    On::Part { list, index, .. } => file.duplicate_function(*list, *index).map(drop),
                    On::Child { index, .. } => {
                        let child = file.child_mut(*index).map(|c| c.as_ref().part());
                        child.and_then(|c| file.insert_child(index.saturating_add(1), &c)).map(drop)
                    }
                }
                .map_err(|e| value(file, e))?;
            }
            Op::Remove { target } => {
                target.check(file)?;
                match target {
                    On::System => return Err(Why::stale("no part to remove")),
                    On::Part { list, index, .. } => file.remove_function(*list, *index),
                    On::Child { index, .. } => file.remove_child(*index),
                }
                .map_err(|e| value(file, e))?;
            }
            Op::Move { target, to } => {
                target.check(file)?;
                match target {
                    On::System => return Err(Why::stale("no part to move")),
                    On::Part { list, index, .. } => file.move_function(*list, *index, *to),
                    On::Child { index, .. } => file.move_child(*index, *to),
                }
                .map_err(|e| value(file, e))?;
            }
            Op::AddItem { at, index, item } => {
                let (above, name) = at.split()?;
                let add = |o: &mut ObjectMut<'_>| {
                    match item {
                        Some(p) => o.insert_item(name, *index, &p.0).map(drop)?,
                        None => o.add_item(name, *index).map(drop)?,
                    }
                    Ok(())
                };
                on_object(file, &at.on, above, add)?;
            }
            Op::RemoveItem { at, index } => {
                let (above, name) = at.split()?;
                on_object(file, &at.on, above, |o| Ok(o.remove_item(name, *index)?))?;
            }
            Op::MoveItem { at, index, to } => {
                let (above, name) = at.split()?;
                on_object(file, &at.on, above, |o| Ok(o.move_item(name, *index, *to).map(drop)?))?;
            }
            Op::Renumber { points } => {
                if starts == Starts::ByGame {
                    return Err(Why::plain("The game may start this effect by its own name, and then its code sets the points by their numbers."));
                }
                file.renumber_points(points).map(drop).map_err(|e| value(file, e))?;
            }
            Op::Replace { file: new, .. } => {
                let mut next = read(&new.0)?;
                keep_starts(file, &mut next).map_err(|e| value(file, e))?;
                *file = next;
            }
        }
        Ok(None)
    }
}

/// Gives `new` the start values of points that `old` has, by name: the game's data asks for them, and some effects get
/// every point from there. What only `new` starts with stays.
fn keep_starts(old: &mut ParticleFile, new: &mut ParticleFile) -> Result<(), ValueError> {
    let (old, mut new) = (old.definition_mut()?, new.definition_mut()?);
    let named = |o: &ObjectRef<'_>| o.get("m_name").ok().flatten();
    let point = |o: &ObjectRef<'_>| o.get("m_iControlPoint").ok().flatten().unwrap_or(Value::Int(0));
    type Set = (Option<Value>, Vec<(Value, Part)>);
    let own: Vec<Set> = new
        .as_ref()
        .objects(STARTS)?
        .iter()
        .map(|c| Ok((named(c), c.objects(DRIVERS)?.iter().map(|d| (point(d), d.part())).collect())))
        .collect::<Result<_, ValueError>>()?;
    for (at, was) in old.as_ref().objects(STARTS)?.iter().enumerate() {
        let name = named(was);
        let same = own.iter().position(|(n, _)| *n == name);
        if same.is_some() {
            let now = new.as_ref().objects(STARTS)?.iter().position(|c| named(c) == name);
            now.map_or(Ok(()), |i| new.remove_item(STARTS, i))?;
        }
        let at = new.insert_item(STARTS, at, &was.part())?;
        let taken: Vec<_> = was.objects(DRIVERS)?.iter().map(point).collect();
        let more = same.or(Some(0)).and_then(|i| own.get(i)).into_iter().flat_map(|(_, d)| d).filter(|(p, _)| !taken.contains(p));
        for (_, driver) in more {
            new.item(STARTS, at)?.insert_item(DRIVERS, usize::MAX, driver)?;
        }
    }
    Ok(())
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// The switch of a part or child: whether it is on.
pub(crate) fn is_on(v: Option<Value>) -> bool {
    v != Some(Value::Bool(true))
}

/// How many particles an emitter makes, by its class.
pub(crate) const COUNTS: [(&str, &str); 2] = [("C_OP_InstantaneousEmitter", "m_nParticlesToEmit"), ("C_OP_MaintainEmitter", "m_nParticlesToMaintain")];

/// The file without what a change and its way back may leave: switches that say what holds without them, and the plain
/// number beside a count that does not use it.
pub(crate) fn without_leftovers(mut file: ParticleFile) -> Result<ParticleFile, ValueError> {
    for list in List::ALL {
        for i in 0..file.system().functions(list).len() {
            // One that cannot be read stays as it is.
            let Ok(mut o) = file.function_mut(list, i) else { continue };
            if o.as_ref().get(OFF)? == Some(Value::Bool(false)) {
                o.reset(OFF)?;
            }
            without_said(&mut o)?;
            let Some((_, count)) = COUNTS.iter().find(|(c, _)| *c == o.class().name) else { continue };
            let Some(Value::FloatInput(v)) = o.as_ref().get(count)? else { continue };
            // Of a kind without a typed form only the name would be left.
            if !matches!(v.source, FloatSource::Other(_)) && !matches!(v.map, FloatMap::Other(_)) {
                o.reset(count)?;
                o.set(count, &Value::FloatInput(v))?;
            }
        }
    }
    for i in 0..file.system().children().len() {
        let Ok(mut o) = file.child_mut(i) else { continue };
        if o.as_ref().get(CHILD_OFF)? == Some(Value::Bool(false)) {
            o.reset(CHILD_OFF)?;
        }
    }
    Ok(file)
}

/// Settings that the newer format of a class has inside another: the class, the old name, both new ones, and what the
/// converted file holds for one that was not stored.
const RENAMED: [(&str, &str, [&str; 2], i64); 2] =
    [(BOLT, "m_nCPStartPnt", [PATH, "m_nStartControlPointNumber"], 0), (BOLT, "m_nCPEndPnt", [PATH, PATH_END], 1)];

impl Change {
    /// Points a change of an older format at where the setting is now, as the file itself is converted.
    pub(crate) fn rename_settings(&mut self) {
        let (Op::Set { at, .. } | Op::Reset { at }) = &mut self.op else { return };
        let (On::Part { class, .. }, [Step::Field(name)]) = (&at.on, at.path.as_slice()) else { return };
        let Some((.., to, unset)) = RENAMED.iter().find(|(c, old, ..)| c == class && old == name) else { return };
        at.path = to.iter().map(|k| Step::Field((*k).into())).collect();
        let value = Field::Int { value: *unset };
        if let Op::Reset { at } = &self.op {
            self.op = Op::Set { at: at.clone(), value: value.clone() };
        }
        if self.was == Some(Original::Unset) {
            self.was = Some(Original::Stored { value: value.into() });
        }
    }
}

impl Op {
    /// Whether children after it stand at other places than before.
    pub(crate) fn moves_children(&self, before: &ParticleFile) -> bool {
        let count = before.system().children().len();
        match self {
            Op::AddChild { index, .. } | Op::InsertChild { index, .. } => *index < count,
            Op::Duplicate { target: On::Child { index, .. } } | Op::Remove { target: On::Child { index, .. } } => index + 1 < count,
            Op::Move { target: On::Child { index, .. }, to } => index != to,
            _ => false,
        }
    }
}
