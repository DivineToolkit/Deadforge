//! Why a step was not made, in words for a creator.

use std::fmt;

use s2_kv3::Path;
use s2_particle::schema::Type;
use s2_particle::typed::ValueError;
use s2_particle::validate::{EffectRule, Problem, Rule};
use s2_particle::{Format, List, ParticleFile};
use serde::Serialize;

/// Nothing was changed, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    /// What was not done and why.
    pub said: String,
    /// The technical message, for a report.
    pub detail: Option<String>,
    /// The page shows another state of the effect than there is: it should open it again.
    pub reopen: bool,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.said)
    }
}

impl std::error::Error for Refusal {}

/// The reason alone; what was not done goes before it.
#[derive(Debug)]
pub(crate) struct Why {
    said: String,
    detail: Option<String>,
    reopen: bool,
}

impl Why {
    pub fn plain(said: impl Into<String>) -> Why {
        Why { said: said.into(), detail: None, reopen: false }
    }

    pub fn detailed(said: impl Into<String>, detail: impl fmt::Display) -> Why {
        Why { said: said.into(), detail: Some(detail.to_string()), reopen: false }
    }

    pub fn stale(detail: impl fmt::Display) -> Why {
        let said = "The effect is no longer as this page shows it. Open it again and repeat the change.";
        Why { said: said.into(), detail: Some(detail.to_string()), reopen: true }
    }

    /// `ty`: what the field holds.
    pub fn value(e: &ValueError, ty: Option<Type>, file: &ParticleFile) -> Why {
        use ValueError as E;
        let said = match e {
            E::OutOfRange { what: "control point", .. } => "The game has control points 0 to 63.".into(),
            E::OutOfRange { .. } | E::WrongType { .. } | E::Shape { .. } => ty.map_or("The game cannot hold this value there.".into(), holds),
            E::UnknownEnumName { .. } | E::UnknownEnumValue { .. } => "The game does not know this choice. Pick one from the list.".into(),
            E::UnknownClass(_) => UNKNOWN_PART.into(),
            E::WrongList { class, .. } => wrong_list(class),
            E::WrongClass { class, .. } => format!("{} does not belong there.", quoted(class)),
            E::VersionGate { .. } => OLD.into(),
            E::NotGpu(_) => GPU.into(),
            E::Unflagged(_) => UNFLAGGED.into(),
            E::TooDeep => NESTED.into(),
            E::UnknownDefault { .. } => "We do not know what the game uses here when nothing is set. Set a value to be sure.".into(),
            E::PointsStay(uses) => {
                let at = uses.first();
                let class = at.and_then(|u| u.function()).and_then(|(l, i)| class_at(file, l, i)).map_or("the effect itself".into(), |c| quoted(&c));
                let point = at.map_or(0, |u| u.point);
                format!("Control point {point} cannot get this number: {class} always uses it, or uses it as one of several in a row.")
            }
            E::PointsMerge(a, b, to) => format!("The effect uses both control point {a} and {b}, and both would become {to}."),
            E::PointTwice(point, a, b) => format!("Control point {point} cannot become both {a} and {b}."),
            E::VersionMeaning { .. } => MEANING.into(),
            E::Unwritable(_) => "It holds something that no effect file can store.".into(),
            E::Refused(p) => return Why::problem(p, file),
            E::NoFunction { .. } | E::NotAnObject(_) | E::UnknownField { .. } | E::NoItem { .. } => return Why::stale(e),
            _ => "The game would not accept this there.".into(),
        };
        Why::detailed(said, e)
    }

    /// Something the game would refuse in the changed file.
    pub fn problem(p: &Problem, file: &ParticleFile) -> Why {
        let class = p.function().and_then(|(l, i)| class_at(file, l, i));
        let said = match p.rule {
            // Nothing else is known of such a file.
            _ if matches!(file.format(), Format::Unknown(_)) => NEWER.into(),
            Rule::UnknownClass => UNKNOWN_PART.into(),
            Rule::WrongList => class.as_deref().map_or("A part would stand under the wrong heading.".into(), wrong_list),
            Rule::VersionGate => OLD.into(),
            Rule::NotGpu => GPU.into(),
            Rule::Unflagged => UNFLAGGED.into(),
            Rule::TooDeep => NESTED.into(),
            Rule::Unconvertible | Rule::Conversion => TOO_OLD.into(),
            Rule::ControlPoint => "The game has control points 0 to 63.".into(),
            Rule::Misread => "The game would read this value differently from what is stored.".into(),
            _ => "The game would not accept the effect.".into(),
        };
        Why::detailed(said, p)
    }

    /// Something wrong between the files of the effect.
    pub fn effect(rule: &EffectRule, path: &Path) -> Why {
        let said = match rule {
            EffectRule::Missing { name } => missing(name),
            EffectRule::Unreadable { name, .. } => format!("“{}” is damaged and cannot be read.", file_name(name)),
            EffectRule::Loop { files } => {
                let mut names: Vec<_> = files.iter().map(|f| format!("“{}”", file_name(f))).collect();
                names.extend(names.first().cloned());
                format!("The effect would start itself: {}. The game crashes on that.", names.join(" starts "))
            }
            EffectRule::TooDeep { .. } => "There would be too many effects inside each other. The game's own go 5 deep.".into(),
            _ => "The game would not accept the effect.".into(),
        };
        Why::detailed(said, format_args!("{path}: {rule:?}"))
    }

    /// `lead` says what was not done.
    pub fn refuse(self, lead: &str) -> Refusal {
        Refusal { said: format!("{lead} {}", self.said), detail: self.detail, reopen: self.reopen }
    }
}

pub(crate) const NEWER: &str = "It was made for a newer version of the game than this version of Deadforge knows.";
pub(crate) const TOO_OLD: &str = "It is too old for the game.";
const UNKNOWN_PART: &str = "The game does not know this part, so it would not load the effect.";
const OLD: &str = "This effect was made for another version of the game's effects, and the game leaves this part out of it.";
const MEANING: &str = "This part comes from an effect of another version, where it works differently. Here it would not do the same.";
const GPU: &str = "This emitter runs on the graphics card, and the game leaves this part out there.";
const UNFLAGGED: &str = "This file name is not stored as a link to a file, so the game would not load the effect.";
const NESTED: &str = "This is nested too deeply for the game.";

pub(crate) fn missing(name: &str) -> String {
    format!("The effect would need “{name}”, and neither the game nor your mod has it.")
}

/// What a list of parts is to a creator.
pub(crate) fn list_name(list: List) -> &'static str {
    match list {
        List::PreEmission => "Before it starts",
        List::Emitters => "How many",
        List::Initializers => "How it starts",
        List::Operators => "What happens over life",
        List::Forces => "Forces",
        List::Constraints => "Limits",
        List::Renderers => "How it is drawn",
    }
}

fn wrong_list(class: &str) -> String {
    match s2_particle::schema::schema().class(class).and_then(|c| c.list) {
        Some(l) => format!("{} does not belong there. It goes under “{}”.", quoted(class), list_name(l)),
        None => format!("{} cannot be a part of its own.", quoted(class)),
    }
}

/// What a field of a type takes.
fn holds(ty: Type) -> String {
    let what = match ty {
        Type::Bool | Type::Bitfield => "on or off",
        Type::Int32 => "a whole number from -2147483648 to 2147483647",
        Type::UInt32 => "a whole number from 0 to 4294967295",
        Type::UInt16 => "a whole number from 0 to 65535",
        Type::AttributeIndex => "the number of a particle value",
        Type::Float32 => "a number the game can hold",
        Type::Vector | Type::QAngle => "three numbers the game can hold",
        Type::Color => "a colour",
        Type::String | Type::NamedValueRef => "a text without special signs",
        Type::FixedString(n) => return format!("This must be a text of at most {} letters.", n.saturating_sub(1)),
        Type::Resource(_) => "the name of a file",
        Type::Enum(_) => "a choice from the list",
        Type::FloatInput(_) => "a way to decide a number the game can hold",
        Type::VecInput(_) => "a way to decide three numbers the game can hold",
        Type::TransformInput => "a place, such as a control point",
        Type::ModelInput => "a model at a control point",
        Type::Curve => "a curve",
        Type::Gradient => "a gradient",
        Type::Vec(_) => "a list",
        _ => "a group of settings",
    };
    format!("This must be {what}.")
}

fn class_at(file: &ParticleFile, list: List, index: usize) -> Option<String> {
    Some(file.system().functions(list).get(index)?.function()?.class().to_owned())
}

pub(crate) fn quoted(class: &str) -> String {
    format!("“{}”", part_name(class))
}

/// A file's name without its folders and ending.
pub(crate) fn file_name(name: &str) -> &str {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.split_once('.').map_or(file, |(n, _)| n)
}

/// A class as words: `C_OP_RenderSprites` is "Render sprites".
pub fn part_name(class: &str) -> String {
    let bare = ["C_OP_", "C_INIT_"].iter().find_map(|p| class.strip_prefix(p)).unwrap_or(class);
    let words = words(bare);
    let mut c = words.chars();
    c.next().map_or(words.clone(), |f| f.to_uppercase().chain(c).collect())
}

/// A field as words: `m_flRadiusMax` is "radius max".
pub fn field_name(field: &str) -> String {
    const KINDS: [&str; 13] = ["fl", "f", "n", "i", "b", "vec", "v", "h", "str", "ang", "sz", "psz", "e"];
    let bare = field.strip_prefix("m_").unwrap_or(field);
    let kind = bare.find(|c: char| !c.is_ascii_lowercase()).unwrap_or(bare.len());
    let bare = if kind < bare.len() && KINDS.contains(&&bare[..kind]) { &bare[kind..] } else { bare };
    words(bare)
}

/// Words in lower case, but for short forms such as CP.
fn words(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut all = vec![String::new()];
    for (i, x) in c.iter().enumerate() {
        let near = |i: Option<usize>| i.and_then(|i| c.get(i)).copied().unwrap_or(' ');
        let (before, after) = (near(i.checked_sub(1)), near(Some(i + 1)));
        // As in CPs.
        let plural = after == 's' && !near(Some(i + 2)).is_lowercase();
        let starts = x.is_uppercase() && (before.is_lowercase() || before.is_numeric() || (before.is_uppercase() && after.is_lowercase() && !plural));
        if *x == '_' || starts {
            all.push(String::new());
        }
        if let Some(w) = all.last_mut().filter(|_| *x != '_') {
            w.push(*x);
        }
    }
    let short = |w: &str| w.len() > 1 && !w.strip_suffix('s').unwrap_or(w).chars().any(char::is_lowercase);
    let all: Vec<String> = all.into_iter().filter(|w| !w.is_empty()).map(|w| if short(&w) { w } else { w.to_lowercase() }).collect();
    all.join(" ")
}
