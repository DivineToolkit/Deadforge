//! Replacing a model (`.vmdl_c`) with another one.
//!
//! A compiled model names the files it needs (meshes, materials, physics, ...) in its `RERL`
//! block; materials name their textures the same way. Replacing a model means putting the new
//! `.vmdl_c` at the old path and bringing along every file it needs that the source has.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use s2_vpk::VpkArchive;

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

/// A source of a new model: a VPK, or a compiled `.vmdl_c` sitting in a folder tree
/// (`.../models/x/y.vmdl_c`, with its meshes and materials under the same root).
enum ModelSource {
    Vpk(Box<VpkArchive>),
    /// The file, its path as the game would name it, and the folders that could be its root.
    Loose {
        file: PathBuf,
        model: String,
        roots: Vec<PathBuf>,
    },
}

impl ModelSource {
    fn open(path: &str) -> Result<Self, Error> {
        let p = Path::new(path);
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".vpk") {
            return VpkArchive::open(p).map(|v| ModelSource::Vpk(Box::new(v))).map_err(|e| format!("{path}: {e}").into());
        }
        if !lower.ends_with(".vmdl_c") {
            return Err("pick a compiled model (.vmdl_c) or a VPK".into());
        }
        if !p.is_file() {
            return Err(format!("{path}: file not found").into());
        }
        let roots: Vec<PathBuf> = p.ancestors().skip(1).map(|a| a.to_path_buf()).collect();
        // Its game path: from the nearest folder named "models" up.
        let parts: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
        let model = match parts.iter().rposition(|c| c == "models") {
            Some(i) => parts[i..].join("/"),
            None => parts.last().cloned().unwrap_or_default(),
        };
        Ok(ModelSource::Loose { file: p.to_path_buf(), model, roots })
    }

    fn models(&self) -> Vec<String> {
        match self {
            ModelSource::Vpk(v) => v.entries().iter().filter(|e| e.path().ends_with(".vmdl_c")).map(|e| e.path().to_owned()).collect(),
            ModelSource::Loose { model, .. } => vec![model.clone()],
        }
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        match self {
            ModelSource::Vpk(v) => v.get(path).and_then(|e| v.read(e).ok()),
            ModelSource::Loose { file, model, roots } => {
                if path.eq_ignore_ascii_case(model) {
                    return std::fs::read(file).ok();
                }
                roots.iter().map(|r| r.join(path)).find(|f| f.is_file()).and_then(|f| std::fs::read(f).ok())
            }
        }
    }
}

/// The models a VPK (or a loose `.vmdl_c`) offers as a replacement.
pub fn sources(source: &str) -> Result<Vec<String>, Error> {
    let mut m = ModelSource::open(source)?.models();
    m.sort();
    if m.is_empty() {
        return Err("no models (.vmdl_c) in that file".into());
    }
    Ok(m)
}

/// Of the models a source has: the one with the path of `target`, or its file name, or the only one.
fn pick(models: &[String], target: &str) -> Option<String> {
    fn name(p: &str) -> &str {
        p.rsplit('/').next().unwrap_or(p)
    }
    let only = if models.len() == 1 { models.first() } else { None };
    models.iter().find(|m| m.eq_ignore_ascii_case(target)).or_else(|| models.iter().find(|m| name(m) == name(target))).or(only).cloned()
}

/// What replaces a model.
pub struct Swap {
    /// The new model's path in the source.
    pub model: String,
    /// Path -> bytes. The model is stored under the path of the one it replaces.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Files the new model needs that nobody has.
    pub missing: Vec<String>,
}

/// `model` of the file `source` (`None` = the one that fits) in place of `target`, with every file it
/// needs that the source has. `has`: whether the opened mod or the game has a file.
pub fn swap(source: &str, model: Option<String>, target: &str, has: impl Fn(&str) -> bool) -> Result<Swap, Error> {
    if !target.ends_with(".vmdl_c") {
        return Err("only models (.vmdl_c) can be replaced here".into());
    }
    let src = ModelSource::open(source)?;
    let model = match model {
        Some(m) => m,
        None => pick(&src.models(), target).ok_or_else(|| Error::from("that VPK has more than one model: pick which one"))?,
    };
    let Gathered { mut files, mut missing } = gather(&model, target, |p| src.read(p))?;
    // Default textures some builds ship: replacing them would change every material that falls back to them.
    let defaults = dl_data::newest().paths.materials.defaults.as_str();
    files.retain(|p, _| !(p.starts_with(defaults) && has(p)));
    missing.retain(|p| !has(p));
    Ok(Swap { model, files, missing })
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

    /// A folder of its own, gone at the end.
    struct Dir(PathBuf);

    impl Dir {
        fn new(tag: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("df-model-swap-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }

        fn vpk(&self, name: &str, files: &[(&str, Vec<u8>)]) -> String {
            let p = self.0.join(name);
            let files: Vec<(String, Vec<u8>)> = files.iter().map(|(p, b)| (p.to_string(), b.clone())).collect();
            s2_vpk::write_vpk(&p, &files).unwrap();
            p.display().to_string()
        }

        fn loose(&self, path: &str, bytes: Vec<u8>) -> String {
            let p = self.0.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, bytes).unwrap();
            p.display().to_string()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn why<T>(r: Result<T, Error>) -> String {
        r.err().unwrap().to_string()
    }

    #[test]
    fn a_source_lists_its_models_in_order() {
        let d = Dir::new("list");
        let two = d.vpk("two_dir.vpk", &[("models/b.vmdl_c", file(&[], false)), ("models/a.vmdl_c", file(&[], false)), ("x.vtex_c", vec![1])]);
        assert_eq!(sources(&two).unwrap(), ["models/a.vmdl_c", "models/b.vmdl_c"]);
        assert_eq!(why(sources(&d.vpk("none_dir.vpk", &[("x.vtex_c", vec![1])]))), "no models (.vmdl_c) in that file");
        // A loose model goes by its path from the last folder named "models".
        assert_eq!(sources(&d.loose("Models/out/models/X/Hat.vmdl_c", vec![])).unwrap(), ["models/x/hat.vmdl_c"]);
        assert_eq!(why(sources("a.txt")), "pick a compiled model (.vmdl_c) or a VPK");
        assert_eq!(why(sources("gone.vmdl_c")), "gone.vmdl_c: file not found");
        let bad = d.loose("bad_dir.vpk", b"no".to_vec());
        assert!(why(sources(&bad)).starts_with(&format!("{bad}: ")));
    }

    #[test]
    fn a_model_is_picked_by_path_then_name_then_as_the_only_one() {
        let all = ["models/x/hat.vmdl_c", "models/Y/hat.vmdl_c", "models/z/cat.vmdl_c"].map(String::from);
        assert_eq!(pick(&all, "models/y/hat.vmdl_c"), Some(all[1].clone()));
        assert_eq!(pick(&all, "models/q/hat.vmdl_c"), Some(all[0].clone()));
        assert_eq!(pick(&all, "models/q/dog.vmdl_c"), None);
        assert_eq!(pick(&all[2..], "models/q/dog.vmdl_c"), Some(all[2].clone()));
        assert_eq!(pick(&[], "models/q/dog.vmdl_c"), None);
    }

    #[test]
    fn a_swap_leaves_the_defaults_the_game_has_and_names_what_nobody_has() {
        let d = Dir::new("swap");
        let defaults = &dl_data::newest().paths.materials.defaults;
        let (own, new) = (format!("{defaults}own.vtex_c"), format!("{defaults}new.vtex_c"));
        let refs = [own.as_str(), &new, "m/skin.vtex", "m/game.vtex", "m/gone.vtex"];
        let source = d.vpk("s_dir.vpk", &[("models/a.vmdl_c", file(&refs, false)), (&own, vec![1]), (&new, vec![2]), ("m/skin.vtex_c", vec![3])]);
        let has = |p: &str| p == own || p == "m/game.vtex_c" || p == "m/skin.vtex_c";
        let s = swap(&source, None, "models/t.vmdl_c", has).unwrap();
        assert_eq!(s.model, "models/a.vmdl_c");
        let want: BTreeSet<&str> = ["models/t.vmdl_c", "m/skin.vtex_c", &new].into();
        assert_eq!(s.files.keys().map(String::as_str).collect::<BTreeSet<_>>(), want);
        assert_eq!(s.missing, ["m/gone.vtex_c"]);
        assert_eq!(why(swap(&source, None, "models/t.vmat_c", has)), "only models (.vmdl_c) can be replaced here");
        assert_eq!(why(swap(&source, Some("models/no.vmdl_c".into()), "models/t.vmdl_c", has)), "models/no.vmdl_c: not found in the source");
        let two = d.vpk("two_dir.vpk", &[("models/a.vmdl_c", vec![1]), ("models/b.vmdl_c", vec![1])]);
        assert_eq!(why(swap(&two, None, "models/t.vmdl_c", has)), "that VPK has more than one model: pick which one");
    }

    #[test]
    fn a_loose_model_brings_the_files_beside_its_models_folder() {
        let d = Dir::new("loose");
        d.loose("materials/skin.vtex_c", vec![3]);
        let source = d.loose("models/x/hat.vmdl_c", file(&["materials/skin.vtex", "materials/none.vtex"], false));
        let s = swap(&source, None, "models/t.vmdl_c", |_| false).unwrap();
        assert_eq!((s.model.as_str(), s.missing), ("models/x/hat.vmdl_c", vec!["materials/none.vtex_c".to_string()]));
        assert_eq!(s.files["materials/skin.vtex_c"], [3]);
        assert!(s.files.contains_key("models/t.vmdl_c"));
    }
}
