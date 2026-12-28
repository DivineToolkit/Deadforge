//! Small hand-made effects, textures and a reader for the replies.

use std::collections::BTreeMap;
use std::sync::Arc;

use s2_kv3::{Compression, Document, Flag, Guid, Header, Node, Val, Version, WireType};
use s2_particle::{Format, LATEST};
use s2_resource::{FourCC, ResourceBuf};

use crate::packet::{PARAMS, TEXTURE_PARAMS};
use crate::Files;

pub const PATH: &str = "particles/test.vpcf_c";
pub const GLOW: &str = "materials/glow.vtex";

#[derive(Default)]
pub struct Memory(pub BTreeMap<String, Vec<u8>>);

impl Files for Memory {
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        self.0.get(path).cloned().ok_or_else(|| "not found".into())
    }
    fn has(&self, path: &str) -> bool {
        self.0.contains_key(path)
    }
}

pub fn s(v: &str) -> Node {
    Node::new(WireType::String, Val::String(v.into()))
}
pub fn res(v: &str) -> Node {
    Node { ty: WireType::String, flag: Some(Flag::Resource), value: Val::String(v.into()) }
}
pub fn int(v: i64) -> Node {
    Node::new(WireType::Int32, Val::Int(v))
}
pub fn num(v: f64) -> Node {
    Node::new(WireType::Double, Val::Double(v))
}
pub fn yes() -> Node {
    Node::new(WireType::True, Val::None)
}
pub fn arr(items: Vec<Node>) -> Node {
    Node::new(WireType::Array, Val::Array(items))
}
pub fn obj(members: Vec<(&str, Node)>) -> Node {
    Node::new(WireType::Object, Val::Object(members.into_iter().map(|(k, n)| (k.to_owned(), n)).collect()))
}
pub fn class(name: &str, mut members: Vec<(&str, Node)>) -> Node {
    members.insert(0, ("_class", s(name)));
    obj(members)
}

/// `count` sprites with this texture that live half a second.
pub fn burst(count: i64, texture: &str) -> Vec<(&'static str, Node)> {
    let life = class("C_INIT_InitFloat", vec![("m_nOutputField", int(1)), ("m_InputValue", num(0.5))]);
    let place = class("C_INIT_CreateWithinSphereTransform", vec![("m_fRadiusMax", num(20.0))]);
    let sprite = class("C_OP_RenderSprites", vec![("m_nOutputBlendMode", int(1)), ("m_vecTexturesInput", arr(vec![obj(vec![("m_hTexture", res(texture))])]))]);
    vec![
        ("m_nMaxParticles", int(count)),
        ("m_Emitters", arr(vec![class("C_OP_InstantaneousEmitter", vec![("m_nParticlesToEmit", num(count as f64))])])),
        ("m_Initializers", arr(vec![life, place])),
        ("m_Operators", arr(vec![class("C_OP_Decay", vec![])])),
        ("m_Renderers", arr(vec![sprite])),
    ]
}

pub fn effect(members: Vec<(&str, Node)>) -> Vec<u8> {
    effect_of(LATEST, members)
}

/// In the format of a version.
pub fn effect_of(version: u8, members: Vec<(&str, Node)>) -> Vec<u8> {
    let mut all = vec![("m_nBehaviorVersion", int(12))];
    all.extend(members);
    let format = Format::Vpcf(version).guid().unwrap_or(Guid::GENERIC);
    let header = Header { version: Version::V5, format, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::DATA, Document::new(header, class("CParticleSystemDefinition", all)).encode().unwrap()).unwrap();
    buf.encode()
}

pub fn texture() -> Vec<u8> {
    let image = s2_texture::Image::rgba8(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    s2_texture::png_texture(&image, s2_texture::Flags(0)).unwrap()
}

/// One texel with a sheet whose sequences, without frames, take these times.
pub fn sheet(times: &[f32]) -> Vec<u8> {
    let sequences = times.iter().flat_map(|t| [0, 0, 0, 0, t.to_bits(), 0, 0, 0]);
    let sheet: Vec<u32> = [1, times.len() as u32].into_iter().chain(sequences).collect();
    texel(2, &words(&sheet))
}

/// One texel that moves another texture by so many pixels.
pub fn moving(pixels: i16) -> Vec<u8> {
    texel(3, &[&[0, 0, 1, 0, 1, 0][..], &pixels.to_le_bytes()].concat())
}

fn words(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// One texel with a piece of extra data of this kind.
fn texel(kind: u32, extra: &[u8]) -> Vec<u8> {
    // The version, the flags and the reflectivity; then the size, the format and the number of mips.
    let mut data = [&1u16.to_le_bytes()[..], &[0; 18]].concat();
    data.extend([1u16; 3].iter().flat_map(|v| v.to_le_bytes()));
    data.extend([4, 1, 0, 0, 0, 0]);
    // The extra data comes right after its entry.
    data.extend(words(&[8, 1, kind, 8, extra.len() as u32]));
    data.extend(extra);
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::DATA, data).unwrap();
    buf.set_tail(vec![255; 4]);
    buf.encode()
}

/// A material with these switches and textures.
pub fn material(shader: &str, ints: &[(&str, i64)], textures: &[(&str, &str)]) -> Vec<u8> {
    material_with(shader, ints, textures, Vec::new())
}

/// A material for the floor whose picture repeats.
pub fn sized(ints: &[(&str, i64)], [x, y]: [f64; 2]) -> Vec<u8> {
    let tile = obj(vec![("m_name", s("g_vTileSize")), ("m_value", arr([x, y, 0.0, 0.0].map(num).into()))]);
    material_with("projected_decals.vfx", ints, &[], vec![tile])
}

fn material_with(shader: &str, ints: &[(&str, i64)], textures: &[(&str, &str)], vectors: Vec<Node>) -> Vec<u8> {
    let ints = ints.iter().map(|(n, v)| obj(vec![("m_name", s(n)), ("m_nValue", int(*v))])).collect();
    let textures = textures.iter().map(|(n, t)| obj(vec![("m_name", s(n)), ("m_pValue", res(t))])).collect();
    let mut all = vec![
        ("m_materialName", s("test.vmat")),
        ("m_shaderName", s(shader)),
        ("m_intParams", arr(ints)),
        ("m_textureParams", arr(textures)),
        ("m_vectorParams", arr(vectors)),
    ];
    let empty = ["m_floatParams", "m_dynamicParams", "m_dynamicTextureParams", "m_intAttributes", "m_floatAttributes"];
    let rest = ["m_vectorAttributes", "m_textureAttributes", "m_stringAttributes", "m_renderAttributesUsed"];
    all.extend(empty.into_iter().chain(rest).map(|n| (n, arr(Vec::new()))));
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::DATA, Document::new(header, obj(all)).encode().unwrap()).unwrap();
    buf.encode()
}

/// A model without meshes; `cloth` is what its physics hold for that.
pub fn model(cloth: Node) -> Vec<u8> {
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    let physics = obj(vec![("m_pFeModel", cloth)]);
    let control = obj(vec![("embedded_meshes", arr(Vec::new())), ("embedded_physics", obj(vec![("phys_data_block", int(0))]))]);
    let mut buf = ResourceBuf::new(1);
    for (kind, root) in [(FourCC::PHYS, physics), (FourCC::CTRL, control), (FourCC::DATA, obj(vec![("m_name", s("m.vmdl"))]))] {
        buf.push(kind, Document::new(header, root).encode().unwrap()).unwrap();
    }
    buf.encode()
}

/// A file of the game's data.
pub fn vdata(members: Vec<(&str, Node)>) -> Vec<u8> {
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::DATA, Document::new(header, obj(members)).encode().unwrap()).unwrap();
    buf.encode()
}

/// The effect at [`PATH`] beside the texture [`GLOW`].
pub fn files(members: Vec<(&str, Node)>) -> Arc<Memory> {
    Arc::new(Memory(BTreeMap::from([(PATH.to_owned(), effect(members)), (format!("{GLOW}_c"), texture())])))
}

#[derive(Debug, PartialEq)]
pub struct Frame {
    pub tick: u32,
    pub seconds: f32,
    /// Particles alive in each system.
    pub alive: Vec<u32>,
    pub ended: bool,
    pub broken: u32,
    /// Renderer and number of records.
    pub batches: Vec<(u32, u32)>,
    /// The radius and the place of every record.
    pub sizes: Vec<f32>,
    pub places: Vec<[f32; 3]>,
    pub ages: Vec<f32>,
    /// How far each batch bends what is behind it.
    pub bends: Vec<f32>,
    pub sort: [f32; 4],
}

/// The generation and the frames of a reply, which must have no byte too many.
pub fn read(b: &[u8]) -> (u32, Vec<Frame>) {
    let mut at = 0;
    let mut next = || {
        at += 4;
        u32::from_le_bytes(b[at - 4..at].try_into().unwrap())
    };
    assert_eq!(next(), crate::packet::FRAMES);
    let (generation, count) = (next(), next() & !crate::packet::STALE);
    let mut frames = Vec::new();
    for _ in 0..count {
        let (tick, seconds, all, ended, broken) = (next(), f32::from_bits(next()), next(), next() == 1, next());
        let sort = std::array::from_fn(|_| f32::from_bits(next()));
        let alive: Vec<u32> = (0..next()).map(|_| next()).collect();
        assert_eq!(alive.iter().sum::<u32>(), all);
        let batches = next();
        let (mut found, mut sizes, mut places) = (Vec::new(), Vec::new(), Vec::new());
        let (mut ages, mut bends) = (Vec::new(), Vec::new());
        for _ in 0..batches {
            assert_eq!(next(), 0, "only sprites");
            let (renderer, textures, records) = (next(), next(), next());
            bends.extend((0..PARAMS).map(|_| f32::from_bits(next())).last());
            (0..textures as usize * TEXTURE_PARAMS).for_each(|_| _ = next());
            for _ in 0..records {
                let r: Vec<f32> = (0..19).map(|_| f32::from_bits(next())).collect();
                ages.push(r[2]);
                sizes.push(r[15]);
                places.push([r[9], r[10], r[11]]);
            }
            found.push((renderer, records));
        }
        frames.push(Frame { tick, seconds, alive, ended, broken, batches: found, sizes, places, ages, bends, sort });
    }
    assert_eq!(at, b.len());
    (generation, frames)
}

/// A snapshot of `count` points, each with a radius of 3.
pub fn snapshot(count: u16) -> Vec<u8> {
    let data = 3.0_f32.to_le_bytes().repeat(count.into());
    let size = 4 * u32::from(count);
    let radius = obj(vec![("name", s("radius")), ("type", s("float")), ("data_offset", int(0)), ("data_size", int(size.into()))]);
    let root = obj(vec![("num_particles", int(count.into())), ("attributes", arr(vec![radius]))]);
    let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
    let mut buf = ResourceBuf::new(1);
    buf.push(FourCC::DATA, Document::new(header, root).encode().unwrap()).unwrap();
    // The top bit says that the bytes are stored as they are.
    buf.push(FourCC::SNAP, [&(size | 0x8000_0000).to_le_bytes()[..], &data].concat()).unwrap();
    buf.encode()
}
