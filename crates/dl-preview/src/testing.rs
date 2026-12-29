//! Small hand-made game files for tests.

use s2_anim::{EmbeddedAnimations, Transform};
use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};
use s2_model::{BonePose, Part};
use s2_resource::{FourCC, ResourceBuf};

use crate::rig::{tests::bone, Rig};
use crate::scene::{Group, Scene};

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
    /// The last of its three frames has no samples.
    pub cut: bool,
    /// `[frame][bone]`.
    pub frames: Vec<Vec<Transform>>,
    /// End frame, position, degrees.
    pub movement: Vec<(i64, [f32; 3], f32)>,
}

pub fn anim(name: &'static str, fps: f32, frames: Vec<Vec<Transform>>) -> Anim {
    Anim { name, fps, delta: false, says: None, cut: false, frames, movement: Vec::new() }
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
        let block = |start: i64, end: i64, segments: &[i64]| {
            obj(vec![("m_nStartFrame", Value::Int(start)), ("m_nEndFrame", Value::Int(end)), ("m_segmentIndexArray", ints(segments.iter().copied()))])
        };
        let (last, both) = (a.frames.len() as i64 - 1, [2 * i as i64, 2 * i as i64 + 1]);
        // With blocks of two, the third frame is read from the block at 2.
        let (per, blocks) = if a.cut { (2, vec![block(0, 1, &both), block(2, 2, &[]), block(2, 2, &[])]) } else { (0, vec![block(0, last, &both)]) };
        let data = obj(vec![
            ("m_nFrames", Value::Int(a.says.unwrap_or(a.frames.len() as i64))),
            ("m_nFramesPerBlock", Value::Int(per)),
            ("m_frameblockArray", Value::Array(blocks)),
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

/// A `.vmat_c`.
pub fn material(shader: &str, ints: &[(&str, i64)], floats: &[(&str, f32)], vectors: &[(&str, [f32; 4])], textures: &[(&str, &str)]) -> Vec<u8> {
    moving(shader, ints, floats, vectors, textures, &[])
}

/// A `.vmat_c` with expressions.
pub fn moving(
    shader: &str,
    ints: &[(&str, i64)],
    floats_: &[(&str, f32)],
    vectors: &[(&str, [f32; 4])],
    textures: &[(&str, &str)],
    expressions: &[(&str, &[u8])],
) -> Vec<u8> {
    fn of<T: Copy>(items: &[(&str, T)], key: &str, f: impl Fn(T) -> Value) -> Value {
        list(items, |(n, v)| obj(vec![("m_name", s(n)), (key, f(*v))]))
    }
    let none = || Value::Array(vec![]);
    let v = obj(vec![
        ("m_materialName", s("test/test.vmat")),
        ("m_shaderName", s(shader)),
        ("m_intParams", of(ints, "m_nValue", Value::Int)),
        ("m_floatParams", of(floats_, "m_flValue", d)),
        ("m_vectorParams", of(vectors, "m_value", |v| floats(&v))),
        ("m_textureParams", of(textures, "m_pValue", s)),
        ("m_dynamicParams", of(expressions, "m_value", |b| Value::Blob(b.to_vec()))),
        ("m_dynamicTextureParams", none()),
        ("m_intAttributes", none()),
        ("m_floatAttributes", none()),
        ("m_vectorAttributes", none()),
        ("m_textureAttributes", none()),
        ("m_stringAttributes", none()),
        ("m_renderAttributesUsed", Value::Array(vec![s("$OFFSET"), s("time")])),
    ]);
    file(&[(FourCC::DATA, &v)])
}

/// A ball standing on the ground, on one bone, in one material.
pub fn ball(stacks: usize, slices: usize) -> Scene {
    let mut p = Part::default();
    p.material = "test/sphere.vmat".into();
    for (i, j) in (0..=stacks).flat_map(|i| (0..=slices).map(move |j| (i, j))) {
        let (u, v) = (j as f32 / slices as f32, i as f32 / stacks as f32);
        let ((up, z), (side, front)) = ((v * std::f32::consts::PI).sin_cos(), (u * std::f32::consts::TAU).sin_cos());
        let n = [up * front, up * side, z];
        p.positions.push([n[0] * 40.0, n[1] * 40.0, n[2] * 40.0 + 40.0]);
        p.normals.push(n);
        p.uv0.push([u, v]);
    }
    let row = slices as u32 + 1;
    for a in (0..stacks as u32).flat_map(|i| (0..slices as u32).map(move |j| i * row + j)) {
        p.triangles.extend([[a, a + row, a + 1], [a + 1, a + row, a + row + 1]]);
    }
    p.influences = 1;
    p.joints = vec![0; p.positions.len()];
    p.weights = vec![1.0; p.positions.len()];
    let rig = Rig::of(vec![bone("root", None, [0.0; 3], 1.0)], &[BonePose::IDENTITY]).unwrap();
    let inverse_bind = rig.inverse_rest.clone();
    Scene { rig, groups: vec![Group { parts: vec![p], inverse_bind }], materials: vec!["test/sphere.vmat".into()] }
}

/// One triangle of a model, all of it on one bone.
pub struct Triangle {
    pub mesh: &'static str,
    pub material: &'static str,
    /// The bone's place in the model, and in the mesh's own list, which has only that bone.
    pub bone: i64,
    /// Where the mesh says that bone rests; row-major 3x4.
    pub inverse: [f32; 12],
    pub color: [u8; 4],
    pub index: [u16; 3],
    /// The mask of the levels of detail it is drawn at.
    pub lods: u64,
}

pub fn triangle(mesh: &'static str, material: &'static str, bone: i64) -> Triangle {
    Triangle { mesh, material, bone, inverse: moved([0.0; 3]), color: [255; 4], index: [0, 1, 2], lods: 1 }
}

/// A row-major 3x4 that only moves.
pub fn moved([x, y, z]: [f32; 3]) -> [f32; 12] {
    [1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, y, 0.0, 0.0, 1.0, z]
}

/// The corners of every [`Triangle`].
pub const CORNERS: [[f32; 3]; 3] = [[0.0, 0.0, 60.0], [1.0, 0.0, 60.0], [0.0, 1.0, 61.0]];

/// A `.vmdl_c`: bones as name, parent and place under it, a mesh for each triangle, and more blocks.
pub fn model(bones: &[(&str, i64, [f32; 3])], meshes: &[Triangle], more: &[(FourCC, Value)]) -> Vec<u8> {
    let n = meshes.len();
    let mut blocks: Vec<(FourCC, Vec<u8>)> = Vec::new();
    let mut entries = Vec::new();
    for (i, m) in meshes.iter().enumerate() {
        let at = 3 * i as i64;
        let mut vertices = Vec::new();
        for p in CORNERS {
            vertices.extend(p.iter().flat_map(|x| x.to_le_bytes()));
            // Colour, then the bone and its weight.
            vertices.extend([m.color, [0; 4], [255, 0, 0, 0]].concat());
        }
        let field = |name: &str, format: u64, offset: i64| {
            obj(vec![
                ("m_pSemanticName", s(name)),
                ("m_nSemanticIndex", Value::Int(0)),
                ("m_Format", Value::UInt(format)),
                ("m_nOffset", Value::Int(offset)),
                ("m_nSlot", Value::Int(0)),
                ("m_nSlotType", s("RENDER_SLOT_PER_VERTEX")),
                ("m_szShaderSemantic", s("")),
            ])
        };
        let buffer = |block: i64, size: u64, layout: Vec<Value>| {
            Value::Array(vec![obj(vec![
                ("m_nBlockIndex", Value::Int(block)),
                ("m_nElementCount", Value::UInt(3)),
                ("m_nElementSizeInBytes", Value::UInt(size)),
                ("m_bMeshoptCompressed", Value::Bool(false)),
                ("m_bMeshoptIndexSequence", Value::Bool(false)),
                ("m_bCompressedZSTD", Value::Bool(false)),
                ("m_inputLayoutFields", Value::Array(layout)),
            ])])
        };
        let layout = vec![field("POSITION", 6, 0), field("COLOR", 28, 12), field("BLENDINDICES", 30, 16), field("BLENDWEIGHT", 28, 20)];
        entries.push(obj(vec![
            ("m_Name", s(m.mesh)),
            ("m_nMeshIndex", Value::Int(i as i64)),
            ("m_nDataBlock", Value::Int(at + 2)),
            ("m_nMorphBlock", Value::Int(-1)),
            ("m_vertexBuffers", buffer(at, 24, layout)),
            ("m_indexBuffers", buffer(at + 1, 2, vec![])),
            ("m_toolsBuffers", Value::Array(vec![])),
        ]));
        let bind = || obj(vec![("m_hBuffer", Value::UInt(0)), ("m_nBindOffsetBytes", Value::UInt(0))]);
        let draw = obj(vec![
            ("m_nPrimitiveType", s("RENDER_PRIM_TRIANGLES")),
            ("m_nBaseVertex", Value::Int(0)),
            ("m_nVertexCount", Value::Int(3)),
            ("m_nStartIndex", Value::Int(0)),
            ("m_nIndexCount", Value::Int(3)),
            ("m_indexBuffer", bind()),
            ("m_material", s(m.material)),
            ("m_vertexBuffers", Value::Array(vec![bind()])),
        ]);
        let object = obj(vec![("m_vMinBounds", floats(&[0.0; 3])), ("m_vMaxBounds", floats(&[0.0; 3])), ("m_drawCalls", Value::Array(vec![draw]))]);
        let bone = obj(vec![
            ("m_boneName", s(bones[m.bone as usize].0)),
            ("m_parentName", s("")),
            ("m_invBindPose", floats(&m.inverse)),
            ("m_bbox", obj(vec![("m_vecCenter", floats(&[0.0; 3])), ("m_vecSize", floats(&[1.0; 3]))])),
            ("m_flSphereRadius", d(1.0)),
        ]);
        let mesh = obj(vec![
            ("_class", s("CRenderMesh")),
            ("m_sceneObjects", Value::Array(vec![object])),
            ("m_skeleton", obj(vec![("m_bones", Value::Array(vec![bone])), ("m_nBoneWeightCount", Value::Int(4))])),
            ("m_attachments", Value::Array(vec![])),
            ("m_morphSet", s("")),
        ]);
        blocks.push((FourCC(*b"MVTX"), vertices));
        blocks.push((FourCC(*b"MIDX"), m.index.iter().flat_map(|i| i.to_le_bytes()).collect()));
        blocks.push((FourCC(*b"MDAT"), kv3(&mesh)));
    }
    let data = obj(vec![
        ("m_name", s("models/t/t.vmdl")),
        ("m_modelInfo", obj(vec![("m_keyValueText", s(""))])),
        ("m_refMeshes", Value::Array(vec![])),
        ("m_refMeshGroupMasks", list(0..n, |_| Value::UInt(u64::MAX))),
        ("m_refLODGroupMasks", list(meshes, |m| Value::UInt(m.lods))),
        ("m_meshGroups", list(["body"], s)),
        ("m_nDefaultMeshGroupMask", Value::UInt(u64::MAX)),
        (
            "m_modelSkeleton",
            obj(vec![
                ("m_boneName", list(bones, |b| s(b.0))),
                ("m_nParent", ints(bones.iter().map(|b| b.1))),
                ("m_boneSphere", list(bones, |_| d(1.0))),
                ("m_nFlag", list(bones, |_| Value::UInt(0))),
                ("m_bonePosParent", list(bones, |b| floats(&b.2))),
                ("m_boneRotParent", list(bones, |_| floats(&[0.0, 0.0, 0.0, 1.0]))),
                ("m_boneScaleParent", list(bones, |_| d(1.0))),
            ]),
        ),
        ("m_remappingTable", ints(meshes.iter().map(|m| m.bone))),
        ("m_remappingTableStarts", list(0..n as u64, Value::UInt)),
    ]);
    let ctrl = obj(vec![("embedded_meshes", Value::Array(entries))]);
    let mut buf = ResourceBuf::new(1);
    for (kind, b) in blocks {
        buf.push(kind, b).unwrap();
    }
    for (kind, v) in more.iter().chain(&[(FourCC(*b"CTRL"), ctrl), (FourCC::DATA, data)]) {
        buf.push(*kind, kv3(v)).unwrap();
    }
    buf.encode()
}
