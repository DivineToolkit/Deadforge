//! What the game's code writes into the control points of the effects that its data names, as read from the code. The list is in
//! `written.txt`: a line is the class of the data, the field, and each point with what it gets.

use std::collections::HashMap;
use std::sync::LazyLock;

/// What goes into a point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Gets {
    /// That it is written is known, not what.
    Something,
    /// The place of whoever has it: the origin, or an attachment.
    Hero(Option<&'static str>),
    Numbers([Number; 3]),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Number {
    Is(f32),
    /// A number of the ability.
    Property(&'static str),
    /// How long the modifier lasts.
    Time,
    /// The radius of the aura.
    Radius,
}

impl std::fmt::Display for Number {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Number::Is(v) => write!(f, "{v}"),
            Number::Property(name) => write!(f, "{name} of the ability"),
            Number::Time => f.write_str("how long it lasts"),
            Number::Radius => f.write_str("the radius of the aura"),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub points: Vec<(i64, Gets)>,
    /// Every writer was followed: a point that is not here is written by nobody.
    pub closed: bool,
}

static ALL: LazyLock<HashMap<&str, Row>> = LazyLock::new(|| include_str!("written.txt").lines().filter_map(line).collect());

/// By the class and the field, as the line has them.
fn line(l: &'static str) -> Option<(&'static str, Row)> {
    let of = l.match_indices(' ').nth(1).map_or(l, |(end, _)| &l[..end]);
    let point = |w: &'static str| w.split_once('=').and_then(|(p, gets)| Some((p.parse().ok()?, gets_of(gets)?)));
    let rest = l[of.len()..].trim_end();
    let known = rest.strip_suffix(" ...");
    let points = known.unwrap_or(rest).split_whitespace().map(point).collect::<Option<_>>()?;
    (!l.starts_with('#')).then_some((of, Row { points, closed: known.is_none() }))
}

fn gets_of(s: &'static str) -> Option<Gets> {
    if s == "?" {
        return Some(Gets::Something);
    }
    if let Some(at) = s.strip_prefix("me") {
        return Some(Gets::Hero(at.strip_prefix('@')));
    }
    let number = |s: &'static str| match s {
        "time" => Some(Number::Time),
        "radius" => Some(Number::Radius),
        _ => s.strip_prefix("P:").map(Number::Property).or_else(|| s.parse().ok().map(Number::Is)),
    };
    let all: Vec<Number> = s.split(',').map(number).collect::<Option<_>>()?;
    Some(Gets::Numbers(all.try_into().ok()?))
}

/// For the effect that `field` of data of this class names; `None` when that code was not read.
pub(super) fn row(class: &str, field: &str) -> Option<&'static Row> {
    static NONE: Row = Row { points: Vec::new(), closed: true };
    let of = |class: &str, field: &str| ALL.get(format!("{class} {field}").as_str());
    match field {
        // One function starts them, and most modifiers add nothing to it.
        "m_strParticleEffect" | "m_strParticleStatusEffect" => of(class, "*").or_else(|| class.starts_with("modifier_").then_some(&NONE)),
        "m_szBulletTravelTracerParticle" | "m_szMuzzleFlashEffectName" | "m_particle" => of("*", field),
        _ => of(class, field),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_understood() {
        let lines = include_str!("written.txt").lines().filter(|l| !l.starts_with('#'));
        assert_eq!(lines.clone().filter_map(line).count(), lines.count());
        assert_eq!(gets_of("me@hand"), Some(Gets::Hero(Some("hand"))));
        assert_eq!(gets_of("P:Radius,time,-0.5"), Some(Gets::Numbers([Number::Property("Radius"), Number::Time, Number::Is(-0.5)])));
        assert_eq!([gets_of("P:Radius"), gets_of("here")], [None, None]);
    }

    #[test]
    fn a_modifier_adds_only_what_its_own_code_does() {
        assert!(row("modifier_without_code", "m_strParticleEffect").is_some_and(|r| r.closed && r.points.is_empty()));
        assert_eq!(
            row("modifier_citadel_root", "m_strParticleEffect").unwrap().points[1],
            (1, Gets::Numbers([Number::Time, Number::Is(0.0), Number::Is(0.0)]))
        );
        assert_eq!(row("something", "m_Other"), None);
    }
}
