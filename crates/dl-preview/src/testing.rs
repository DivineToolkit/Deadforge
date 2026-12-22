//! Small hand-made game files for tests.

use s2_anim::{EmbeddedAnimations, Transform};
use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
use s2_resource::{FourCC, ResourceBuf};

pub fn kv3(v: &Value) -> Vec<u8> {
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    Document::new(header, Node::from_value(v, Version::V5).unwrap()).encode().unwrap()
}
pub fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Object(members.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}
pub fn s(v: &str) -> Value {
    Value::String(v.into())
}
pub fn d(v: f32) -> Value {
    Value::Double(f64::from(v))
}
pub fn floats(v: &[f32]) -> Value {
    Value::Array(v.iter().map(|x| d(*x)).collect())
}
pub fn list<T>(items: impl IntoIterator<Item = T>, f: impl FnMut(T) -> Value) -> Value {
    Value::Array(items.into_iter().map(f).collect())
}
pub fn ints(v: impl IntoIterator<Item = i64>) -> Value {
    list(v, Value::Int)
}

pub fn file(blocks: &[(FourCC, &Value)]) -> Vec<u8> {
    let mut buf = ResourceBuf::new(0);
    for (kind, v) in blocks {
        buf.push(*kind, kv3(v)).unwrap();
    }
    buf.encode()
}

/// A bone moved by `translation`, not turned.
pub fn at(translation: [f32; 3]) -> Transform {
    Transform { translation, ..Transform::IDENTITY }
}

/// A `.vnmskel_c` of root bones.
pub fn skeleton(names: &[&str]) -> Vec<u8> {
    let rest = || list(names, |_| floats(&Transform::IDENTITY.to_floats()));
    let v = obj(vec![
        ("m_ID", s("models/t/t.vnmskel")),
        ("m_boneIDs", list(names, |n| s(n))),
        ("m_parentIndices", list(names, |_| Value::Int(-1))),
        ("m_parentSpaceReferencePose", rest()),
        ("m_modelSpaceReferencePose", rest()),
        ("m_numBonesToSampleAtLowLOD", Value::Int(names.len() as i64)),
        ("m_bIsPropSkeleton", Value::Bool(false)),
        ("m_maskDefinitions", Value::Array(vec![])),
        ("m_secondarySkeletons", Value::Array(vec![])),
        ("m_floatChannelSets", Value::Array(vec![])),
        ("m_gameplayRelevantBoneIndices", Value::Array(vec![])),
        ("m_nSpecialDependencyHash", Value::Int(1)),
    ]);
    file(&[(FourCC::DATA, &v)])
}

/// The key values of a clip whose bones keep these poses; `offsets` stored frames, of the `frames` it says it has.
pub fn still(poses: &[Transform], frames: u32, offsets: usize, duration: f32, additive: bool) -> Value {
    let range = |start: f32| obj(vec![("m_flRangeStart", d(start)), ("m_flRangeLength", d(0.0))]);
    let track = |p: &Transform| {
        obj(vec![
            ("m_translationRangeX", range(p.translation[0])),
            ("m_translationRangeY", range(p.translation[1])),
            ("m_translationRangeZ", range(p.translation[2])),
            ("m_scaleRange", range(p.scale)),
            ("m_nTrackReadOffset", Value::Int(0)),
            ("m_constantRotation", floats(&p.rotation)),
            ("m_bIsRotationStatic", Value::Bool(true)),
            ("m_bIsTranslationStatic", Value::Bool(true)),
            ("m_bIsScaleStatic", Value::Bool(true)),
        ])
    };
    let motion = obj(vec![
        ("m_transforms", list([at([0.0; 3]), at([4.0, 0.0, 0.0])], |t| floats(&t.to_floats()))),
        ("m_nNumFrames", Value::Int(2)),
        ("m_flAverageLinearVelocity", d(0.0)),
        ("m_flAverageAngularVelocityRadians", d(0.0)),
        ("m_totalDelta", floats(&Transform::IDENTITY.to_floats())),
    ]);
    obj(vec![
        ("m_skeleton", s("models/t/t.vnmskel")),
        ("m_nNumFrames", Value::UInt(u64::from(frames))),
        ("m_flDuration", d(duration)),
        ("m_compressedPoseData", Value::Blob(Vec::new())),
        ("m_trackCompressionSettings", list(poses, track)),
        ("m_compressedPoseOffsets", list(0..offsets, |_| Value::UInt(0))),
        ("m_secondaryAnimations", Value::Array(vec![])),
        ("m_floatChannelData", Value::Array(vec![])),
        ("m_modelSpaceSamplingChain", Value::Array(vec![])),
        ("m_modelSpaceBoneSamplingIndices", Value::Array(vec![])),
        ("m_events", Value::Array(vec![])),
        ("m_syncTrack", obj(vec![("m_syncEvents", Value::Array(vec![])), ("m_nStartEventOffset", Value::Int(0))])),
        ("m_rootMotion", motion),
        ("m_bIsAdditive", Value::Bool(additive)),
    ])
}

pub struct Anim {
    pub name: &'static str,
    pub fps: f32,
    pub delta: bool,
    /// How many frames it says it has, when that is not the truth.
    pub says: Option<i64>,
    /// `[frame][bone]`.
    pub frames: Vec<Vec<Transform>>,
    /// End frame, position, degrees.
    pub movement: Vec<(i64, [f32; 3], f32)>,
}

pub fn anim(name: &'static str, fps: f32, frames: Vec<Vec<Transform>>) -> Anim {
    Anim { name, fps, delta: false, says: None, frames, movement: Vec::new() }
}

/// The first bone bobs up and spins one full turn over `frames` frames.
pub fn bob_and_spin(name: &'static str, frames: usize, fps: f32) -> Anim {
    let pose = |i: usize| {
        let a = i as f32 / (frames - 1) as f32 * std::f32::consts::TAU;
        Transform { translation: [0.0, 0.0, 25.0 * a.sin()], scale: 1.0, rotation: [0.0, 0.0, (a / 2.0).sin(), (a / 2.0).cos()] }
    };
    anim(name, fps, (0..frames).map(|i| vec![pose(i)]).collect())
}

/// `ANIM` and `AGRP` of a model: the bones of the decode key with where they rest, and what moves them.
/// An animation of fewer bones moves the first ones.
pub fn stored(bones: &[(&str, Transform)], anims: &[Anim]) -> [(FourCC, Value); 2] {
    let n = bones.len() as i64;
    let bone = |(name, p): &(&str, Transform)| {
        obj(vec![
            ("m_name", s(name)),
            ("m_parent", Value::Int(-1)),
            ("m_pos", floats(&p.translation)),
            ("m_quat", floats(&p.rotation)),
            ("m_scale", d(p.scale)),
        ])
    };
    let channel = |(i, name): (i64, &str)| {
        obj(vec![
            ("m_szChannelClass", s("BoneChannel")),
            ("m_szVariableName", s(name)),
            ("m_szElementNameArray", list(bones, |b| s(b.0))),
            ("m_nElementIndexArray", ints(i * n..(i + 1) * n)),
        ])
    };
    let key = obj(vec![("m_boneArray", list(bones, bone)), ("m_dataChannelArray", list([(0, "Position"), (1, "Angle")], channel))]);
    // A channel's samples: decoder, two unread counts, element ids, then a row a frame.
    let segment = |a: &Anim, which: u16| {
        let moved = a.frames[0].len() as u16;
        let ids = (0..moved).map(|i| which * n as u16 + i);
        let mut b: Vec<u8> = [which, 0, moved, 0].into_iter().chain(ids).flat_map(u16::to_le_bytes).collect();
        for p in a.frames.iter().flatten() {
            let row = if which == 0 { &p.translation[..] } else { &p.rotation[..] };
            b.extend(row.iter().flat_map(|x| x.to_le_bytes()));
        }
        obj(vec![("m_nLocalChannel", Value::Int(i64::from(which))), ("m_container", Value::Blob(b))])
    };
    let one = |(i, a): (usize, &Anim)| {
        let block = obj(vec![
            ("m_nStartFrame", Value::Int(0)),
            ("m_nEndFrame", Value::Int(a.frames.len() as i64 - 1)),
            ("m_segmentIndexArray", ints([2 * i as i64, 2 * i as i64 + 1])),
        ]);
        let data = obj(vec![
            ("m_nFrames", Value::Int(a.says.unwrap_or(a.frames.len() as i64))),
            ("m_nFramesPerBlock", Value::Int(0)),
            ("m_frameblockArray", Value::Array(vec![block])),
        ]);
        let step = |(end, p, angle): &(i64, [f32; 3], f32)| obj(vec![("endframe", Value::Int(*end)), ("position", floats(p)), ("angle", d(*angle))]);
        obj(vec![
            ("m_name", s(a.name)),
            ("fps", d(a.fps)),
            ("m_flags", obj(vec![("m_bLooping", Value::Bool(true)), ("m_bDelta", Value::Bool(a.delta)), ("m_bHidden", Value::Bool(false))])),
            ("m_pData", data),
            ("m_movementArray", list(&a.movement, step)),
        ])
    };
    let anim = obj(vec![
        ("m_animArray", list(anims.iter().enumerate(), one)),
        ("m_decoderArray", list(["CCompressedFullVector3", "CCompressedFullQuaternion"], |n| obj(vec![("m_szName", s(n))]))),
        ("m_segmentArray", list(anims.iter().flat_map(|a| [(a, 0), (a, 1)]), |(a, w)| segment(a, w))),
    ]);
    [(FourCC::ANIM, anim), (FourCC(*b"AGRP"), obj(vec![("m_decodeKey", key)]))]
}

pub fn animations(bones: &[(&str, Transform)], anims: &[Anim]) -> EmbeddedAnimations {
    let [a, g] = stored(bones, anims);
    EmbeddedAnimations::parse(&file(&[(a.0, &a.1), (g.0, &g.1)])).unwrap().unwrap()
}
