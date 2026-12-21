//! Particle files read, edited and written through `s2-particle`, as the engine loads them.

use std::collections::HashSet;

use s2_kv3::{Path, Seg};
use s2_particle::schema::schema;
use s2_particle::typed::{Color, ColorSite, ColorValue, Value};
use s2_particle::validate::{validate, Rule};
use s2_particle::{List, ParticleFile};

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

/// What makes the engine refuse a whole file once it is converted.
const WHOLE: [Rule; 3] = [Rule::UnknownClass, Rule::Unflagged, Rule::TooDeep];

/// The file converted as the engine loads it; refused when the engine would refuse it whole.
pub fn open(bytes: &[u8]) -> Result<ParticleFile, String> {
    let mut f = ParticleFile::read(bytes).map_err(|e| e.to_string())?;
    f.upgrade().map_err(|e| e.to_string())?;
    if let Some(p) = validate(&f, None).errors().find(|p| WHOLE.contains(&p.rule)) {
        let unknown = f.system().all_functions().into_iter().find(|x| x.path() == p.path && schema().class(x.class()).is_none());
        if let Some(x) = unknown {
            let class = x.class();
            return Err(format!(
                "{}: {class} is a particle class this version of the app does not know (the game may be newer than the app); the file is not edited",
                p.path
            ));
        }
        return Err(format!("the game refuses this file: {p}"));
    }
    Ok(f)
}

/// The edited file, refused when the engine would refuse or drop something it took before the edit.
pub fn write_checked(before: &ParticleFile, edited: &ParticleFile) -> Result<Vec<u8>, String> {
    let old = validate(before, None);
    let old: HashSet<_> = old.errors().map(|p| (p.severity, p.rule, &p.path, p.message.as_str())).collect();
    if let Some(p) = validate(edited, None).errors().find(|p| !old.contains(&(p.severity, p.rule, &p.path, p.message.as_str()))) {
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

// Left alone: a unit colour outside 0..=1 (a brightness scale), and numbers all whole and none above 1 (never a colour here).
fn slot(s: &ColorSite) -> Option<Slot> {
    let (rgb, scale) = match s.value {
        ColorValue::Bytes(c) if c.rgb.iter().chain(&c.alpha).any(|x| *x > 1) => (c.rgb, Scale::Bytes),
        ColorValue::Unit(v) if v.iter().all(|x| (0.0..=1.0).contains(x)) && v.iter().any(|x| x.fract() != 0.0) => {
            (v.map(|x| (x * 255.0).round() as u8), Scale::Unit)
        }
        _ => return None,
    };
    Some(Slot { path: pointer(&s.path), class: Some(s.class.to_owned()), field: s.field.to_owned(), rgb, scale })
}

/// The data as JSON text for the preview, converted as the engine holds it when it converts.
pub fn preview_json(bytes: &[u8]) -> Result<String, String> {
    let Some(f) = ParticleFile::read(bytes).ok().and_then(|mut f| f.upgrade().ok().map(|_| f)) else {
        return crate::raw_json(bytes, usize::MAX);
    };
    serde_json::to_string_pretty(&crate::to_json(&f.document().to_value())).map_err(|e| e.to_string())
}

/// Every colour the system draws with, found by the engine's schema.
pub fn scan_vpcf(bytes: &[u8]) -> Result<Vec<Slot>, String> {
    let f = open(bytes)?;
    Ok(f.system().colors().map_err(|e| e.to_string())?.iter().filter_map(slot).collect())
}

/// Every colour the scan finds goes through `f`; alpha and unchanged unit channels are kept.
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

/// Removes emitters, initial particles and children; `changed` 0 means it drew nothing already.
pub fn hide_vpcf(bytes: &[u8]) -> Result<Patched, String> {
    let before = open(bytes)?;
    let system = before.system();
    let emitters = system.functions(List::Emitters).len();
    let children = system.children().len();
    let typed = system.typed().map_err(|e| e.to_string())?;
    // A value the engine misreads is overwritten too.
    let initial = typed.effective("m_nInitialParticles").map_or(true, |e| e.value() != Some(&Value::Int(0)));
    let changed = emitters + children + usize::from(initial);
    if changed == 0 {
        return Ok(Patched { bytes: bytes.to_vec(), changed, skipped: 0 });
    }
    let mut file = before.clone();
    for i in (0..emitters).rev() {
        file.remove_function(List::Emitters, i).map_err(|e| e.to_string())?;
    }
    let mut d = file.definition_mut().map_err(|e| e.to_string())?;
    if initial {
        d.set("m_nInitialParticles", &Value::Int(0)).map_err(|e| e.to_string())?;
    }
    if children > 0 {
        d.reset("m_Children").map_err(|e| e.to_string())?;
    }
    Ok(Patched { bytes: write_checked(&before, &file)?, changed, skipped: 0 })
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
