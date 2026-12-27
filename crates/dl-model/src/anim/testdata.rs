//! Hand-made graphs, skeletons, clips and models for tests, here and in the app.

use s2_anim::Transform;
use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
use s2_resource::{rerl, FourCC, Resource, ResourceBuf};

use super::AnimQuat;

// An uncompressed v4 block holding `v`.
pub(super) fn kv3(v: &Value) -> Vec<u8> {
    let header = Header { version: Version::V4, format: Guid([7; 16]), compression: Compression::None, dict_id: 0 };
    Document::new(header, Node::from_value(v, Version::V4).unwrap()).encode().unwrap()
}

pub(super) fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Object(members.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
pub(super) fn arr<T>(items: impl IntoIterator<Item = T>, f: impl FnMut(T) -> Value) -> Value {
    Value::Array(items.into_iter().map(f).collect())
}
pub(super) fn floats(v: &[f32]) -> Value {
    arr(v, |x| Value::Double(f64::from(*x)))
}
pub(super) fn text(s: &str) -> Value {
    Value::String(s.into())
}
pub(super) fn file(blocks: &[(FourCC, &Value)]) -> Vec<u8> {
    let mut buf = ResourceBuf::new(0);
    for (kind, v) in blocks {
        buf.push(*kind, kv3(v)).unwrap();
    }
    buf.encode()
}

/// A chain of bones that rest untouched.
pub fn skeleton(id: &str, names: &[&str]) -> Vec<u8> {
    let pose = || arr(names, |_| floats(&Transform::IDENTITY.to_floats()));
    let none = || Value::Array(vec![]);
    let skel = obj(vec![
        ("m_ID", text(id)),
        ("m_boneIDs", arr(names, |n| text(n))),
        ("m_parentIndices", arr(0..names.len() as i64, |i| Value::Int(i - 1))),
        ("m_parentSpaceReferencePose", pose()),
        ("m_modelSpaceReferencePose", pose()),
        ("m_numBonesToSampleAtLowLOD", Value::Int(names.len() as i64)),
        ("m_maskDefinitions", none()),
        ("m_secondarySkeletons", none()),
        ("m_floatChannelSets", none()),
        ("m_gameplayRelevantBoneIndices", none()),
        ("m_bIsPropSkeleton", Value::Bool(false)),
        ("m_nSpecialDependencyHash", Value::Int(0)),
    ]);
    file(&[(FourCC::DATA, &skel)])
}

/// A clip of one frame for `skeleton`, with these turns of its bones.
pub fn clip(skeleton: &str, turns: &[AnimQuat], additive: bool) -> Vec<u8> {
    let range = |start: f64| obj(vec![("m_flRangeStart", Value::Double(start)), ("m_flRangeLength", Value::Double(0.0))]);
    let track = |turn: &AnimQuat| {
        obj(vec![
            ("m_translationRangeX", range(0.0)),
            ("m_translationRangeY", range(0.0)),
            ("m_translationRangeZ", range(0.0)),
            ("m_scaleRange", range(1.0)),
            ("m_nTrackReadOffset", Value::Int(0)),
            ("m_constantRotation", floats(turn)),
            ("m_bIsRotationStatic", Value::Bool(true)),
            ("m_bIsTranslationStatic", Value::Bool(true)),
            ("m_bIsScaleStatic", Value::Bool(true)),
        ])
    };
    let none = || Value::Array(vec![]);
    let rest = || floats(&Transform::IDENTITY.to_floats());
    let motion = obj(vec![
        ("m_transforms", Value::Array(vec![rest()])),
        ("m_nNumFrames", Value::Int(0)),
        ("m_flAverageLinearVelocity", Value::Double(0.0)),
        ("m_flAverageAngularVelocityRadians", Value::Double(0.0)),
        ("m_totalDelta", rest()),
    ]);
    let clip = obj(vec![
        ("m_skeleton", text(skeleton)),
        ("m_nNumFrames", Value::UInt(1)),
        ("m_flDuration", Value::Double(0.0)),
        ("m_compressedPoseData", Value::Blob(Vec::new())),
        ("m_trackCompressionSettings", arr(turns, track)),
        ("m_compressedPoseOffsets", Value::Array(vec![Value::UInt(0)])),
        ("m_secondaryAnimations", none()),
        ("m_floatChannelData", none()),
        ("m_modelSpaceSamplingChain", none()),
        ("m_modelSpaceBoneSamplingIndices", none()),
        ("m_events", none()),
        ("m_syncTrack", obj(vec![("m_syncEvents", none()), ("m_nStartEventOffset", Value::Int(0))])),
        ("m_rootMotion", motion),
        ("m_bIsAdditive", Value::Bool(additive)),
    ]);
    file(&[(FourCC::DATA, &clip)])
}

/// A model file with one stored animation, `name`: a chain of bones where they rest, and their samples frame by frame.
pub(super) fn stored(name: &str, bones: &[(&str, Transform)], frames: &[Vec<Transform>]) -> Vec<u8> {
    let n = bones.len() as i64;
    let ints = |v: std::ops::Range<i64>| arr(v, Value::Int);
    let bone = |(i, (name, p)): (i64, &(&str, Transform))| {
        obj(vec![
            ("m_name", text(name)),
            ("m_parent", Value::Int(i - 1)),
            ("m_pos", floats(&p.translation)),
            ("m_quat", floats(&p.rotation)),
            ("m_scale", Value::Double(f64::from(p.scale))),
        ])
    };
    let kinds = [("Position", "CCompressedFullVector3"), ("Angle", "CCompressedFullQuaternion"), ("Scale", "CCompressedFullFloat")];
    let channel = |(i, kind): (i64, &(&str, &str))| {
        obj(vec![
            ("m_szChannelClass", text("BoneChannel")),
            ("m_szVariableName", text(kind.0)),
            ("m_szElementNameArray", arr(bones, |b| text(b.0))),
            ("m_nElementIndexArray", ints(i * n..(i + 1) * n)),
        ])
    };
    let key = obj(vec![("m_boneArray", arr((0..).zip(bones), bone)), ("m_dataChannelArray", arr((0..).zip(&kinds), channel))]);
    // Decoder, two unread counts, element ids, then a row a frame.
    let segment = |which: usize| {
        let ids = (0..bones.len()).map(|i| (which * bones.len() + i) as u16);
        let mut b: Vec<u8> = [which as u16, 0, n as u16, 0].into_iter().chain(ids).flat_map(u16::to_le_bytes).collect();
        for p in frames.iter().flatten() {
            let row = [&p.translation[..], &p.rotation[..], std::slice::from_ref(&p.scale)][which];
            b.extend(row.iter().flat_map(|x| x.to_le_bytes()));
        }
        obj(vec![("m_nLocalChannel", Value::Int(which as i64)), ("m_container", Value::Blob(b))])
    };
    let last = Value::Int(frames.len() as i64 - 1);
    let block = obj(vec![("m_nStartFrame", Value::Int(0)), ("m_nEndFrame", last), ("m_segmentIndexArray", ints(0..3))]);
    let data =
        obj(vec![("m_nFrames", Value::Int(frames.len() as i64)), ("m_nFramesPerBlock", Value::Int(0)), ("m_frameblockArray", Value::Array(vec![block]))]);
    let flags = obj(vec![("m_bLooping", Value::Bool(false)), ("m_bDelta", Value::Bool(false)), ("m_bHidden", Value::Bool(false))]);
    let one = obj(vec![("m_name", text(name)), ("fps", Value::Double(30.0)), ("m_flags", flags), ("m_pData", data), ("m_movementArray", Value::Array(vec![]))]);
    let anim = obj(vec![
        ("m_animArray", Value::Array(vec![one])),
        ("m_decoderArray", arr(&kinds, |k| obj(vec![("m_szName", text(k.1))]))),
        ("m_segmentArray", arr(0..3, segment)),
    ]);
    file(&[(FourCC::ANIM, &anim), (FourCC(*b"AGRP"), &obj(vec![("m_decodeKey", key)]))])
}

/// A graph that plays each clip in one node; only the first loops.
pub fn graph(skeleton: &str, variation: &str, clips: &[&str]) -> Vec<u8> {
    let node = |i: usize| obj(vec![("m_nDataSlotIdx", Value::Int(i as i64)), ("m_bAllowLooping", Value::Bool(i == 0))]);
    let doc = obj(vec![
        ("m_skeleton", text(skeleton)),
        ("m_variationID", text(variation)),
        ("m_resources", arr(clips, |c| text(c))),
        ("m_nodes", arr(0..clips.len(), node)),
        ("m_nodePaths", arr(0..clips.len(), |i| text(&format!("Pose/{i}")))),
    ]);
    let mut buf = ResourceBuf::new(0);
    buf.push(FourCC::RERL, rerl::write(&clips.iter().map(|c| rerl::ExtRef::named(c)).collect::<Vec<_>>())).unwrap();
    buf.push(FourCC::DATA, kv3(&doc)).unwrap();
    buf.encode()
}

/// A model that names a skeleton and its graphs, with one stored animation of three frames; a chain of bones, all at rest.
pub fn model(skeleton: &str, graphs: &[&str], bones: &[&str], animation: &str) -> Vec<u8> {
    let each = |v: Value| arr(bones, |_| v.clone());
    let rest = Transform::IDENTITY;
    let skel = obj(vec![
        ("m_boneName", arr(bones, |b| text(b))),
        ("m_nParent", arr(0..bones.len() as i64, |i| Value::Int(i - 1))),
        ("m_bonePosParent", each(floats(&rest.translation))),
        ("m_boneRotParent", each(floats(&rest.rotation))),
        ("m_boneScaleParent", each(Value::Double(1.0))),
        ("m_boneSphere", each(Value::Double(0.0))),
        ("m_nFlag", each(Value::UInt(0))),
    ]);
    let data = obj(vec![
        ("m_name", text("t")),
        ("m_modelSkeleton", skel),
        ("m_nDefaultMeshGroupMask", Value::UInt(u64::MAX)),
        ("m_vecNmSkeletonRefs", Value::Array(vec![text(skeleton)])),
        ("m_animGraph2Refs", arr(graphs, |g| obj(vec![("m_sIdentifier", text("")), ("m_hGraph", text(g))]))),
    ]);
    let chain: Vec<(&str, Transform)> = bones.iter().map(|b| (*b, rest)).collect();
    let file = stored(animation, &chain, &vec![vec![rest; bones.len()]; 3]);
    let mut buf = Resource::parse(&file).unwrap().to_buf();
    buf.push(FourCC::DATA, kv3(&data)).unwrap();
    buf.encode()
}
