//! Replacing a model (`.vmdl_c`) with another one.
//!
//! A compiled model names the files it needs (meshes, materials, physics, ...) in its `RERL`
//! block; materials name their textures the same way. Replacing a model means putting the new
//! `.vmdl_c` at the old path and bringing along every file it needs that the source has.

use std::collections::{BTreeMap, BTreeSet};

/// Files a compiled resource names in its `RERL` block, as compiled paths
/// (`materials/x.vtex` -> `materials/x.vtex_c`), lowercase.
pub fn resource_refs(bytes: &[u8]) -> Vec<String> {
    let Ok(res) = morphic::resource::Resource::parse(bytes) else { return vec![] };
    let Some(block) = res.find_block(*b"RERL") else { return vec![] };
    let Ok(list) = morphic::resource::read_rerl(block) else { return vec![] };
    list.into_iter()
        .map(|(_, n)| {
            let n = n.replace('\\', "/").to_ascii_lowercase();
            if n.ends_with("_c") {
                n
            } else {
                format!("{n}_c")
            }
        })
        .collect()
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

pub fn gather(model: &str, target: &str, mut read: impl FnMut(&str) -> Option<Vec<u8>>) -> Result<Gathered, String> {
    let model = model.to_ascii_lowercase();
    let root = read(&model).ok_or_else(|| format!("{model}: not found in the source"))?;
    if morphic::resource::Resource::parse(&root).is_err() {
        return Err(format!("{model}: not a compiled Source 2 file"));
    }
    let mut files = BTreeMap::new();
    let mut missing = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::from([model.clone()]);
    let mut todo: Vec<String> = resource_refs(&root);
    files.insert(target.to_ascii_lowercase(), root);
    while let Some(p) = todo.pop() {
        if !seen.insert(p.clone()) {
            continue;
        }
        match read(&p) {
            Some(b) => {
                todo.extend(resource_refs(&b));
                files.insert(p, b);
            }
            None => missing.push(p),
        }
    }
    missing.sort();
    Ok(Gathered { files, missing })
}
