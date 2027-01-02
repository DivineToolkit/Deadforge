//! Hand-made models for tests, here and in the app.

use s2_kv3::{Compression, Document, Node, Val, Value, WireType};
use s2_resource::{FourCC, Resource};

use super::{f, fs, node_mut, obj, u, us};

/// The model file with these blocks replaced, or added at the end.
pub(super) fn rebuild(res: &Resource, put: Vec<(FourCC, Vec<u8>)>) -> Result<Vec<u8>, String> {
    let mut buf = res.to_buf();
    for (kind, data) in put {
        match buf.find(kind) {
            Some(i) => buf.replace(i, data),
            None => buf.push(kind, data).map(|_| ()),
        }
        .map_err(|e| e.to_string())?;
    }
    Ok(buf.encode())
}

/// A model with a skirt node whose physics holds a typed list with `items` entries; none is how older builds of this app wrote it.
pub(super) fn small_model_with(items: usize, with_ctrl: bool) -> Vec<u8> {
    let text = |s: &str| Value::String(s.into());
    let pose = |z: f64| fs(&[0.0, 0.0, z, 1.0, 0.0, 0.0, 0.0, 1.0]);
    let integrator =
        |g: f64| obj(vec![("flPointDamping", f(0.0)), ("flAnimationForceAttraction", f(0.5)), ("flAnimationVertexAttraction", f(0.5)), ("flGravity", f(g))]);
    let fe = obj(vec![
        ("m_nNodeCount", u(2)),
        ("m_nStaticNodes", u(1)),
        ("m_nRotLockStaticNodes", u(0)),
        ("m_nFirstPositionDrivenNode", u(2)),
        ("m_CtrlName", Value::Array(vec![text("pelvis"), text("skirt_1")])),
        ("m_CtrlHash", Value::Array(vec![u(0), u(1)])),
        ("m_InitPose", Value::Array(vec![pose(0.0), pose(-10.0)])),
        ("m_SkelParents", Value::Array(vec![Value::Int(-1), Value::Int(0)])),
        ("m_NodeInvMasses", fs(&[0.0, 1.0])),
        ("m_NodeIntegrator", Value::Array(vec![integrator(0.0), integrator(360.0)])),
        ("m_NodeCollisionRadii", fs(&[1.0])),
        ("m_DynNodeFriction", fs(&[0.5])),
        ("m_DynNodeWindBases", Value::Array(vec![obj(vec![("nNodeX0", u(0)), ("nNodeX1", u(0)), ("nNodeY0", u(0)), ("nNodeY1", u(0))])])),
        ("m_AnimStrayRadii", Value::Array(vec![obj(vec![("nNode", us(&[1, 1])), ("flMaxDist", f(5.0)), ("flRelaxationFactor", f(1.0))])])),
        // The settings and the one-leaf collision tree every game file has.
        ("m_nStaticNodeFlags", u(0)),
        ("m_nDynamicNodeFlags", u(0x2080)),
        ("m_nExtraIterations", u(0)),
        ("m_nExtraGoalIterations", u(0)),
        ("m_flDefaultGravityScale", f(1.0)),
        ("m_flAddWorldCollisionRadius", f(0.0)),
        ("m_TreeParents", us(&[0])),
        ("m_TreeCollisionMasks", us(&[15])),
        ("m_TreeChildren", Value::Array(vec![])),
    ]);
    let mut phys = Node::from_value(&obj(vec![("m_pFeModel", fe)]), s2_kv3::Version::V5).unwrap();
    let free = Node::new(WireType::ArrayTypedAux, Val::Typed(s2_kv3::Typed { elem: WireType::Int64One, flag: None, items: vec![Val::None; items] }));
    match &mut node_mut(&mut phys, "m_pFeModel").unwrap().value {
        Val::Object(m) => m.push(("m_FreeNodes".into(), free)),
        _ => unreachable!(),
    }
    let header = s2_kv3::Header { version: s2_kv3::Version::V5, format: s2_kv3::Guid::GENERIC, compression: Compression::None, dict_id: 0 };
    let phys = Document::new(header, phys).encode().unwrap();
    let skeleton = obj(vec![
        ("m_boneName", Value::Array(vec![text("pelvis"), text("skirt_1")])),
        ("m_nParent", Value::Array(vec![Value::Int(-1), Value::Int(0)])),
        ("m_nFlag", Value::Array(vec![u(0), u(0)])),
        ("m_bonePosParent", Value::Array(vec![fs(&[0.0, 0.0, 0.0]), fs(&[0.0, 0.0, -10.0])])),
        ("m_boneRotParent", Value::Array(vec![fs(&[0.0, 0.0, 0.0, 1.0]), fs(&[0.0, 0.0, 0.0, 1.0])])),
        ("m_boneScaleParent", fs(&[1.0, 1.0])),
        ("m_boneSphere", fs(&[0.0, 0.0])),
    ]);
    let data = Document::new(header, Node::from_value(&obj(vec![("m_modelSkeleton", skeleton)]), s2_kv3::Version::V5).unwrap()).encode().unwrap();
    let mut buf = s2_resource::ResourceBuf::new(0);
    buf.push(FourCC::DATA, data).unwrap();
    buf.push(FourCC::PHYS, phys).unwrap();
    if with_ctrl {
        let ctrl = obj(vec![("embedded_physics", obj(vec![("phys_data_block", u(1))]))]);
        buf.push(FourCC::CTRL, Document::new(header, Node::from_value(&ctrl, s2_kv3::Version::V5).unwrap()).encode().unwrap()).unwrap();
    }
    buf.encode()
}

/// A small model with a skirt that has physics.
pub fn small_model(items: usize) -> Vec<u8> {
    small_model_with(items, true)
}

/// `small_model` whose physics block is cut short.
pub fn cut_model() -> Vec<u8> {
    let small = small_model(1);
    let res = Resource::parse(&small).unwrap();
    let phys = res.find(FourCC::PHYS).unwrap().1;
    rebuild(&res, vec![(FourCC::PHYS, phys[..phys.len() - 8].to_vec())]).unwrap()
}

/// Haze with a few bytes of its `kind` block changed: the `want`-th of the review's fixed sequence.
pub fn damaged(game: &[u8], kind: FourCC, want: usize) -> Vec<u8> {
    let res = Resource::parse(game).unwrap();
    let (at, block) = res.find(kind).unwrap();
    let d = s2_kv3::decode(block).unwrap();
    let mut header = d.header;
    header.compression = Compression::None;
    let plain = Document::new(header, d.root.clone()).encode().unwrap();
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for it in 0.. {
        let mut b = plain.clone();
        for _ in 0..(1 + rnd() % 4) {
            let i = (rnd() as usize) % b.len();
            b[i] = rnd() as u8;
        }
        if it == want {
            let mut buf = res.to_buf();
            buf.replace(at, b).unwrap();
            return buf.encode();
        }
    }
    unreachable!()
}
