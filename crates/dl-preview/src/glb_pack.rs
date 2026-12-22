//! Make a preview `.glb` small enough to keep on disk: its pictures are taken out (many models
//! share them, so each is stored once) and see-through-free ones become JPEG; the rest is
//! squeezed with LZ4. [`join`] puts the file back together.

use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;

use image::{codecs::jpeg::JpegEncoder, ImageFormat, RgbaImage};
use serde_json::Value;

/// A picture of a model, as it is in the original file.
pub struct Picture<'a> {
    pub png: &'a [u8],
    /// The model is drawn see-through with it, so its alpha has to stay.
    pub alpha: bool,
}

/// `img` as JPEG when nothing in it is see-through and that is smaller, else PNG (`was`, when it
/// came from one). The flag says whether it is a JPEG.
pub(crate) fn smaller(img: &RgbaImage, was: Option<&[u8]>, quality: u8) -> Option<(Vec<u8>, bool)> {
    let png = match was {
        Some(b) => b.to_vec(),
        None => {
            let mut b = Vec::new();
            img.write_to(&mut Cursor::new(&mut b), ImageFormat::Png).ok()?;
            b
        }
    };
    if img.pixels().any(|p| p.0[3] != 255) {
        return Some((png, false));
    }
    let rgb: Vec<u8> = img.pixels().flat_map(|p| [p.0[0], p.0[1], p.0[2]]).collect();
    let mut jpg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpg, quality).encode(&rgb, img.width(), img.height(), image::ExtendedColorType::Rgb8).ok()?;
    Some(if jpg.len() < png.len() { (jpg, true) } else { (png, false) })
}

/// The bytes to store for a picture.
pub fn shrink(p: &Picture) -> Vec<u8> {
    let small = image::load_from_memory(p.png).ok().and_then(|i| {
        let mut i = i.to_rgba8();
        if !p.alpha {
            i.pixels_mut().for_each(|q| q.0[3] = 255);
        }
        smaller(&i, Some(p.png), 90)
    });
    small.map_or_else(|| p.png.to_vec(), |s| s.0)
}

fn is_jpeg(b: &[u8]) -> bool {
    b.starts_with(&[0xff, 0xd8])
}
const fn pad(n: usize) -> usize {
    n.div_ceil(4) * 4
}

/// The JSON and binary parts of a `.glb`.
fn parts(glb: &[u8]) -> Option<(&[u8], &[u8])> {
    let u = |i: usize| Some(u32::from_le_bytes(glb.get(i..i + 4)?.try_into().ok()?) as usize);
    if glb.get(..4)? != b"glTF" || u(16)? != 0x4E4F_534A {
        return None;
    }
    let n = u(12)?;
    let json = glb.get(20..20 + n)?;
    let at = 20 + n;
    if u(at + 4)? != 0x004E_4942 {
        return None;
    }
    Some((json, glb.get(at + 8..at + 8 + u(at)?)?))
}

/// Pack `glb`. `store` keeps one picture and answers with its name and stored bytes' length and
/// kind (JPEG or not). `None` when the file is not laid out the way the exporter does it.
pub fn split(glb: &[u8], mut store: impl FnMut(&Picture) -> Option<(String, usize, bool)>) -> Option<Vec<u8>> {
    let (json, bin) = parts(glb)?;
    let mut j: Value = serde_json::from_slice(json).ok()?;
    if j.get("buffers")?.as_array()?.len() != 1 {
        return None;
    }
    // Pictures whose alpha is used: the color of a see-through material, and cloth sheen.
    let mut alpha: HashSet<usize> = HashSet::new();
    let source = |t: &Value| -> Option<usize> { j["textures"][t["index"].as_u64()? as usize]["source"].as_u64().map(|x| x as usize) };
    for m in j["materials"].as_array().into_iter().flatten() {
        if m.get("alphaMode").and_then(Value::as_str).is_some_and(|a| a != "OPAQUE") {
            alpha.extend(source(&m["pbrMetallicRoughness"]["baseColorTexture"]));
        }
        for e in m.get("extensions").and_then(Value::as_object).into_iter().flat_map(|e| e.values()) {
            for t in e.as_object().into_iter().flat_map(|o| o.values()) {
                alpha.extend(source(t));
            }
        }
    }
    let range = |v: &Value| -> Option<std::ops::Range<usize>> {
        let o = v.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
        Some(o..o + v["byteLength"].as_u64()? as usize)
    };
    // Which buffer views are pictures.
    let mut pics: BTreeMap<usize, bool> = BTreeMap::new();
    for (i, im) in j["images"].as_array().into_iter().flatten().enumerate() {
        *pics.entry(im.get("bufferView")?.as_u64()? as usize).or_default() |= alpha.contains(&i);
    }
    let views = j.get("bufferViews").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut geo: Vec<u8> = Vec::new();
    let mut at: Vec<(usize, usize)> = vec![(0, 0); views.len()];
    for (i, v) in views.iter().enumerate().filter(|(i, _)| !pics.contains_key(i)) {
        geo.resize(pad(geo.len()), 0);
        let b = bin.get(range(v)?)?;
        at[i] = (geo.len(), b.len());
        geo.extend_from_slice(b);
    }
    geo.resize(pad(geo.len()), 0);
    let mut end = geo.len();
    let mut names = Vec::new();
    let mut jpeg: HashSet<usize> = HashSet::new();
    for (&i, &a) in &pics {
        let (name, len, jpg) = store(&Picture { png: bin.get(range(&views[i])?)?, alpha: a })?;
        at[i] = (end, len);
        end = pad(end + len);
        names.push(name);
        if jpg {
            jpeg.insert(i);
        }
    }
    for (i, v) in j.get_mut("bufferViews").and_then(Value::as_array_mut).into_iter().flatten().enumerate() {
        v["byteOffset"] = at[i].0.into();
        v["byteLength"] = at[i].1.into();
    }
    for im in j.get_mut("images").and_then(Value::as_array_mut).into_iter().flatten() {
        if jpeg.contains(&(im["bufferView"].as_u64()? as usize)) {
            im["mimeType"] = "image/jpeg".into();
        }
    }
    j["buffers"][0]["byteLength"] = end.into();
    let mut json = serde_json::to_vec(&j).ok()?;
    json.resize(pad(json.len()), b' ');

    let head = serde_json::to_vec(&(names, json.len(), end)).ok()?;
    json.extend_from_slice(&geo);
    let mut out = (head.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(&head);
    out.extend_from_slice(&lz4_flex::block::compress_prepend_size(&json));
    Some(out)
}

/// The `.glb` back from what [`split`] made. `picture` finds a stored picture by name.
pub fn join(packed: &[u8], mut picture: impl FnMut(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let n = u32::from_le_bytes(packed.get(..4)?.try_into().ok()?) as usize;
    let (names, json_len, bin_len): (Vec<String>, usize, usize) = serde_json::from_slice(packed.get(4..4 + n)?).ok()?;
    let body = lz4_flex::block::decompress_size_prepended(packed.get(4 + n..)?).ok()?;
    let total = 28 + json_len + bin_len;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    for x in [2, total as u32, json_len as u32, 0x4E4F_534A] {
        out.extend_from_slice(&x.to_le_bytes());
    }
    out.extend_from_slice(body.get(..json_len)?);
    out.extend_from_slice(&(bin_len as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&body[json_len..]);
    for name in names {
        out.extend_from_slice(&picture(&name)?);
        out.resize(pad(out.len()), 0);
    }
    (out.len() == total).then_some(out)
}

/// `store`'s answer for stored bytes.
pub fn stored(name: String, bytes: &[u8]) -> (String, usize, bool) {
    (name, bytes.len(), is_jpeg(bytes))
}
