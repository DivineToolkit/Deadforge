//! KV3 value -> JSON tree, read side only.
//!
//! Numbers become JSON floats and blobs and non-finite doubles become null, the shape the page
//! and the color scan have always read. This tree is for reading only; it is NOT enough to write
//! a file back out.

use crate::Patched;
use s2_kv3::{patch, Number, Path, Seg, Value as Kv};
use serde_json::{Map, Value};

/// A heap limit for decodes that run on many threads at once (the largest block in the game needs 65.9 MiB).
pub const PARALLEL_MAX_HEAP: u64 = 96 << 20;

/// The DATA block of a compiled file as a JSON tree.
pub fn data_json(bytes: &[u8], max_heap: Option<u64>) -> Result<Value, String> {
    let doc = s2_resource::kv3::data_document(bytes, s2_kv3::DecodeOptions { max_heap_bytes: max_heap, ..Default::default() }).map_err(|e| e.to_string())?;
    Ok(to_json(&doc.to_value()))
}

pub fn to_json(v: &Kv) -> Value {
    match v {
        Kv::Object(pairs) => {
            let mut m = Map::new();
            for (k, child) in pairs {
                m.insert(k.clone(), to_json(child));
            }
            Value::Object(m)
        }
        Kv::Array(items) => Value::Array(items.iter().map(to_json).collect()),
        Kv::String(s) => Value::String(s.clone()),
        Kv::Bool(b) => Value::Bool(*b),
        other => other.as_f64().and_then(serde_json::Number::from_f64).map(Value::Number).unwrap_or(Value::Null),
    }
}

/// The whole particle file as pretty JSON text (cut at `max` bytes), for looking at what is
/// really in it when the color scan finds nothing.
pub fn raw_json(bytes: &[u8], max: usize) -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(&data_json(bytes, None)?).map_err(|e| e.to_string())?;
    if text.len() > max {
        let mut cut = max;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("\n... cut ...");
    }
    Ok(text)
}

/// The file with these numbers written into its DATA block, and the edits that could not be made.
fn apply(bytes: &[u8], edits: &[(Path, Number)]) -> Result<(Vec<u8>, Vec<Path>), String> {
    let res = s2_resource::Resource::parse(bytes).map_err(|e| e.to_string())?;
    let p = patch::set_numbers(res.data().map_err(|e| e.to_string())?, edits).map_err(|e| e.to_string())?;
    let mut out = res.to_buf();
    out.replace_kind(s2_resource::FourCC::DATA, p.bytes).map_err(|e| e.to_string())?;
    Ok((out.encode(), p.skipped.into_iter().map(|(path, _)| path).collect()))
}

/// Make a compiled particle system draw nothing: its emitters emit no particles (counts and
/// rates set to 0), it starts with none, and its constant color is fully transparent. Only
/// numbers are changed, so the file stays a valid particle file the game loads (an empty
/// system rather than a missing file, which the game would complain about).
/// `changed` = how many numbers were set; 0 means there was nothing to switch off.
pub fn hide_vpcf(bytes: &[u8]) -> Result<Patched, String> {
    let root = s2_resource::kv3::data_document(bytes, Default::default()).map_err(|e| e.to_string())?.to_value();
    let mut edits: Vec<(Path, Number)> = Vec::new();
    let zero = |path: Path, v: &Kv, edits: &mut Vec<(Path, Number)>| {
        let n = match v {
            Kv::Int(_) | Kv::UInt(_) => Number::Int(0),
            Kv::Double(_) => Number::Double(0.0),
            _ => return,
        };
        if v.as_f64() != Some(0.0) {
            edits.push((path, n));
        }
    };
    // Every literal / random / output number inside the emitters.
    fn walk(v: &Kv, path: &Path, f: &mut dyn FnMut(Path, &Kv)) {
        match v {
            Kv::Object(pairs) => {
                for (k, c) in pairs {
                    walk(c, &path.clone().key(k.as_str()), f);
                }
            }
            Kv::Array(items) => {
                for (i, c) in items.iter().enumerate() {
                    walk(c, &path.clone().index(i), f);
                }
            }
            other => f(path.clone(), other),
        }
    }
    const KEYS: [&str; 5] = ["m_flLiteralValue", "m_flRandomMin", "m_flRandomMax", "m_flOutput0", "m_flOutput1"];
    if let Kv::Object(pairs) = &root {
        for (k, v) in pairs {
            match k.as_str() {
                "m_Emitters" => {
                    walk(v, &Path::root().key(k.as_str()), &mut |p, leaf| {
                        if let Some(Seg::Key(last)) = p.segs().last() {
                            if KEYS.contains(&last.as_str()) {
                                zero(p.clone(), leaf, &mut edits);
                            }
                        }
                    });
                }
                "m_nInitialParticles" => zero(Path::root().key(k.as_str()), v, &mut edits),
                "m_ConstantColor" => {
                    if let Some(a) = v.as_array().and_then(|items| items.get(3)) {
                        zero(Path::root().key(k.as_str()).index(3), a, &mut edits);
                    }
                }
                _ => {}
            }
        }
    }
    if edits.is_empty() {
        return Ok(Patched { bytes: bytes.to_vec(), changed: 0, skipped: 0 });
    }
    let (out, skipped) = apply(bytes, &edits)?;
    s2_resource::kv3::data_document(&out, Default::default()).map_err(|e| format!("hidden file does not read back: {e}"))?;
    Ok(Patched { bytes: out, changed: edits.len() - skipped.len(), skipped: skipped.len() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Typed, Val, Version, WireType};
    use s2_resource::{FourCC, ResourceBuf};

    const LZ4: Compression = Compression::Lz4 { frame_size: 16384 };

    // A compiled file whose DATA block holds `root`.
    fn file(version: Version, compression: Compression, root: Node) -> Vec<u8> {
        let header = Header { version, format: Guid::GENERIC, compression, dict_id: 0 };
        let mut buf = ResourceBuf::new(0);
        buf.push(FourCC::DATA, Document::new(header, root).encode().unwrap()).unwrap();
        buf.encode()
    }

    fn object(members: Vec<(&str, Node)>) -> Node {
        Node::new(WireType::Object, Val::Object(members.into_iter().map(|(k, n)| (k.to_string(), n)).collect()))
    }

    fn ints(kind: WireType, items: &[i64]) -> Node {
        Node::new(kind, Val::Typed(Typed { elem: WireType::Int32, flag: None, items: items.iter().map(|&i| Val::Int(i)).collect() }))
    }

    #[test]
    fn json_keeps_the_shape_the_page_reads() {
        let root = object(vec![
            ("i", Node::new(WireType::Int32, Val::Int(255))),
            ("u", Node::new(WireType::UInt64, Val::UInt(7))),
            ("one", Node::new(WireType::Int64One, Val::None)),
            ("f", Node::new(WireType::Float, Val::Float(0.5))),
            ("t", Node::new(WireType::True, Val::None)),
            ("n", Node::new(WireType::Null, Val::None)),
            ("blob", Node::new(WireType::Blob, Val::Blob(vec![1, 2]))),
            ("nan", Node::new(WireType::Double, Val::Double(f64::NAN))),
            ("s", Node::new(WireType::String, Val::String("x".into()))),
            ("a", ints(WireType::ArrayTypedAux, &[1, 2])),
        ]);
        let json = data_json(&file(Version::V5, Compression::None, root), None).unwrap();
        let want = r#"{"a":[1.0,2.0],"blob":null,"f":0.5,"i":255.0,"n":null,"nan":null,"one":1.0,"s":"x","t":true,"u":7.0}"#;
        assert_eq!(serde_json::to_string(&json).unwrap(), want);
    }

    #[test]
    fn a_heap_limit_is_passed_to_the_decoder() {
        let f = file(Version::V5, Compression::None, object(vec![("a", ints(WireType::ArrayTypedAux, &[1, 2]))]));
        assert!(data_json(&f, None).is_ok());
        assert!(data_json(&f, Some(16)).unwrap_err().contains("decoded heap bytes"), "the limit is not used");
    }

    #[test]
    fn hide_zeroes_constants_and_keeps_the_compression() {
        let root = object(vec![
            ("m_nInitialParticles", Node::new(WireType::Int64One, Val::None)),
            ("m_ConstantColor", ints(WireType::ArrayTypedByteLength, &[255, 255, 255, 255])),
        ]);
        let p = hide_vpcf(&file(Version::V4, LZ4, root)).unwrap();
        assert_eq!((p.changed, p.skipped), (2, 0));
        let d = s2_resource::kv3::data_document(&p.bytes, Default::default()).unwrap();
        assert_eq!((d.header.version, d.header.compression), (Version::V4, LZ4));
        assert_eq!(d.to_value().get("m_nInitialParticles"), Some(&Kv::Int(0)));
        assert_eq!(d.to_value().get("m_ConstantColor"), Some(&Kv::Array([255, 255, 255, 0].map(Kv::Int).to_vec())));
    }
}
