//! The textures a compiled material names, and the refusal of a transparency other materials would misread.

use dl_preview::AlphaUse;

// Materials are read on the cache's worker threads too, so each decode gets the lower limit.
fn json(vmat_c: &[u8]) -> Option<serde_json::Value> {
    dl_vfx::data_json(vmat_c, Some(dl_vfx::PARALLEL_MAX_HEAP)).ok()
}

/// The color texture (`g_tColor`, else the first texture) of a compiled material, as a `.vtex_c` path.
pub fn color_texture(vmat_c: &[u8]) -> Option<String> {
    let (v, k) = (json(vmat_c)?, &dl_data::newest().keys.material);
    let params = v.get(&k.textures)?.as_array()?;
    let pick =
        params.iter().find(|p| p.get(&k.name).and_then(|n| n.as_str()).map(|n| n.starts_with(k.color.as_str())).unwrap_or(false)).or_else(|| params.first())?;
    let t = pick.get(&k.value)?.as_str()?;
    Some(if t.ends_with("_c") { t.to_string() } else { format!("{t}_c") })
}

/// Every texture of a material that holds its main picture: the color texture and the copies
/// the toon shader samples too (`g_tNprTransmissiveColor`). Engine defaults are left out.
pub fn picture_textures(vmat_c: &[u8]) -> Vec<String> {
    let Some(main) = color_texture(vmat_c) else { return vec![] };
    let mut out = vec![main];
    let Some(v) = json(vmat_c) else { return out };
    let (k, defaults) = (&dl_data::newest().keys.material, dl_data::newest().paths.materials.defaults.as_str());
    for p in v.get(&k.textures).and_then(|x| x.as_array()).into_iter().flatten() {
        let name = p.get(&k.name).and_then(|n| n.as_str()).unwrap_or("");
        let Some(t) = p.get(&k.value).and_then(|n| n.as_str()) else { continue };
        if !(name.starts_with(k.color.as_str()) || name == k.transmissive_color) || t.starts_with(defaults) {
            continue;
        }
        let t = if t.ends_with("_c") { t.to_string() } else { format!("{t}_c") };
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// The first three of `names`, and how many more there are.
fn some_of(names: &[&str]) -> String {
    let more = names.len().saturating_sub(3);
    let shown = names[..names.len() - more].join(", ");
    if more == 0 {
        shown
    } else {
        format!("{shown} and {more} more")
    }
}

/// The refusal of a transparency while the materials `users` read the texture's alpha as something else. `by` is the
/// material it was given through, when it was not given by path.
pub fn alpha_refusal(users: &[(String, AlphaUse)], by: Option<&str>) -> Option<String> {
    let pick = |f: &dyn Fn(AlphaUse) -> bool| users.iter().filter(|(_, u)| f(*u)).map(|(p, _)| p.as_str()).collect::<Vec<_>>();
    let (readers, unreadable) = (pick(&|u| u != AlphaUse::Unreadable), pick(&|u| u == AlphaUse::Unreadable));
    let (all, unread) = (some_of(&readers), some_of(&unreadable));
    if users.is_empty() {
        return None;
    }
    if all.is_empty() {
        let (verb, them) = if unreadable.len() == 1 { ("uses", "it") } else { ("use", "them") };
        return Some(format!("{unread} {verb} this texture and could not be read, so its transparency might break {them}; nothing was written"));
    }
    let verb = if readers.len() == 1 { "reads" } else { "read" };
    let why = format!("{all} {verb} this texture's alpha as something other than transparency, so it would");
    Some(match by {
        Some(_) => format!("{why} look wrong there; use a picture without transparency; nothing was written"),
        None if users.iter().all(|(_, u)| *u == AlphaUse::Patchable) => {
            format!("{why} not show there; give the picture to the material instead, which makes it see-through; nothing was written")
        }
        None => format!("{why} not show there; nothing was written"),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Value, Version};

    // A compiled material naming these textures.
    pub(crate) fn material(textures: &[(&str, &str)]) -> Vec<u8> {
        let text = |k: &str, v: &str| (k.to_string(), Value::String(v.to_string()));
        let params = textures.iter().map(|(n, t)| Value::Object(vec![text("m_name", n), text("m_pValue", t)])).collect();
        let v = Value::Object(vec![text("m_materialName", "m/x.vmat"), text("m_shaderName", "pbr.vfx"), ("m_textureParams".to_string(), Value::Array(params))]);
        let header = Header { version: Version::V4, format: Guid::GENERIC, compression: Compression::Lz4 { frame_size: 16384 }, dict_id: 0 };
        let mut buf = s2_resource::ResourceBuf::new(0);
        buf.push(s2_resource::FourCC::DATA, Document::new(header, Node::from_value(&v, Version::V4).unwrap()).encode().unwrap()).unwrap();
        buf.encode()
    }

    #[test]
    fn materials_name_their_textures() {
        let m = material(&[("g_tNormal", "materials/n.vtex"), ("g_tColor", "materials/c.vtex"), ("g_tNprOutlineMask", "materials/o.vtex")]);
        assert_eq!(color_texture(&m).as_deref(), Some("materials/c.vtex_c"));
        assert_eq!(picture_textures(&m), ["materials/c.vtex_c"]);
        assert_eq!(json(&m).and_then(|v| v["m_textureParams"].as_array().map(|a| a.len())), Some(3));
    }

    #[test]
    fn many_names_are_cut_short() {
        assert_eq!(some_of(&["a"]), "a");
        assert_eq!(some_of(&["a", "b", "c"]), "a, b, c");
        assert_eq!(some_of(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
    }
}
