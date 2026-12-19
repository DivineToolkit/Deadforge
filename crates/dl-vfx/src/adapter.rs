//! KV3 value -> JSON tree, read side only.
//!
//! Numbers become JSON floats and blobs and non-finite doubles become null, the shape the page
//! and the color scan have always read. This tree is for reading only; it is NOT enough to write
//! a file back out.

use crate::{scan, Slot};
use s2_kv3::{patch, Document, Number, Path, Seg, Value as Kv};
use serde_json::{Map, Value};

/// A heap limit for decodes that run on many threads at once (the largest block in the game needs 65.9 MiB).
pub const PARALLEL_MAX_HEAP: u64 = 96 << 20;

/// Decode options for files that are only read: empty typed lists, which older tools wrote and the game refuses, are accepted.
pub fn lenient(max_heap: Option<u64>) -> s2_kv3::DecodeOptions {
    s2_kv3::DecodeOptions { max_heap_bytes: max_heap, keep_empty_typed: true }
}

/// The KV3 document in the DATA block of a compiled file.
pub fn data_document_with(bytes: &[u8], options: s2_kv3::DecodeOptions) -> Result<Document, String> {
    let res = s2_resource::Resource::parse(bytes).map_err(|e| e.to_string())?;
    let data = res.data().map_err(|e| e.to_string())?;
    s2_kv3::decode_with(data, options).map_err(|e| e.to_string())
}

/// The DATA document with the engine's checks; `max_heap` overrides the default decode limit.
pub fn data_document(bytes: &[u8], max_heap: Option<u64>) -> Result<Document, String> {
    data_document_with(bytes, s2_kv3::DecodeOptions { max_heap_bytes: max_heap, ..Default::default() })
}

/// The block in its own version (v5 when a node taken from a v5 file cannot be written in v4) and
/// in its own compression unless `compression` is given.
pub fn encode_kept(doc: &Document, compression: Option<s2_kv3::Compression>) -> Result<Vec<u8>, String> {
    match doc.encode_with(s2_kv3::EncodeOptions { version: None, compression }) {
        Err(s2_kv3::Error::NotInVersion { .. }) => doc.encode_with(s2_kv3::EncodeOptions { version: Some(s2_kv3::Version::V5), compression }),
        other => other,
    }
    .map_err(|e| e.to_string())
}

/// The block written again without its empty typed lists; `None` when it has none.
pub fn mended(block: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let mut doc = s2_kv3::decode_with(block, lenient(None)).map_err(|e| e.to_string())?;
    if !empty_typed(&doc.root.value) {
        return Ok(None);
    }
    doc.normalize();
    encode_kept(&doc, None).map(Some)
}

/// An empty list stored as a typed one: the game rejects the whole block.
pub fn empty_typed(v: &s2_kv3::Val) -> bool {
    use s2_kv3::Val;
    match v {
        Val::Typed(t) => t.items.is_empty() || t.items.iter().any(empty_typed),
        Val::Array(a) => a.iter().any(|n| empty_typed(&n.value)),
        Val::Object(m) => m.iter().any(|(_, n)| empty_typed(&n.value)),
        _ => false,
    }
}

/// The DATA block of a compiled file as a JSON tree.
pub fn data_json(bytes: &[u8], max_heap: Option<u64>) -> Result<Value, String> {
    Ok(to_json(&data_document(bytes, max_heap)?.to_value()))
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

/// Colors found in a compiled particle file (`.vpcf_c`).
pub fn scan_vpcf(bytes: &[u8]) -> Result<Vec<Slot>, String> {
    Ok(scan(&data_json(bytes, None)?))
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

/// What happened when recoloring one compiled particle file.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Patched {
    /// The new file (the original bytes when nothing changed).
    #[serde(skip)]
    pub bytes: Vec<u8>,
    /// Colors that now have their new value.
    pub changed: usize,
    /// Colors that could not be written (a fraction into a whole-number field); they keep their old value.
    pub skipped: usize,
}

fn path_of(pointer: &str) -> Path {
    Path(
        pointer
            .split('/')
            .skip(1)
            .map(|s| {
                let k = s.replace("~1", "/").replace("~0", "~");
                match k.parse::<usize>() {
                    Ok(i) => Seg::Index(i),
                    Err(_) => Seg::Key(k),
                }
            })
            .collect(),
    )
}

/// The file with these numbers written into its DATA block, and the edits that could not be made.
fn apply(bytes: &[u8], edits: &[(Path, Number)]) -> Result<(Vec<u8>, Vec<Path>), String> {
    let res = s2_resource::Resource::parse(bytes).map_err(|e| e.to_string())?;
    let p = patch::set_numbers(res.data().map_err(|e| e.to_string())?, edits).map_err(|e| e.to_string())?;
    let mut out = res.to_buf();
    out.replace_kind(s2_resource::FourCC::DATA, p.bytes).map_err(|e| e.to_string())?;
    Ok((out.encode(), p.skipped.into_iter().map(|(path, _)| path).collect()))
}

/// Writes every group that can be written whole; returns the file and how many groups were written.
fn apply_groups(bytes: &[u8], mut groups: Vec<Vec<(Path, Number)>>) -> Result<(Vec<u8>, usize), String> {
    loop {
        let all: Vec<(Path, Number)> = groups.iter().flatten().cloned().collect();
        let (out, skipped) = apply(bytes, &all)?;
        if skipped.is_empty() {
            return Ok((out, groups.len()));
        }
        groups.retain(|g| !g.iter().any(|(p, _)| skipped.contains(p)));
        if groups.is_empty() {
            return Ok((bytes.to_vec(), 0));
        }
    }
}

/// Recolor a compiled particle file (`.vpcf_c`) in place: every color the scan finds goes
/// through `f`. Only the color numbers change; every other node of the particle data (value
/// flags, typed arrays, resource references) stays as it was, which the game's particle
/// loader needs. Alpha is never touched. The result is checked by reading it back.
pub fn recolor_vpcf(bytes: &[u8], f: impl Fn([u8; 3]) -> [u8; 3]) -> Result<Patched, String> {
    let before = data_json(bytes, None)?;
    let slots = scan(&before);
    // Each color is a group of channel edits; a group is written whole or not at all.
    let mut groups: Vec<Vec<(Path, Number)>> = Vec::new();
    for s in &slots {
        let new = f(s.rgb);
        if new == s.rgb {
            continue;
        }
        let base = path_of(&s.path);
        let mut g = Vec::new();
        for i in 0..3 {
            if new[i] == s.rgb[i] {
                continue;
            }
            g.push((
                base.clone().index(i),
                match s.scale {
                    crate::Scale::Bytes => Number::Int(new[i].into()),
                    crate::Scale::Unit => Number::Double(f64::from(new[i]) / 255.0),
                },
            ));
        }
        groups.push(g);
    }
    if groups.is_empty() {
        return Ok(Patched { bytes: bytes.to_vec(), changed: 0, skipped: 0 });
    }
    let total = groups.len();
    let (out, changed) = apply_groups(bytes, groups)?;
    // Read it back: it must still decode, and nothing but colors may have moved.
    let after = data_json(&out, None).map_err(|e| format!("recolored file does not read back: {e}"))?;
    if !same_except_colors(&before, &after, &slots) {
        return Err("recolored file changed more than its colors; not saved".into());
    }
    Ok(Patched { bytes: out, changed, skipped: total - changed })
}

/// The two trees are equal, apart from the numbers inside color arrays.
fn same_except_colors(a: &Value, b: &Value, slots: &[Slot]) -> bool {
    let blank = |v: &mut Value| {
        for s in slots {
            if let Some(Value::Array(arr)) = v.pointer_mut(&s.path) {
                for x in arr.iter_mut().take(3) {
                    *x = Value::Null;
                }
            }
        }
    };
    let (mut a, mut b) = (a.clone(), b.clone());
    blank(&mut a);
    blank(&mut b);
    a == b
}

/// Make a compiled particle system draw nothing: its emitters emit no particles (counts and
/// rates set to 0), it starts with none, and its constant color is fully transparent. Only
/// numbers are changed, so the file stays a valid particle file the game loads (an empty
/// system rather than a missing file, which the game would complain about).
/// `changed` = how many numbers were set; 0 means there was nothing to switch off.
pub fn hide_vpcf(bytes: &[u8]) -> Result<Patched, String> {
    let root = data_document(bytes, None)?.to_value();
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
    data_document(&out, None).map_err(|e| format!("hidden file does not read back: {e}"))?;
    Ok(Patched { bytes: out, changed: edits.len() - skipped.len(), skipped: skipped.len() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_kv3::{Compression, Guid, Header, Node, Typed, Val, Version, WireType};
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
        assert!(data_document(&f, None).is_ok());
        assert!(data_document(&f, Some(16)).unwrap_err().contains("decoded heap bytes"), "the limit is not used");
    }

    #[test]
    fn recolor_keeps_the_version_and_compression() {
        for (version, kind) in [(Version::V4, WireType::ArrayTypedByteLength), (Version::V5, WireType::ArrayTypedAux)] {
            let f = file(version, LZ4, object(vec![("m_ConstantColor", ints(kind, &[255, 0, 0, 255]))]));
            let p = recolor_vpcf(&f, |_| [0, 0, 255]).unwrap();
            assert_eq!((p.changed, p.skipped), (1, 0));
            let d = data_document(&p.bytes, None).unwrap();
            assert_eq!((d.header.version, d.header.compression), (version, LZ4));
            assert_eq!(d.to_value().get("m_ConstantColor"), Some(&Kv::Array([0, 0, 255, 255].map(Kv::Int).to_vec())));
        }
    }

    #[test]
    fn a_color_with_a_fraction_for_a_whole_number_is_skipped_whole() {
        // A unit color [1, 0.5, 0] whose first channel is stored as the whole-number constant 1.
        let channels = vec![Node::new(WireType::Int64One, Val::None), Node::new(WireType::Double, Val::Double(0.5)), Node::new(WireType::Int64Zero, Val::None)];
        let f = file(Version::V5, Compression::None, object(vec![("m_ColorMin", Node::new(WireType::Array, Val::Array(channels)))]));
        let p = recolor_vpcf(&f, |_| [128, 0, 0]).unwrap();
        assert_eq!((p.changed, p.skipped), (0, 1));
        assert_eq!(p.bytes, f);
    }

    #[test]
    fn hide_zeroes_constants_and_keeps_the_compression() {
        let root = object(vec![
            ("m_nInitialParticles", Node::new(WireType::Int64One, Val::None)),
            ("m_ConstantColor", ints(WireType::ArrayTypedByteLength, &[255, 255, 255, 255])),
        ]);
        let p = hide_vpcf(&file(Version::V4, LZ4, root)).unwrap();
        assert_eq!((p.changed, p.skipped), (2, 0));
        let d = data_document(&p.bytes, None).unwrap();
        assert_eq!((d.header.version, d.header.compression), (Version::V4, LZ4));
        assert_eq!(d.to_value().get("m_nInitialParticles"), Some(&Kv::Int(0)));
        assert_eq!(d.to_value().get("m_ConstantColor"), Some(&Kv::Array([255, 255, 255, 0].map(Kv::Int).to_vec())));
    }
}
