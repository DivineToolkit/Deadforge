//! Writes a binary glTF 2 file. Knows nothing about the game's formats.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{json, Value};

use crate::PreviewError;

/// What a buffer view is for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Use {
    Vertex,
    Index,
    Data,
}

/// The lists a caller fills itself.
#[derive(Clone, Copy)]
pub(crate) enum List {
    Nodes,
    Meshes,
    Skins,
    Materials,
    Animations,
}

impl List {
    const fn key(self) -> &'static str {
        match self {
            List::Nodes => "nodes",
            List::Meshes => "meshes",
            List::Skins => "skins",
            List::Materials => "materials",
            List::Animations => "animations",
        }
    }
}

const FLOAT: u32 = 5126;
const UINT: u32 = 5125;
const USHORT: u32 = 5123;

#[derive(Default)]
pub(crate) struct Glb {
    lists: BTreeMap<&'static str, Vec<Value>>,
    pictures: HashMap<String, usize>,
    extensions: BTreeSet<&'static str>,
    bin: Vec<u8>,
}

fn bad(why: &str) -> PreviewError {
    PreviewError::Decode(why.into())
}

impl Glb {
    pub fn new() -> Self {
        Self::default()
    }

    fn add(&mut self, key: &'static str, v: Value) -> usize {
        let list = self.lists.entry(key).or_default();
        list.push(v);
        list.len() - 1
    }

    pub fn push(&mut self, list: List, v: Value) -> usize {
        self.add(list.key(), v)
    }

    /// How many a list holds: the index the next one gets.
    pub fn len(&self, list: List) -> usize {
        self.lists.get(list.key()).map_or(0, Vec::len)
    }

    // Every view starts on 4 bytes.
    fn view(&mut self, use_: Use, bytes: impl Iterator<Item = u8>) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let at = self.bin.len();
        self.bin.extend(bytes);
        let mut v = json!({ "buffer": 0, "byteOffset": at, "byteLength": self.bin.len() - at });
        match use_ {
            Use::Vertex => v["target"] = 34962.into(),
            Use::Index => v["target"] = 34963.into(),
            Use::Data => {}
        }
        self.add("bufferViews", v)
    }

    /// A float accessor; `bounds` writes min and max.
    pub fn floats<const N: usize>(&mut self, rows: &[[f32; N]], use_: Use, bounds: bool) -> Result<usize, PreviewError> {
        let kind = match N {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            16 => "MAT4",
            _ => return Err(bad("a list has rows of a size no file can hold")),
        };
        if rows.is_empty() {
            return Err(bad("a list of the model is empty"));
        }
        if rows.iter().flatten().any(|x| !x.is_finite()) {
            return Err(bad("the model holds a number that is not finite"));
        }
        let view = self.view(use_, rows.iter().flatten().flat_map(|x| x.to_le_bytes()));
        let mut a = json!({ "bufferView": view, "componentType": FLOAT, "count": rows.len(), "type": kind });
        if bounds {
            let end = |pick: fn(f32, f32) -> f32| rows.iter().skip(1).fold(rows[0], |b, r| std::array::from_fn(|k| pick(b[k], r[k])));
            a["min"] = end(f32::min).to_vec().into();
            a["max"] = end(f32::max).to_vec().into();
        }
        Ok(self.add("accessors", a))
    }

    pub fn joints(&mut self, rows: &[[u16; 4]]) -> Result<usize, PreviewError> {
        if rows.is_empty() {
            return Err(bad("a list of the model is empty"));
        }
        let view = self.view(Use::Vertex, rows.iter().flatten().flat_map(|x| x.to_le_bytes()));
        Ok(self.add("accessors", json!({ "bufferView": view, "componentType": USHORT, "count": rows.len(), "type": "VEC4" })))
    }

    pub fn triangles(&mut self, t: &[[u32; 3]]) -> Result<usize, PreviewError> {
        if t.is_empty() {
            return Err(bad("a list of the model is empty"));
        }
        let view = self.view(Use::Index, t.iter().flatten().flat_map(|x| x.to_le_bytes()));
        Ok(self.add("accessors", json!({ "bufferView": view, "componentType": UINT, "count": t.len() * 3, "type": "SCALAR" })))
    }

    /// A texture of this PNG; the same `key` gives the same texture.
    pub fn picture(&mut self, key: &str, png: &[u8]) -> usize {
        if let Some(&t) = self.pictures.get(key) {
            return t;
        }
        let view = self.view(Use::Data, png.iter().copied());
        let image = self.add("images", json!({ "bufferView": view, "mimeType": "image/png" }));
        let texture = self.add("textures", json!({ "source": image }));
        self.pictures.insert(key.to_string(), texture);
        texture
    }

    pub fn extension(&mut self, name: &'static str) {
        self.extensions.insert(name);
    }

    pub fn finish(mut self, roots: Vec<usize>) -> Result<Vec<u8>, PreviewError> {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let mut j = json!({ "asset": { "version": "2.0", "generator": "Deadforge" }, "scene": 0 });
        j["scenes"] = if roots.is_empty() { json!([{}]) } else { json!([{ "nodes": roots }]) };
        j["buffers"] = json!([{ "byteLength": self.bin.len() }]);
        if self.bin.is_empty() {
            // A buffer of no bytes is not allowed.
            self.bin.resize(4, 0);
            j["buffers"][0]["byteLength"] = 4.into();
        }
        for (k, list) in std::mem::take(&mut self.lists) {
            j[k] = list.into();
        }
        if !self.extensions.is_empty() {
            j["extensionsUsed"] = self.extensions.iter().copied().collect();
        }
        let mut json = serde_json::to_vec(&j).map_err(|e| PreviewError::Decode(e.to_string()))?;
        json.resize(json.len().next_multiple_of(4), b' ');
        let big = |_| bad("the model is too large for a .glb");
        let total = u32::try_from(28 + json.len() + self.bin.len()).map_err(big)?;
        let mut out = Vec::with_capacity(28 + json.len() + self.bin.len());
        out.extend_from_slice(b"glTF");
        for x in [2, total, json.len() as u32, 0x4E4F_534A] {
            out.extend_from_slice(&x.to_le_bytes());
        }
        out.extend_from_slice(&json);
        out.extend_from_slice(&(self.bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&self.bin);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::glb_pack;

    fn triangle(name: &str) -> Glb {
        let mut g = Glb::new();
        let p = g.floats(&[[0.0, 0.0, 0.0], [1.0, 0.0, -2.0], [0.0, 3.0, 0.0]], Use::Vertex, true).unwrap();
        let i = g.triangles(&[[0, 1, 2]]).unwrap();
        let mesh = g.push(List::Meshes, json!({ "name": name, "primitives": [{ "attributes": { "POSITION": p }, "indices": i }] }));
        g.push(List::Nodes, json!({ "mesh": mesh }));
        g
    }

    /// The file through the disk cache's packing and back.
    fn packed(glb: &[u8]) -> Vec<u8> {
        let mut kept = Vec::new();
        let small = glb_pack::split(glb, |p| {
            kept.push(p.png.to_vec());
            Some(glb_pack::stored((kept.len() - 1).to_string(), p.png))
        })
        .expect("the packer takes it");
        glb_pack::join(&small, |n| kept.get(n.parse::<usize>().ok()?).cloned()).expect("and gives it back")
    }

    #[test]
    fn a_triangle_reads_back() {
        let glb = triangle("t").finish(vec![0]).unwrap();
        for file in [&glb, &packed(&glb)] {
            let g = gltf::Gltf::from_slice(file).unwrap();
            let blob = g.blob.as_deref().unwrap();
            let p = g.document.meshes().next().unwrap().primitives().next().unwrap();
            let r = p.reader(|_| Some(blob));
            assert_eq!(r.read_positions().unwrap().collect::<Vec<_>>(), [[0.0, 0.0, 0.0], [1.0, 0.0, -2.0], [0.0, 3.0, 0.0]]);
            assert_eq!(r.read_indices().unwrap().into_u32().collect::<Vec<_>>(), [0, 1, 2]);
            assert_eq!((p.bounding_box().min, p.bounding_box().max), ([0.0, 0.0, -2.0], [1.0, 3.0, 0.0]));
            assert_eq!(g.document.default_scene().unwrap().nodes().count(), 1);
        }
    }

    #[test]
    fn every_length_is_padded() {
        for extra in 0..4 {
            let mut g = triangle(&"n".repeat(1 + extra));
            g.picture("p", &vec![7; 5 + extra]);
            let glb = g.finish(vec![0]).unwrap();
            assert_eq!(glb.len() % 4, 0);
            let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
            assert_eq!((n % 4, u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize), (0, glb.len()));
            let g = gltf::Gltf::from_slice(&glb).unwrap();
            let view = g.document.views().last().unwrap();
            assert_eq!((view.offset() % 4, view.length()), (0, 5 + extra));
            gltf::Gltf::from_slice(&packed(&glb)).unwrap();
        }
    }

    #[test]
    fn one_key_is_one_picture() {
        let mut g = triangle("t");
        assert_eq!([g.picture("a", b"1"), g.picture("b", b"2"), g.picture("a", b"3")], [0, 1, 0]);
        let glb = g.finish(vec![0]).unwrap();
        assert_eq!(gltf::Gltf::from_slice(&glb).unwrap().document.images().count(), 2);
    }

    #[test]
    fn numbers_a_file_cannot_hold_are_refused() {
        for x in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let e = Glb::new().floats(&[[0.0], [x]], Use::Data, true).unwrap_err().to_string();
            assert!(e.contains("not finite"), "{e}");
        }
        assert!(Glb::new().floats::<3>(&[], Use::Vertex, true).is_err());
    }

    #[test]
    fn a_file_of_nothing_is_still_one() {
        let mut g = Glb::new();
        g.push(List::Nodes, json!({}));
        let glb = g.finish(vec![0]).unwrap();
        for file in [&glb, &packed(&glb)] {
            let g = gltf::Gltf::from_slice(file).unwrap();
            assert_eq!((g.document.meshes().count(), g.document.skins().count(), g.document.animations().count()), (0, 0, 0));
        }
    }
}
