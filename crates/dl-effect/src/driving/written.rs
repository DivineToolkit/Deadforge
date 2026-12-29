//! What the game's code writes into the control points of the effects that its data names, as read from the code. The list is in
//! `written.txt`: a line is the class of the data, the field, and each point with what it gets.

use std::collections::HashMap;
use std::sync::LazyLock;

/// What goes into a point.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Gets {
    /// That it is written is known, not what.
    Something,
    /// No code writes it.
    Nothing,
    /// The place of whoever has it: the origin, or an attachment.
    Hero(Option<&'static str>),
    Place(Place),
    Numbers([Number; 3]),
    /// A place so far ahead, turned aside by so many degrees.
    Turned(Number, Number),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// Where the effect happens.
    Here,
    Aimed,
    /// Where the other one stands.
    Other,
}

/// How far what a line says is to be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Told {
    Read,
    /// Worked out from what is round it.
    Maybe,
    /// It changes in play, and this is one case of it.
    Chosen,
}

/// Parts that are added up, each so many times.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Number(pub Vec<(f32, Base)>);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Base {
    One,
    /// A number of the ability.
    Property(&'static str),
    /// A number of the data that names the effect.
    Data(&'static str),
    /// How long the modifier lasts.
    Time,
    /// The radius of the aura.
    Radius,
}

impl std::fmt::Display for Number {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, (times, base)) in self.0.iter().enumerate() {
            f.write_str(if i > 0 { " plus " } else { "" })?;
            match (base, *times) {
                (Base::One, v) => write!(f, "{v}")?,
                (_, 1.0) => {}
                (_, -1.0) => f.write_str("minus ")?,
                (_, v) => write!(f, "{v} times ")?,
            }
            match base {
                Base::One => {}
                Base::Property(name) => write!(f, "{name} of the ability")?,
                Base::Data(name) => write!(f, "{name} of its data")?,
                Base::Time => f.write_str("how long it lasts")?,
                Base::Radius => f.write_str("the radius of the aura")?,
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub points: Vec<(i64, Gets, Told)>,
    /// Every writer was followed: a point that is not here is written by nobody.
    pub closed: bool,
    /// The habit of its kind holds for the points that are not here.
    pub habit: bool,
}

static ALL: LazyLock<HashMap<&str, Row>> = LazyLock::new(|| include_str!("written.txt").lines().filter_map(line).collect());

/// By the class and the field, as the line has them.
fn line(l: &'static str) -> Option<(&'static str, Row)> {
    let of = l.match_indices(' ').nth(1).map_or(l, |(end, _)| &l[..end]);
    (!l.starts_with('#')).then_some((of, points(l[of.len()..].trim_end())?))
}

/// The points of a line, and what its end says of the others.
pub(super) fn points(rest: &'static str) -> Option<Row> {
    let point = |w: &'static str| {
        let (point, gets) = w.split_once('=')?;
        let told = [("maybe:", Told::Maybe), ("chosen:", Told::Chosen)].into_iter().find_map(|(p, told)| Some((gets.strip_prefix(p)?, told)));
        let (gets, told) = told.unwrap_or((gets, Told::Read));
        Some((point.parse().ok()?, gets_of(gets)?, told))
    };
    let (points, closed, habit) = match (rest.strip_suffix(" ..."), rest.strip_suffix(" +")) {
        (Some(points), _) => (points, false, false),
        (_, Some(points)) => (points, false, true),
        _ => (rest, true, false),
    };
    let points = points.split_whitespace().map(point).collect::<Option<_>>()?;
    Some(Row { points, closed, habit })
}

fn gets_of(s: &'static str) -> Option<Gets> {
    match s {
        "?" => return Some(Gets::Something),
        "none" => return Some(Gets::Nothing),
        "here" => return Some(Gets::Place(Place::Here)),
        "aim" => return Some(Gets::Place(Place::Aimed)),
        "other" => return Some(Gets::Place(Place::Other)),
        "me" => return Some(Gets::Hero(None)),
        _ => {}
    }
    if let Some(at) = s.strip_prefix("me@") {
        return Some(Gets::Hero(Some(at)));
    }
    if let Some((far, aside)) = s.strip_prefix("turned(").and_then(|s| s.strip_suffix(')')?.split_once(',')) {
        return Some(Gets::Turned(number(far)?, number(aside)?));
    }
    let all: Vec<Number> = s.split(',').map(number).collect::<Option<_>>()?;
    Some(Gets::Numbers(all.try_into().ok()?))
}

/// "P:Width*0.5+P:More", "-time", "12".
fn number(s: &'static str) -> Option<Number> {
    s.split('+').map(part).collect::<Option<_>>().map(Number)
}

fn part(s: &'static str) -> Option<(f32, Base)> {
    if let Ok(v) = s.parse() {
        return Some((v, Base::One));
    }
    let (sign, s) = s.strip_prefix('-').map_or((1.0, s), |s| (-1.0, s));
    let (s, times) = s.split_once('*').map_or(Some((s, 1.0)), |(s, n)| Some((s, n.parse::<f32>().ok()?)))?;
    let base = match s {
        "time" => Base::Time,
        "radius" => Base::Radius,
        _ => s.strip_prefix("P:").map(Base::Property).or_else(|| s.strip_prefix("d:").map(Base::Data))?,
    };
    Some((sign * times, base))
}

/// For the effect that `field` of data of this class names; `None` when that code was not read. `hangs`: a configuration places it.
pub(super) fn row(class: &str, field: &str, hangs: bool) -> Option<Row> {
    let none = || Row { points: Vec::new(), closed: true, habit: false };
    let of = |class: &str, field: &str| ALL.get(format!("{class} {field}").as_str()).cloned();
    match field {
        // One function starts them, and most modifiers add nothing to it.
        "m_strParticleEffect" | "m_strParticleStatusEffect" => of(class, "*").or_else(|| class.starts_with("modifier_").then(none)),
        "m_szBulletTravelTracerParticle" | "m_szMuzzleFlashEffectName" | "m_particle" | PLACED => of(class, field).or_else(|| of("*", field)),
        // One function starts it, places it unless a configuration does, and then asks the ability.
        "m_previewParticle" => {
            let own = of(class, field).unwrap_or_else(none);
            let mut row = of("*", field).filter(|_| !hangs).unwrap_or_else(none);
            row.points.retain(|(p, ..)| !own.points.iter().any(|(o, ..)| o == p));
            row.points.extend(own.points);
            Some(row)
        }
        _ => of(class, field),
    }
}

/// The preview of an ability that places something.
pub(super) const PLACED: &str = "m_deploymentInfo.m_previewParticle";

#[cfg(test)]
mod tests {
    use super::*;

    fn is(v: f32) -> Number {
        Number(vec![(v, Base::One)])
    }
    fn once(base: Base) -> Number {
        Number(vec![(1.0, base)])
    }

    #[test]
    fn every_line_is_understood() {
        let lines = include_str!("written.txt").lines().filter(|l| !l.starts_with('#'));
        for l in lines.clone() {
            assert!(line(l).is_some(), "{l}");
        }
        let is_guess = |r: &Row| !r.points.is_empty() && r.points.iter().all(|(.., told)| *told == Told::Maybe);
        assert!(!lines.clone().filter_map(line).any(|(_, r)| r.closed && is_guess(&r)), "one of which nothing was read says nothing of the others");
        assert_eq!(ALL.len(), lines.count(), "each once");
        assert_eq!(gets_of("me@hand"), Some(Gets::Hero(Some("hand"))));
        let three = [once(Base::Property("Radius")), once(Base::Time), is(-0.5)];
        assert_eq!(gets_of("P:Radius,time,-0.5"), Some(Gets::Numbers(three)));
        assert_eq!([gets_of("P:Radius"), gets_of("nowhere"), gets_of("mean")], [None, None, None]);
    }

    #[test]
    fn numbers_add_up_and_say_so() {
        let of = |s| number(s).unwrap();
        assert_eq!(of("P:Lasts+P:More*0.5"), Number(vec![(1.0, Base::Property("Lasts")), (0.5, Base::Property("More"))]));
        assert_eq!(of("-d:m_flWide").0, [(-1.0, Base::Data("m_flWide"))]);
        assert_eq!(of("P:Lasts+P:More*0.5").to_string(), "Lasts of the ability plus 0.5 times More of the ability");
        assert_eq!([of("-P:Wide").to_string(), of("12").to_string()], ["minus Wide of the ability", "12"]);
    }

    #[test]
    fn a_line_says_how_sure_it_is() {
        let of = |s| line(s).unwrap().1;
        let r = of("a m_B 1=maybe:none 2=chosen:aim 3=turned(P:Far,P:Wide*0.5)");
        assert!(r.closed && !r.habit);
        assert_eq!(r.points[..2], [(1, Gets::Nothing, Told::Maybe), (2, Gets::Place(Place::Aimed), Told::Chosen)]);
        assert!(matches!(&r.points[2], (3, Gets::Turned(..), Told::Read)));
        assert_eq!([of("a m_B 1=? ..."), of("a m_B 1=? +")].map(|r| (r.closed, r.habit, r.points.len())), [(false, false, 1), (false, true, 1)]);
    }

    #[test]
    fn a_modifier_adds_only_what_its_own_code_does() {
        assert!(row("modifier_without_code", "m_strParticleEffect", false).is_some_and(|r| r.closed && r.points.is_empty()));
        let root = row("modifier_citadel_root", "m_strParticleEffect", false).unwrap();
        assert_eq!(root.points[1], (1, Gets::Numbers([once(Base::Time), is(0.0), is(0.0)]), Told::Read));
        assert_eq!(row("something", "m_Other", false), None);
    }

    #[test]
    fn a_preview_is_placed_by_its_configuration_or_the_code() {
        let points = |class, hangs| row(class, "m_previewParticle", hangs).filter(|r| r.closed).unwrap().points.iter().map(|p| p.0).collect::<Vec<_>>();
        assert_eq!([points("some_ability", false), points("some_ability", true)], [vec![0, 1], vec![]]);
        assert_eq!([points("citadel_ability_void_sphere", false), points("citadel_ability_void_sphere", true)], [vec![0, 1, 2], vec![2]]);
        let hand = row("citadel_ability_chrono_swap", "m_previewParticle", false).unwrap();
        assert!(hand.points.contains(&(0, Gets::Hero(Some("Palm_L")), Told::Read)) && hand.points.len() == 2);
    }
}
