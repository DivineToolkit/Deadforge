//! How large a model is in each of its sequences: what a system asks for whose models move.

use std::collections::BTreeMap;

use s2_kv3::Value;
use s2_model::Model;
use s2_particle_sim::model::ModelSequence;
use s2_resource::FourCC;

type Corners = [[f32; 3]; 2];

/// The sequences of a compiled model in its order; none when it has none. `still` is the box of its meshes.
pub(crate) fn read(vmdl: &[u8], still: Corners) -> Vec<ModelSequence> {
    let Ok(model) = Model::parse(vmdl) else { return Vec::new() };
    let block = |kind: &[u8; 4]| Some(s2_kv3::decode(model.resource().find(FourCC(*kind))?.1).ok()?.to_value());
    let Some(all) = block(b"ASEQ") else { return Vec::new() };
    let bones = model.meshes().filter_map(|m| m.skeleton().ok()).flat_map(|s| s.bones);
    let bones: Vec<(String, f32)> = bones.map(|b| (b.name, b.sphere)).collect();
    let clips = block(b"ANIM").zip(block(b"AGRP")).map(|(clips, group)| self::clips(&clips, &group, &bones));
    sequences(&all, &clips.unwrap_or_default(), still)
}

fn sequences(all: &Value, clips: &BTreeMap<String, Corners>, still: Corners) -> Vec<ModelSequence> {
    let names: Vec<&str> = list(all, "m_localSequenceNameArray").iter().map(|n| n.as_str().unwrap_or_default()).collect();
    let known: BTreeMap<&str, &Value> = list(all, "m_localS1SeqDescArray").iter().filter_map(|s| Some((s.get("m_sName")?.as_str()?, s))).collect();
    let sequence = |name: &&str| {
        let s = known.get(name);
        // Animationsystem `7C4C0`: round all clips it takes from, or else the meshes.
        let from = s.and_then(|s| s.get("m_fetch")).map_or(&[][..], |f| list(f, "m_localReferenceArray"));
        let boxes = from.iter().filter_map(|r| clips.get(*names.get(usize::try_from(r.as_i64()?).ok()?)?).copied());
        let corners = boxes.reduce(around).unwrap_or(still);
        let activities = s.map_or(&[][..], |s| list(s, "m_activityArray")).iter().filter_map(|a| a.get("m_name")?.as_str());
        activities.fold(ModelSequence::new(*name, corners), ModelSequence::with_activity)
    };
    names.iter().map(sequence).collect()
}

/// The box of each clip (animationsystem `79670`): where the bones that move the meshes get to, by the radius of each.
fn clips(all: &Value, group: &Value, bones: &[(String, f32)]) -> BTreeMap<String, Corners> {
    let names = group.get("m_decodeKey").map_or(&[][..], |k| list(k, "m_boneArray")).iter().enumerate();
    let places: BTreeMap<String, usize> = names.filter_map(|(i, b)| Some((b.get("m_name")?.as_str()?.to_ascii_lowercase(), i))).collect();
    let bones: Vec<(usize, f32)> = bones.iter().filter_map(|(name, r)| Some((*places.get(&name.to_ascii_lowercase())?, *r))).collect();
    let of = |clip: &Value| {
        let [low, high] = ["m_vecBoneWorldMin", "m_vecBoneWorldMax"].map(|k| list(clip, k));
        let reach = |(i, r): &(usize, f32)| Some([vector(low.get(*i)?)?.map(|v| v - r), vector(high.get(*i)?)?.map(|v| v + r)]);
        Some((clip.get("m_name")?.as_str()?.to_owned(), bones.iter().filter_map(reach).reduce(around)?))
    };
    list(all, "m_animArray").iter().filter_map(of).collect()
}

pub(crate) fn list<'a>(of: &'a Value, key: &str) -> &'a [Value] {
    of.get(key).and_then(Value::as_array).unwrap_or_default()
}

fn vector(v: &Value) -> Option<[f32; 3]> {
    let [x, y, z] = v.as_array()? else { return None };
    Some([x.as_f64()? as f32, y.as_f64()? as f32, z.as_f64()? as f32])
}

fn around([a, b]: Corners, [c, d]: Corners) -> Corners {
    [[0, 1, 2].map(|k| a[k].min(c[k])), [0, 1, 2].map(|k| b[k].max(d[k]))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{arr, int, num, obj, s};

    #[test]
    fn a_sequence_is_as_large_as_its_bones_reach() {
        let point = |x: f64| arr(vec![num(x), num(0.0), num(1.0)]);
        let clip = |name, x: f64| {
            obj(vec![("m_name", s(name)), ("m_vecBoneWorldMin", arr(vec![point(-x), point(-90.0)])), ("m_vecBoneWorldMax", arr(vec![point(x), point(90.0)]))])
        };
        let all = obj(vec![("m_animArray", arr(vec![clip("run", 10.0), clip("jump", 20.0)]))]).to_value();
        let bone = |name| obj(vec![("m_name", s(name))]);
        let group = obj(vec![("m_decodeKey", obj(vec![("m_boneArray", arr(vec![bone("Hand"), bone("prop")]))]))]).to_value();
        let clips = clips(&all, &group, &[("hand".into(), 2.0), ("tail".into(), 500.0)]);
        assert_eq!(clips["run"], [[-12.0, -2.0, -1.0], [12.0, 2.0, 3.0]], "a bone without a mesh does not count");
        let sequence = |name, from: Vec<i64>| {
            let fetch = obj(vec![("m_localReferenceArray", arr(from.into_iter().map(int).collect()))]);
            obj(vec![("m_sName", s(name)), ("m_fetch", fetch), ("m_activityArray", arr(vec![obj(vec![("m_name", s("ACT_GO"))])]))])
        };
        let described = arr(vec![sequence("preview", vec![]), sequence("run", vec![1]), sequence("both", vec![1, 2])]);
        let names = arr(["preview", "run", "jump", "both"].map(s).to_vec());
        let still = [[-1.0; 3], [1.0; 3]];
        let of = sequences(&obj(vec![("m_localSequenceNameArray", names), ("m_localS1SeqDescArray", described)]).to_value(), &clips, still);
        assert_eq!(of.iter().map(|s| s.corners[1][0]).collect::<Vec<_>>(), [1.0, 12.0, 1.0, 22.0]);
        assert_eq!((of[3].name.as_str(), &of[3].activities[..], of[2].activities.len()), ("both", &["ACT_GO".to_owned()][..], 0));
    }
}
