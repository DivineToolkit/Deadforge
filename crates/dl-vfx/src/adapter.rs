//! KV3 value -> JSON tree, read side only.
//!
//! Numbers become JSON floats and blobs and non-finite doubles become null, the shape the page
//! has always read. This tree is for reading only; it is NOT enough to write
//! a file back out.

use s2_kv3::Value as Kv;
use serde_json::{Map, Value};

use crate::VfxError;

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
pub fn raw_json(bytes: &[u8], max: usize) -> Result<String, VfxError> {
    let mut text = serde_json::to_string_pretty(&data_json(bytes, None).map_err(VfxError::Unread)?).map_err(VfxError::unread)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Typed, Val, Version, WireType};
    use s2_resource::{FourCC, ResourceBuf};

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
}
