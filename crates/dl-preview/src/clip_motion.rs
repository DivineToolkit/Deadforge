//! Movement lives beside the local bone channels. Keep it separate so a viewer can
//! move all skeleton roots together or play in place without changing the bind pose.

use morphic::model::{Clip, Quat, Skeleton};
use s2_kv3::Value;
use s2_resource::{FourCC, Resource};
use std::collections::HashMap;

/// NM additive channels are local deltas. For standalone preview, compose them
/// over the model's rest transform, as in the Blender importer's composed GLB.
pub fn compose_additive(clip: &mut Clip, skeleton: &Skeleton) {
    for track in &mut clip.tracks {
        let bone = &skeleton.bones[track.bone];
        if let Some(positions) = &mut track.translations {
            for p in positions {
                *p = bone.position + *p;
            }
        }
        if let Some(rotations) = &mut track.rotations {
            let a = bone.rotation;
            for q in rotations {
                *q = Quat {
                    x: a.w * q.x + a.x * q.w + a.y * q.z - a.z * q.y,
                    y: a.w * q.y - a.x * q.z + a.y * q.w + a.z * q.x,
                    z: a.w * q.z + a.x * q.y - a.y * q.x + a.z * q.w,
                    w: a.w * q.w - a.x * q.x - a.y * q.y - a.z * q.z,
                };
            }
        }
        if let Some(scales) = &mut track.scales {
            for scale in scales {
                *scale += 1.0;
            }
        }
    }
}

type Sample = [f32; 4];
pub type Movements = HashMap<String, Vec<(usize, Sample)>>;

fn number(field: &Value) -> Option<f32> {
    let v = field.as_f64()? as f32;
    v.is_finite().then_some(v)
}

/// Embedded ANIM clips describe motion by endpoints. Keep those sparse until playback.
pub fn embedded(bytes: &[u8], max_heap: Option<u64>) -> Option<Movements> {
    let resource = Resource::parse(bytes).ok()?;
    let anim = s2_kv3::decode_with(resource.find(FourCC::ANIM)?.1, s2_kv3::DecodeOptions::lenient(max_heap)).ok()?.to_value();
    let mut result = Movements::new();
    for entry in anim.get("m_animArray")?.as_array()? {
        let Some(name) = entry.get("m_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(segments) = entry.get("m_movementArray").and_then(Value::as_array) else {
            continue;
        };
        let mut keys = Vec::new();
        for (frame, sample) in segments.iter().filter_map(|s| {
            let end = usize::try_from(s.get("endframe")?.as_u64()?).ok()?;
            let p = s.get("position")?.as_array()?;
            let angle = number(s.get("angle")?)?.to_radians();
            Some((end, [number(p.first()?)?, number(p.get(1)?)?, 0.0, angle]))
        }) {
            if keys.last().is_none_or(|(prev, _)| frame > *prev) {
                keys.push((frame, sample));
            }
        }
        if keys.iter().any(|(_, p)| *p != [0.0; 4]) {
            result.insert(name.to_owned(), keys);
        }
    }
    Some(result)
}

pub fn samples(movements: &Movements, clip: &Clip) -> Vec<Sample> {
    let Some(keys) = movements.get(&clip.name) else {
        return vec![];
    };
    let mut samples = Vec::with_capacity(clip.frame_count);
    let (mut start, mut prev) = (0, [0.0f32; 4]);
    let mut last_heading = None;
    for &(end, mut next) in keys {
        // Segment headings may cross the signed 180 degree boundary.
        // Leave explicit full revolutions intact.
        let heading = next[3];
        if let Some(last) = last_heading {
            let delta: f32 = heading - last;
            if f32::abs(last) <= std::f32::consts::PI && heading.abs() <= std::f32::consts::PI {
                next[3] = prev[3] + if delta.abs() > std::f32::consts::PI { delta.sin().atan2(delta.cos()) } else { delta };
            }
        }
        last_heading = Some(heading);
        while samples.len() <= end && samples.len() < clip.frame_count {
            let t = if end == start { 1.0 } else { (samples.len() - start) as f32 / (end - start) as f32 };
            samples.push(std::array::from_fn(|i| prev[i] + t * (next[i] - prev[i])));
        }
        (start, prev) = (end, next);
    }
    samples.resize(clip.frame_count, prev);
    samples
}

/// NM stores one transform per frame in [position, scale, quaternion] order.
/// Unwrap yaw so interpolation through 180 degrees takes the short path.
pub fn loose(bytes: &[u8], frames: usize) -> Option<Vec<Sample>> {
    let kv = s2_resource::kv3::data_document(bytes, s2_kv3::DecodeOptions::lenient(None)).ok()?.to_value();
    let transforms = kv.get("m_rootMotion")?.get("m_transforms")?.as_array()?;
    transform_samples(transforms, frames)
}

fn transform_samples(transforms: &[Value], frames: usize) -> Option<Vec<Sample>> {
    let mut samples = Vec::with_capacity(transforms.len().min(frames));
    let mut yaw = 0.0;
    for transform in transforms.iter().take(frames) {
        let [px, py, pz, _, x, y, z, w] = transform.as_array()? else {
            return None;
        };
        let (x, y, z, w) = (number(x)?, number(y)?, number(z)?, number(w)?);
        let angle = (2.0 * (x * y + w * z)).atan2(1.0 - 2.0 * (y * y + z * z));
        let diff = angle - yaw;
        yaw += diff.sin().atan2(diff.cos());
        samples.push([number(px)?, number(py)?, number(pz)?, yaw]);
    }
    if samples.iter().all(|s| *s == [0.0; 4]) {
        return None;
    }
    samples.resize(frames, *samples.last()?);
    Some(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nm_motion_preserves_height_and_unwraps_yaw() {
        let transform = |degrees: f64| {
            let (z, w) = (degrees.to_radians() * 0.5).sin_cos();
            Value::Array([1.0, 2.0, 3.0, 1.0, 0.0, 0.0, z, w].into_iter().map(Value::Double).collect())
        };
        let path = transform_samples(&[transform(179.0), transform(-179.0)], 3).unwrap();
        assert_eq!(&path[0][..3], &[1.0, 2.0, 3.0]);
        assert!((path[1][3].to_degrees() - 181.0).abs() < 0.001);
        assert_eq!(path[1], path[2]);
        assert!(transform_samples(&[Value::Null], 1).is_none());
    }

    #[test]
    fn embedded_motion_comes_from_the_anim_block() {
        use s2_kv3::{Compression, Document, Guid, Header, Node, Version};
        let segment = Value::Object(vec![
            ("endframe".into(), Value::UInt(10)),
            ("position".into(), Value::Array(vec![Value::Double(4.0), Value::Double(2.0)])),
            ("angle".into(), Value::Double(90.0)),
        ]);
        let anim = Value::Object(vec![(
            "m_animArray".into(),
            Value::Array(vec![Value::Object(vec![("m_name".into(), Value::String("run".into())), ("m_movementArray".into(), Value::Array(vec![segment]))])]),
        )]);
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        let mut file = s2_resource::ResourceBuf::new(0);
        file.push(FourCC::ANIM, Document::new(header, Node::from_value(&anim, Version::V5).unwrap()).encode().unwrap()).unwrap();
        let m = embedded(&file.encode(), None).unwrap();
        assert_eq!(m["run"], [(10, [4.0, 2.0, 0.0, 90f32.to_radians()])]);
    }

    #[test]
    fn embedded_motion_is_read_from_a_block_with_an_empty_typed_list() {
        let segment = Value::Object(vec![
            ("endframe".into(), Value::UInt(10)),
            ("position".into(), Value::Array(vec![Value::Double(4.0), Value::Double(2.0)])),
            ("angle".into(), Value::Double(90.0)),
        ]);
        let entry = Value::Object(vec![("m_name".into(), Value::String("run".into())), ("m_movementArray".into(), Value::Array(vec![segment]))]);
        let anim = Value::Object(vec![("m_animArray".into(), Value::Array(vec![entry]))]);
        let mut file = s2_resource::ResourceBuf::new(0);
        file.push(FourCC::ANIM, crate::empty_typed::block(|n| crate::empty_typed::document(&anim, n))).unwrap();
        assert_eq!(embedded(&file.encode(), None).unwrap()["run"], [(10, [4.0, 2.0, 0.0, 90f32.to_radians()])]);
    }

    #[test]
    fn loose_motion_is_read_from_a_block_with_an_empty_typed_list() {
        let transform = Value::Array([1.0, 2.0, 3.0, 1.0, 0.0, 0.0, 0.0, 1.0].into_iter().map(Value::Double).collect());
        let motion = Value::Object(vec![("m_rootMotion".into(), Value::Object(vec![("m_transforms".into(), Value::Array(vec![transform; 2]))]))]);
        let mut clip = s2_resource::ResourceBuf::new(0);
        clip.push(FourCC::DATA, crate::empty_typed::block(|n| crate::empty_typed::document(&motion, n))).unwrap();
        assert_eq!(loose(&clip.encode(), 2).unwrap()[0][..3], [1.0, 2.0, 3.0]);
    }
}
