//! morphic KV3 value -> JSON tree, read side only.
//!
//! Object, Array and String are matched by name (as `dl-voice` does). Numbers come through
//! `as_f64`, then a Debug-text fallback for integers and bools. Anything else becomes null.
//! This tree is for reading only; it is NOT enough to write a file back out.

use crate::{scan, Slot};
use morphic::kv3::Value as Kv;
use serde_json::{Map, Value};

/// The KV3 document in the DATA block of a compiled file; `max_heap` overrides the default decode limit.
pub fn data_document(bytes: &[u8], max_heap: Option<u64>) -> Result<s2_kv3::Document, String> {
    let res = s2_resource::Resource::parse(bytes).map_err(|e| e.to_string())?;
    let data = res.data().map_err(|e| e.to_string())?;
    s2_kv3::decode_with(data, s2_kv3::DecodeOptions { max_heap_bytes: max_heap, ..Default::default() }).map_err(|e| e.to_string())
}

/// The block in its own version (v5 when a node taken from a v5 file cannot be written in v4) and
/// in its own compression unless `compression` is given.
pub fn encode_kept(doc: &s2_kv3::Document, compression: Option<s2_kv3::Compression>) -> Result<Vec<u8>, String> {
    match doc.encode_with(s2_kv3::EncodeOptions { version: None, compression }) {
        Err(s2_kv3::Error::NotInVersion { .. }) => doc.encode_with(s2_kv3::EncodeOptions { version: Some(s2_kv3::Version::V5), compression }),
        other => other,
    }
    .map_err(|e| e.to_string())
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
        other => other.as_f64().and_then(serde_json::Number::from_f64).map(Value::Number).unwrap_or_else(|| from_debug(other)),
    }
}

/// Last resort for value types this file does not know by name (integers, bools, null).
/// Reads the Debug text, e.g. `Int(255)`, `UInt(7)`, `Double(0.5)`, `Bool(true)`.
fn from_debug(v: &Kv) -> Value {
    let s = format!("{v:?}");
    let Some((name, rest)) = s.split_once('(') else { return Value::Null };
    let inner = rest.trim_end_matches(')').trim();
    if name.to_ascii_lowercase().contains("bool") {
        return Value::Bool(inner == "true");
    }
    if let Ok(i) = inner.parse::<i64>() {
        return Value::from(i);
    }
    if let Ok(f) = inner.parse::<f64>() {
        return serde_json::Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null);
    }
    Value::Null
}

/// Colors found in a compiled particle file (`.vpcf_c`).
pub fn scan_vpcf(bytes: &[u8]) -> Result<Vec<Slot>, String> {
    let root = morphic::decode_kv3_resource(bytes).map_err(|e| e.to_string())?;
    Ok(scan(&to_json(&root)))
}

/// The whole particle file as pretty JSON text (cut at `max` bytes), for looking at what is
/// really in it when the color scan finds nothing.
pub fn raw_json(bytes: &[u8], max: usize) -> Result<String, String> {
    let root = morphic::decode_kv3_resource(bytes).map_err(|e| e.to_string())?;
    let mut text = serde_json::to_string_pretty(&to_json(&root)).map_err(|e| e.to_string())?;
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
    /// Colors that could not be written in place (stored in a form the patcher cannot
    /// change without rebuilding the file); they keep their old value.
    pub skipped: usize,
}

fn segs(pointer: &str) -> Vec<morphic::kv3::Seg> {
    use morphic::kv3::Seg;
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
        .collect()
}

/// One channel to write: its path, and the value as an integer (byte colors) or a real.
enum Edit {
    Int(Vec<morphic::kv3::Seg>, i64),
    Real(Vec<morphic::kv3::Seg>, f64),
}

fn apply(bytes: &[u8], edits: &[Edit]) -> Result<Vec<u8>, String> {
    let res = s2_resource::Resource::parse(bytes).map_err(|e| e.to_string())?;
    let mut data = res.data().map_err(|e| e.to_string())?.to_vec();
    let ints: Vec<_> = edits.iter().filter_map(|e| if let Edit::Int(p, v) = e { Some((p.clone(), *v)) } else { None }).collect();
    let reals: Vec<_> = edits.iter().filter_map(|e| if let Edit::Real(p, v) = e { Some((p.clone(), *v)) } else { None }).collect();
    if !ints.is_empty() {
        data = morphic::kv3::set_scalars(&data, &ints).map_err(|e| e.to_string())?;
    }
    if !reals.is_empty() {
        data = morphic::kv3::set_reals(&data, &reals).map_err(|e| e.to_string())?;
    }
    let mut out = res.to_buf();
    out.replace_kind(s2_resource::FourCC::DATA, data).map_err(|e| e.to_string())?;
    Ok(out.encode())
}

/// Recolor a compiled particle file (`.vpcf_c`) in place: every color the scan finds goes
/// through `f`. Only the color numbers change; every other byte of the particle data (value
/// flags, typed arrays, resource references) stays as it was, which the game's particle
/// loader needs. Alpha is never touched. The result is checked by reading it back.
pub fn recolor_vpcf(bytes: &[u8], f: impl Fn([u8; 3]) -> [u8; 3]) -> Result<Patched, String> {
    let slots = scan_vpcf(bytes)?;
    // Each color is a group of channel edits; a group is written whole or not at all.
    let mut groups: Vec<Vec<Edit>> = Vec::new();
    for s in &slots {
        let new = f(s.rgb);
        if new == s.rgb {
            continue;
        }
        let base = segs(&s.path);
        let mut g = Vec::new();
        for i in 0..3 {
            if new[i] == s.rgb[i] {
                continue;
            }
            let mut p = base.clone();
            p.push(morphic::kv3::Seg::Index(i));
            g.push(match s.scale {
                crate::Scale::Bytes => Edit::Int(p, new[i] as i64),
                crate::Scale::Unit => Edit::Real(p, new[i] as f64 / 255.0),
            });
        }
        groups.push(g);
    }
    if groups.is_empty() {
        return Ok(Patched { bytes: bytes.to_vec(), changed: 0, skipped: 0 });
    }
    let all: Vec<Edit> = groups.iter().flatten().map(clone_edit).collect();
    let (out, changed, skipped) = match apply(bytes, &all) {
        Ok(out) => (out, groups.len(), 0),
        Err(_) => {
            // Some channel is stored in a form that cannot be patched in place: write the
            // colors one by one and keep the ones that work.
            let mut cur = bytes.to_vec();
            let (mut ok, mut bad) = (0, 0);
            for g in &groups {
                let g: Vec<Edit> = g.iter().map(clone_edit).collect();
                match apply(&cur, &g) {
                    Ok(next) => {
                        cur = next;
                        ok += 1;
                    }
                    Err(_) => bad += 1,
                }
            }
            (cur, ok, bad)
        }
    };
    // Read it back: it must still decode, and nothing but colors may have moved.
    let before = to_json(&morphic::decode_kv3_resource(bytes).map_err(|e| e.to_string())?);
    let after = to_json(&morphic::decode_kv3_resource(&out).map_err(|e| format!("recolored file does not read back: {e}"))?);
    if !same_except_colors(&before, &after, &slots) {
        return Err("recolored file changed more than its colors; not saved".into());
    }
    Ok(Patched { bytes: out, changed, skipped })
}

fn clone_edit(e: &Edit) -> Edit {
    match e {
        Edit::Int(p, v) => Edit::Int(p.clone(), *v),
        Edit::Real(p, v) => Edit::Real(p.clone(), *v),
    }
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
/// numbers are changed, in place, so the file stays a valid particle file the game loads (an
/// empty system rather than a missing file, which the game would complain about).
/// `changed` = how many numbers were set; 0 means there was nothing to switch off.
pub fn hide_vpcf(bytes: &[u8]) -> Result<Patched, String> {
    use morphic::kv3::Seg;
    let root = morphic::decode_kv3_resource(bytes).map_err(|e| e.to_string())?;
    let is_int = |v: &Kv| format!("{v:?}").to_ascii_lowercase().contains("int");
    let num = |v: &Kv| v.as_f64().is_some() || matches!(from_debug(v), Value::Number(_));
    let mut edits: Vec<Edit> = Vec::new();
    let zero = |path: Vec<Seg>, v: &Kv, edits: &mut Vec<Edit>| {
        if !num(v) {
            return;
        }
        let cur = v.as_f64().or_else(|| from_debug(v).as_f64()).unwrap_or(0.0);
        if cur == 0.0 {
            return;
        }
        edits.push(if is_int(v) { Edit::Int(path, 0) } else { Edit::Real(path, 0.0) });
    };
    // Every literal / random / output number inside the emitters.
    fn walk(v: &Kv, path: &mut Vec<Seg>, f: &mut dyn FnMut(Vec<Seg>, &Kv)) {
        match v {
            Kv::Object(pairs) => {
                for (k, c) in pairs {
                    path.push(Seg::Key(k.clone()));
                    walk(c, path, f);
                    path.pop();
                }
            }
            Kv::Array(items) => {
                for (i, c) in items.iter().enumerate() {
                    path.push(Seg::Index(i));
                    walk(c, path, f);
                    path.pop();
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
                    let mut path = vec![Seg::Key(k.clone())];
                    walk(v, &mut path, &mut |p, leaf| {
                        if let Some(Seg::Key(last)) = p.last() {
                            if KEYS.contains(&last.as_str()) {
                                zero(p.clone(), leaf, &mut edits);
                            }
                        }
                    });
                }
                "m_nInitialParticles" => zero(vec![Seg::Key(k.clone())], v, &mut edits),
                "m_ConstantColor" => {
                    if let Kv::Array(items) = v {
                        if let Some(a) = items.get(3) {
                            zero(vec![Seg::Key(k.clone()), Seg::Index(3)], a, &mut edits);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if edits.is_empty() {
        return Ok(Patched { bytes: bytes.to_vec(), changed: 0, skipped: 0 });
    }
    // All at once, else one by one keeping what works.
    let (out, changed, skipped) = match apply(bytes, &edits) {
        Ok(o) => (o, edits.len(), 0),
        Err(_) => {
            let mut cur = bytes.to_vec();
            let (mut ok, mut bad) = (0, 0);
            for e in &edits {
                match apply(&cur, std::slice::from_ref(e)) {
                    Ok(n) => {
                        cur = n;
                        ok += 1;
                    }
                    Err(_) => bad += 1,
                }
            }
            (cur, ok, bad)
        }
    };
    morphic::decode_kv3_resource(&out).map_err(|e| format!("hidden file does not read back: {e}"))?;
    Ok(Patched { bytes: out, changed, skipped })
}
