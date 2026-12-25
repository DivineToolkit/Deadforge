//! What is around an effect: flat ground, and what the game's models know of themselves.

use std::collections::BTreeMap;
use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex, PoisonError};

use s2_particle_sim::world::{FlatGround, Hit, Ray, World};
use s2_resource::{FourCC, Resource};

use crate::{compiled, texture, Files};

/// What was read of files, by their paths; `None` for a file that says nothing.
type Known<T> = Mutex<BTreeMap<String, Option<Vec<T>>>>;

pub(crate) struct Scene {
    files: Arc<dyn Files>,
    /// The sequences of models.
    names: Known<String>,
    /// How long the sequences of textures take.
    times: Known<f32>,
}

impl Scene {
    pub fn new(files: Arc<dyn Files>) -> Arc<Scene> {
        Arc::new(Scene { files, names: Mutex::default(), times: Mutex::default() })
    }

    /// Reads each file once.
    fn ask<T: Clone>(&self, known: &Known<T>, name: &str, read: impl FnOnce(&[u8]) -> Option<Vec<T>>) -> Option<Vec<T>> {
        let mut known = known.lock().unwrap_or_else(PoisonError::into_inner);
        known.entry(compiled(name)).or_insert_with_key(|name| read(&self.files.read(name).ok()?)).clone()
    }
}

impl Debug for Scene {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("Scene")
    }
}

impl World for Scene {
    fn trace(&self, ray: &Ray) -> Option<Hit> {
        FlatGround::default().trace(ray)
    }

    fn sequences(&self, model: &str) -> Option<Vec<String>> {
        self.ask(&self.names, model, names)
    }

    fn sequence_times(&self, texture: &str) -> Option<Vec<f32>> {
        self.ask(&self.times, texture, texture::times)
    }
}

/// The sequences of a compiled model, in its order; none when it has no such block.
pub(crate) fn names(vmdl: &[u8]) -> Option<Vec<String>> {
    let file = Resource::parse(vmdl).ok()?;
    let Some((_, block)) = file.find(FourCC(*b"ASEQ")) else { return Some(Vec::new()) };
    let all = s2_kv3::decode(block).ok()?.to_value();
    let of = all.get("m_localSequenceNameArray").and_then(|v| v.as_array()).unwrap_or_default();
    // One without a name keeps its number.
    Some(of.iter().map(|n| n.as_str().unwrap_or_default().to_owned()).collect())
}

#[cfg(test)]
mod tests {
    use s2_kv3::{Compression, Document, Guid, Header, Version};
    use s2_resource::ResourceBuf;

    use super::*;
    use crate::testutil::{arr, obj, s, sheet, Memory};

    #[test]
    fn a_model_says_its_sequences_in_order() {
        let header = Header { version: Version::V5, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        let block = obj(vec![("m_localSequenceNameArray", arr(vec![s("open"), s("close")]))]);
        let model = |blocks: &[FourCC]| {
            let mut buf = ResourceBuf::new(1);
            blocks.iter().for_each(|b| _ = buf.push(*b, Document::new(header, block.clone()).encode().unwrap()).unwrap());
            buf.encode()
        };
        let files = [("a.vmdl_c", model(&[FourCC::DATA, FourCC(*b"ASEQ")])), ("b.vmdl_c", model(&[FourCC::DATA]))];
        let scene = Scene::new(Arc::new(Memory(files.map(|(n, b)| (n.to_owned(), b)).into())));
        assert_eq!(scene.sequences("a.vmdl"), Some(vec!["open".to_owned(), "close".to_owned()]));
        assert_eq!((scene.sequences("b.vmdl"), scene.sequences("c.vmdl")), (Some(Vec::new()), None));
    }

    #[test]
    fn a_sheet_says_how_long_its_sequences_take() {
        // It counts more sequences than it has.
        let mut torn = sheet(&[30.0, 12.5]);
        let count = torn.windows(8).rposition(|w| *w == [1, 0, 0, 0, 2, 0, 0, 0]).unwrap() + 4;
        torn[count] = 200;
        assert!(s2_texture::Texture::parse(&torn).unwrap().sheet().unwrap().is_err());
        let files = [("torn", torn), ("a", sheet(&[30.0, 12.5])), ("b", crate::testutil::texture()), ("bad", vec![1; 40])];
        let scene = Scene::new(Arc::new(Memory(files.map(|(n, b)| (format!("{n}.vtex_c"), b)).into())));
        assert_eq!(scene.sequence_times("a.vtex"), Some(vec![30.0, 12.5]));
        assert_eq!(scene.sequence_times("b.vtex"), Some(Vec::new()), "read, and without a sheet");
        for name in ["bad.vtex", "torn.vtex", "missing.vtex"] {
            assert_eq!(scene.sequence_times(name), None, "{name}");
        }
    }
}
