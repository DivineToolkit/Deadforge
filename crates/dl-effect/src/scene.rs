//! What is around an effect: flat ground, and what the game's models know of themselves.

use std::collections::BTreeMap;
use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex, PoisonError};

use s2_particle_sim::world::{FlatGround, Hit, Ray, World};
use s2_resource::{FourCC, Resource};

use crate::{compiled, Files};

pub(crate) struct Scene {
    files: Arc<dyn Files>,
    /// The sequences of the models asked for so far.
    known: Mutex<BTreeMap<String, Option<Vec<String>>>>,
}

impl Scene {
    pub fn new(files: Arc<dyn Files>) -> Arc<Scene> {
        Arc::new(Scene { files, known: Mutex::default() })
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
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.entry(compiled(model)).or_insert_with_key(|name| names(&self.files.read(name).ok()?)).clone()
    }
}

/// The sequences of a compiled model, in its order; none when it has no such block.
fn names(vmdl: &[u8]) -> Option<Vec<String>> {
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
    use crate::testutil::{arr, obj, s, Memory};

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
}
