//! Where the control points of an effect are when it begins, as its file says. Only [`of`] reads that, for the toolkit to
//! take over.

use std::collections::BTreeMap;

use s2_kv3::NodeRef;
use s2_particle::schema::Type;
use s2_particle::typed::Value;
use s2_particle::ParticleFile;

use crate::sim::POINTS;

/// A control point at the begin. There is no hero here: what is attached to one is placed as if it stood at the origin.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Start {
    pub point: usize,
    pub at: [f32; 3],
    /// Pitch, yaw and roll in degrees.
    pub angles: [f32; 3],
    /// What the game attaches it to; `None` for a fixed place.
    pub attach: Option<String>,
}

/// The points `file` places, in the configuration the game uses when an ability names none.
pub(crate) fn of(file: &ParticleFile) -> Vec<Start> {
    let system = file.system();
    let all = || system.get("m_controlPointConfigurations").into_iter().flat_map(|c| c.items());
    let named = |name: &str| all().find(|c| text(*c, "m_name").eq_ignore_ascii_case(name));
    let drivers = named("game").or_else(|| named("preview")).and_then(|c| member(c, "m_drivers"));
    // The last one for a point counts.
    let starts: BTreeMap<usize, Start> = drivers.into_iter().flat_map(|d| d.items()).filter_map(start).map(|s| (s.point, s)).collect();
    starts.into_values().collect()
}

fn start(d: NodeRef<'_>) -> Option<Start> {
    let point = member(d, "m_iControlPoint").map_or(Some(0), |n| usize::try_from(n.as_i64()?).ok())?;
    let vector = |key| {
        let mut out = [0.0; 3];
        let stored = member(d, key).into_iter().flat_map(|v| v.items()).filter_map(|v| v.as_f64());
        out.iter_mut().zip(stored).for_each(|(o, v)| *o = v as f32);
        out
    };
    let kind = member(d, "m_iAttachType").and_then(|n| match Value::read(Type::Enum("ParticleAttachment_t"), n) {
        Ok(Value::Enum(e)) => Some(e.value),
        _ => None,
    });
    let kind = kind.unwrap_or(ORIGIN_FOLLOW);
    // The game ignores the offset from a root bone.
    let at = if kind == ROOT_BONE { [0.0; 3] } else { vector("m_vecOffset") };
    let start = Start { point, at, angles: vector("m_angOffset"), attach: attached(kind, &text(d, "m_attachmentName"), &text(d, "m_entityName")) };
    (point < POINTS).then_some(start)
}

const ORIGIN_FOLLOW: i64 = 1;
const ROOT_BONE: i64 = 9;

fn attached(kind: i64, bone: &str, entity: &str) -> Option<String> {
    let whose = if entity.eq_ignore_ascii_case("parent") { "the owner's parent" } else { "the hero" };
    Some(match kind {
        2 | 8 => return None,
        4 if !bone.is_empty() => format!("begins at \"{bone}\" on {whose}"),
        5 if !bone.is_empty() => format!("follows \"{bone}\" on {whose}"),
        0 | 4 => format!("begins at the origin of {whose}"),
        3 | 14 => "follows a place only the game knows".into(),
        6 => format!("follows the eyes of {whose}"),
        7 => format!("follows a point above {whose}"),
        ROOT_BONE => format!("follows the root bone of {whose}"),
        11 => "follows the camera".into(),
        12 => format!("follows the water below {whose}"),
        13 => format!("follows the centre of {whose}"),
        15 => format!("follows the health bar of {whose}"),
        _ => format!("follows the origin of {whose}"),
    })
}

fn text(n: NodeRef<'_>, key: &str) -> String {
    member(n, key).and_then(|n| n.as_str().map(str::to_owned)).unwrap_or_default()
}

fn member<'a>(n: NodeRef<'a>, key: &str) -> Option<NodeRef<'a>> {
    n.members().find(|(k, _)| *k == key).map(|(_, n)| n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{arr, burst, effect, int, num, obj, s, GLOW};
    use s2_kv3::Node;

    fn driver(point: i64, kind: &str, x: f64, more: Vec<(&'static str, Node)>) -> Node {
        let mut m = vec![("m_iControlPoint", int(point)), ("m_vecOffset", arr(vec![num(x), num(0.0), num(0.0)]))];
        if !kind.is_empty() {
            m.push(("m_iAttachType", s(kind)));
        }
        m.extend(more);
        obj(m)
    }

    fn read(configs: Vec<(&str, Vec<Node>)>) -> Vec<(usize, f32, Option<String>)> {
        let mut members = burst(1, GLOW);
        members.push(("m_controlPointConfigurations", arr(configs.into_iter().map(|(n, d)| obj(vec![("m_name", s(n)), ("m_drivers", arr(d))])).collect())));
        of(&ParticleFile::read(&effect(members)).unwrap()).into_iter().map(|s| (s.point, s.at[0], s.attach)).collect()
    }

    #[test]
    fn the_configuration_is_the_one_the_game_takes() {
        let at = |x| vec![driver(1, "PATTACH_WORLDORIGIN", x, vec![])];
        assert_eq!(read(vec![("anim", at(1.0)), ("Preview", at(2.0))]), [(1, 2.0, None)]);
        assert_eq!(read(vec![("preview", at(2.0)), ("GAME", at(3.0))]), [(1, 3.0, None)]);
        assert_eq!(read(vec![("game", vec![]), ("preview", at(2.0))]), []);
        assert_eq!(read(vec![("anim", at(1.0))]), []);
    }

    #[test]
    fn the_last_driver_of_a_point_counts_and_says_what_it_follows() {
        let bone = vec![("m_attachmentName", s("hand_r"))];
        let all = vec![
            driver(2, "PATTACH_WORLDORIGIN", 5.0, vec![]),
            driver(2, "PATTACH_POINT_FOLLOW", 6.0, bone),
            driver(3, "", 7.0, vec![("m_entityName", s("parent"))]),
            driver(4, "PATTACH_ROOTBONE_FOLLOW", 8.0, vec![]),
            driver(99, "PATTACH_WORLDORIGIN", 9.0, vec![]),
        ];
        let expected =
            [(2, 6.0, "follows \"hand_r\" on the hero"), (3, 7.0, "follows the origin of the owner's parent"), (4, 0.0, "follows the root bone of the hero")];
        assert_eq!(read(vec![("preview", all)]), expected.map(|(p, x, t)| (p, x, Some(t.to_owned()))));
    }
}
