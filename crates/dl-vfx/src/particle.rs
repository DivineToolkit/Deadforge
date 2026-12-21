//! Particle files read, edited and written through `s2-particle`, as the engine loads them.

use s2_kv3::{Path, Seg};
use s2_particle::typed::{Color, ColorSite, ColorValue};
use s2_particle::validate::validate;
use s2_particle::ParticleFile;

use crate::{Scale, Slot};

/// What happened when editing one compiled particle file.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Patched {
    /// The new file (the original bytes when nothing changed).
    #[serde(skip)]
    pub bytes: Vec<u8>,
    /// What now has its new value.
    pub changed: usize,
    /// Colours that could not be written; they keep their old value.
    pub skipped: usize,
}

/// The file as the engine holds it once loaded: an older format converted to the current one.
pub fn open(bytes: &[u8]) -> Result<ParticleFile, String> {
    let mut f = ParticleFile::read(bytes).map_err(|e| e.to_string())?;
    f.upgrade().map_err(|e| e.to_string())?;
    Ok(f)
}

/// The edited file, refused when the engine would refuse or drop something it took before the edit.
pub fn write_checked(before: &ParticleFile, edited: &ParticleFile) -> Result<Vec<u8>, String> {
    let old = validate(before, None);
    if let Some(p) = validate(edited, None).errors().find(|p| !old.errors().any(|o| o == *p)) {
        return Err(format!("the game would not take this edit: {p}"));
    }
    edited.write().map_err(|e| e.to_string())
}

fn pointer(path: &Path) -> String {
    path.segs()
        .iter()
        .map(|s| match s {
            Seg::Key(k) => format!("/{}", k.replace('~', "~0").replace('/', "~1")),
            Seg::Index(i) => format!("/{i}"),
        })
        .collect()
}

// A unit colour outside 0..=1 scales brightness; it is left alone.
fn slot(s: &ColorSite) -> Option<Slot> {
    let (rgb, scale) = match s.value {
        ColorValue::Bytes(c) => (c.rgb, Scale::Bytes),
        ColorValue::Unit(v) if v.iter().all(|x| (0.0..=1.0).contains(x)) => (v.map(|x| (x * 255.0).round() as u8), Scale::Unit),
        ColorValue::Unit(_) => return None,
    };
    Some(Slot { path: pointer(&s.path), class: Some(s.class.to_owned()), field: s.field.to_owned(), rgb, scale })
}

/// Every colour the system draws with, found by the engine's schema.
pub fn scan_vpcf(bytes: &[u8]) -> Result<Vec<Slot>, String> {
    let f = open(bytes)?;
    Ok(f.system().colors().map_err(|e| e.to_string())?.iter().filter_map(slot).collect())
}

/// Recolour a compiled particle file: every colour the scan finds goes through `f`. Alpha is kept; a unit colour
/// keeps the channels `f` leaves as they were.
pub fn recolor_vpcf(bytes: &[u8], f: impl Fn([u8; 3]) -> [u8; 3]) -> Result<Patched, String> {
    let before = open(bytes)?;
    let sites = before.system().colors().map_err(|e| e.to_string())?;
    let mut file = before.clone();
    let (mut changed, mut skipped) = (0, 0);
    for s in &sites {
        let Some(old) = slot(s) else { continue };
        let new = f(old.rgb);
        if new == old.rgb {
            continue;
        }
        let value = match s.value {
            ColorValue::Bytes(c) => ColorValue::Bytes(Color { rgb: new, alpha: c.alpha }),
            ColorValue::Unit(v) => ColorValue::Unit(std::array::from_fn(|i| if new[i] == old.rgb[i] { v[i] } else { f64::from(new[i]) / 255.0 })),
        };
        match file.set_color(&s.path, value) {
            Ok(()) => changed += 1,
            Err(_) => skipped += 1,
        }
    }
    if changed == 0 {
        return Ok(Patched { bytes: bytes.to_vec(), changed, skipped });
    }
    Ok(Patched { bytes: write_checked(&before, &file)?, changed, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_kv3::{Compression, Document, Guid, Header, Node, Val, Version, WireType};
    use s2_resource::{FourCC, ResourceBuf};

    fn s(v: &str) -> Node {
        Node::new(WireType::String, Val::String(v.into()))
    }

    fn system(operators: Vec<&str>) -> ParticleFile {
        let ops = operators.into_iter().map(|c| Node::new(WireType::Object, Val::Object(vec![("_class".into(), s(c))]))).collect();
        let root = Node::new(
            WireType::Object,
            Val::Object(vec![("_class".into(), s("CParticleSystemDefinition")), ("m_Operators".into(), Node::new(WireType::Array, Val::Array(ops)))]),
        );
        let format = s2_particle::Format::CURRENT.guid().unwrap_or(Guid::GENERIC);
        let header = Header { version: Version::V5, format, compression: Compression::None, dict_id: 0 };
        let mut buf = ResourceBuf::new(1);
        buf.push(FourCC::DATA, Document::new(header, root).encode().unwrap()).unwrap();
        ParticleFile::read(&buf.encode()).unwrap()
    }

    #[test]
    fn an_edit_the_game_would_refuse_is_not_written() {
        let before = system(vec!["C_OP_Decay"]);
        let err = write_checked(&before, &system(vec!["C_OP_Decay", "C_OP_NotAClass"])).unwrap_err();
        assert!(err.starts_with("the game would not take this edit: error: m_Operators[1]: ") && err.contains("C_OP_NotAClass"), "{err}");
        assert!(write_checked(&before, &before).is_ok());
    }
}
