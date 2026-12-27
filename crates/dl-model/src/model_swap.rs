//! Replacing a model (`.vmdl_c`) with another one.
//!
//! A compiled model names the files it needs (meshes, materials, physics, ...) in its `RERL`
//! block; materials name their textures the same way. Replacing a model means putting the new
//! `.vmdl_c` at the old path and bringing along every file it needs that the source has.

use std::collections::{BTreeMap, BTreeSet};

use crate::Error;

/// Files a compiled resource names in its `RERL` block, as compiled paths
/// (`materials/x.vtex` -> `materials/x.vtex_c`), lowercase. A list that cannot be read is an error.
pub fn resource_refs(bytes: &[u8]) -> Result<Vec<String>, Error> {
    let Ok(res) = s2_resource::Resource::parse(bytes) else { return Ok(vec![]) };
    let Some((_, block)) = res.find(s2_resource::FourCC::RERL) else { return Ok(vec![]) };
    let list = s2_resource::rerl::read(block).map_err(|e| Error::from(format!("reference list: {e}")))?;
    Ok(list
        .into_iter()
        .map(|r| {
            let n = r.name.replace('\\', "/").to_ascii_lowercase();
            if n.ends_with("_c") {
                n
            } else {
                format!("{n}_c")
            }
        })
        .collect())
}

/// The model's files to bring along: the model itself (under `target`) and, following
/// references down (materials -> textures, ...), every file `read` can find. `read` gets a
/// compiled path and returns the file from the source, if it has it.
pub struct Gathered {
    /// Path -> bytes. The model is stored under `target`.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Files the model names that the source does not have (the game may still have them).
    pub missing: Vec<String>,
}

pub fn gather(model: &str, target: &str, mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> Result<Gathered, Error> {
    let model = model.to_ascii_lowercase();
    let root = read(&model).ok_or_else(|| Error::from(format!("{model}: not found in the source")))?;
    if s2_resource::Resource::parse(&root).is_err() {
        return Err(format!("{model}: not a compiled Source 2 file").into());
    }
    let mut files = BTreeMap::new();
    let mut missing = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::from([model.clone()]);
    let mut todo: Vec<String> = resource_refs(&root).map_err(|e| Error::from(format!("{model}: {e}")))?;
    files.insert(target.to_ascii_lowercase(), root);
    while let Some(p) = todo.pop() {
        if !seen.insert(p.clone()) {
            continue;
        }
        match read(&p) {
            Some(b) => {
                todo.extend(resource_refs(&b).map_err(|e| Error::from(format!("{p}: {e}")))?);
                files.insert(p, b);
            }
            None => missing.push(p),
        }
    }
    missing.sort();
    Ok(Gathered { files, missing })
}

#[cfg(test)]
mod tests {
    use super::*;
    use s2_resource::{rerl, FourCC, ResourceBuf};

    fn file(names: &[&str], break_name: bool) -> Vec<u8> {
        let mut block = rerl::write(&names.iter().map(|n| rerl::ExtRef::named(n)).collect::<Vec<_>>());
        if break_name {
            let at = block.len() - 2;
            block[at] = 0xff;
        }
        let mut buf = ResourceBuf::new(0);
        buf.push(FourCC::RERL, block).unwrap();
        buf.push(FourCC::DATA, vec![0u8; 8]).unwrap();
        buf.encode()
    }

    #[test]
    fn a_reference_list_that_cannot_be_read_fails_the_swap() {
        let read = |p: &str| match p {
            "models/a.vmdl_c" => Some(file(&["materials/x.vmat"], true)),
            _ => None,
        };
        let err = gather("models/a.vmdl_c", "models/b.vmdl_c", read).err().unwrap().to_string();
        assert!(err.starts_with("models/a.vmdl_c: ") && err.contains("UTF-8"), "{err}");
        assert_eq!(resource_refs(&file(&["materials/x.vmat"], false)).unwrap(), ["materials/x.vmat_c"]);
    }

    #[test]
    fn a_dependency_with_an_unreadable_list_names_that_file() {
        let read = |p: &str| match p {
            "models/a.vmdl_c" => Some(file(&["materials/x.vmat"], false)),
            "materials/x.vmat_c" => Some(file(&["materials/t.vtex"], true)),
            _ => None,
        };
        let err = gather("models/a.vmdl_c", "models/a.vmdl_c", read).err().unwrap().to_string();
        assert!(err.starts_with("materials/x.vmat_c: "), "{err}");
    }
}
