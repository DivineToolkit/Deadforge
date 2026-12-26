//! Getting things out: any files as a VPK of their own, mods of the library as files or one
//! VPK, models with everything they use; and the cheap data behind thumbnails.

use super::{cached, effect, is_same_file, open_archive, view, view_of, AppState, VpkResolver};
use dl_preview::ModelSession;
use dl_workspace::Kind;
use s2_vpk::{VpkArchive, VpkWriter};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use tauri::State;

#[derive(Serialize)]
pub struct VpkOut {
    path: String,
    files: usize,
    bytes: u64,
}

/// The game looks files up by lowercase path, so every archive is written with these.
pub(crate) fn game_path(path: &str) -> String {
    path.to_ascii_lowercase()
}

/// Write `files` one at a time beside `output`, read it back, then move it into place.
fn write_checked(output: &str, files: impl IntoIterator<Item = Result<(String, Vec<u8>), String>>) -> Result<VpkOut, String> {
    let mut files = files.into_iter().peekable();
    if files.peek().is_none() {
        return Err("there is nothing to put in the VPK".into());
    }
    if !output.to_lowercase().ends_with(".vpk") {
        return Err("the file name must end with .vpk".into());
    }
    let out = Path::new(output);
    // The archive reader wants the name a VPK of its own has.
    let tmp = out.with_file_name(format!("deadforge_writing_{}_dir.vpk", std::process::id()));
    let r = (|| {
        let mut w = VpkWriter::create(&tmp).map_err(|e| e.to_string())?;
        let mut seen = std::collections::HashSet::new();
        for file in files {
            let (path, bytes) = file?;
            let path = game_path(&path);
            w.add(&path, &bytes).map_err(|e| e.to_string())?;
            seen.insert(path);
        }
        let added = seen.len();
        w.finish().map_err(|e| e.to_string())?;
        let back = VpkArchive::open(&tmp).map_err(|e| format!("the VPK does not read back: {e}"))?;
        if back.entries().len() != added {
            return Err(format!("the VPK holds {} of {} files", back.entries().len(), added));
        }
        for e in back.entries() {
            back.read(e).map_err(|x| format!("{}: {x}", e.path()))?;
        }
        drop(back);
        std::fs::rename(&tmp, out).map_err(|e| format!("{output}: {e}"))?;
        Ok(added)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    let files = r?;
    Ok(VpkOut { path: output.into(), files, bytes: std::fs::metadata(out).map(|m| m.len()).unwrap_or(0) })
}
fn not_opened(output: &str, state: &State<AppState>) -> Result<(), String> {
    if let Ok(l) = open_archive(state) {
        let out = Path::new(output);
        if is_same_file(out, l.top().dir_path()) || l.base().is_some_and(|b| is_same_file(out, b.dir_path())) {
            return Err("pick another file: that one is open here and would be overwritten".into());
        }
    }
    Ok(())
}

/// The given files and everything under the given folders (your changes included), as a VPK.
/// `game` = the game's files in those folders too.
#[tauri::command(async)]
pub fn extract_vpk(paths: Vec<String>, folders: Vec<String>, game: Option<bool>, output: String, state: State<AppState>) -> Result<VpkOut, String> {
    let l = open_archive(&state)?;
    not_opened(&output, &state)?;
    let v = view(&state)?;
    let edits = v.edits();
    let mut want: BTreeMap<String, ()> = paths.into_iter().map(|p| (p, ())).collect();
    for f in &folders {
        let pre = if f.is_empty() { String::new() } else { format!("{}/", f.trim_matches('/')) };
        want.extend(l.top().entries().iter().filter(|e| e.path().starts_with(&pre)).map(|e| (e.path().to_owned(), ())));
        want.extend(edits.keys().filter(|p| p.starts_with(&pre)).map(|p| (p.clone(), ())));
        if game == Some(true) {
            want.extend(l.entries().filter(|(_, e)| e.path().starts_with(&pre)).map(|(_, e)| (e.path().to_owned(), ())));
        }
    }
    let mut total = 0usize;
    let files = want.into_keys().map(|p| {
        let b = v.current(&p).map(Vec::from).map_err(|e| format!("{p}: {e}"))?;
        // As in a pack: a larger Panorama image gets its drawn size.
        let b = crate::panorama::filled(&l, &game_path(&p), &b)?.unwrap_or(b);
        total += b.len();
        if total > 3_500_000_000 {
            return Err("that is more than 3.5 GB: pick less".to_string());
        }
        Ok((p, b))
    });
    write_checked(&output, files)
}

/// Every file under some folders, on disk.
#[tauri::command(async)]
pub fn extract_folder(dir: String, out_dir: String, game: Option<bool>, state: State<AppState>) -> Result<usize, String> {
    let l = open_archive(&state)?;
    let pre = if dir.is_empty() { String::new() } else { format!("{}/", dir.trim_matches('/')) };
    let list: Vec<String> = if game == Some(true) {
        l.entries().filter(|(_, e)| e.path().starts_with(&pre)).map(|(_, e)| e.path().to_owned()).collect()
    } else {
        l.top().entries().iter().filter(|e| e.path().starts_with(&pre)).map(|e| e.path().to_owned()).collect()
    };
    for p in &list {
        l.extract(p, &out_dir).map_err(|e| format!("{p}: {e}"))?;
    }
    Ok(list.len())
}

/// Every changed file, for the list of what would be packed.
#[tauri::command]
pub fn edited_paths(state: State<AppState>) -> Vec<String> {
    view(&state).map(|v| v.edits().into_keys().collect()).unwrap_or_default()
}

pub(crate) fn library_pak(dir: &str, id: &str) -> Result<PathBuf, String> {
    let file = Path::new(dir).join(id);
    if id.contains("..") || id.contains(':') || !file.is_file() {
        return Err(format!("{id}: not found in the addons folder"));
    }
    Ok(file)
}

#[derive(Serialize)]
pub struct FilesOut {
    path: String,
    files: usize,
}

/// Unpack a mod of the library into a new folder `name` in `out_dir`.
#[tauri::command(async)]
pub fn library_extract(dir: String, id: String, out_dir: String, name: String) -> Result<FilesOut, String> {
    let v = VpkArchive::open(library_pak(&dir, &id)?).map_err(|e| e.to_string())?;
    let clean: String = name.chars().map(|c| if c.is_control() || "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').trim();
    let base = Path::new(&out_dir).join(if clean.is_empty() { "mod" } else { clean });
    let mut out = base.clone();
    let mut i = 2;
    while out.exists() {
        out = base.with_file_name(format!("{} ({i})", base.file_name().unwrap_or_default().to_string_lossy()));
        i += 1;
    }
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    for e in v.entries() {
        v.extract(e, &out).map_err(|x| format!("{}: {x}", e.path()))?;
    }
    Ok(FilesOut { path: out.display().to_string(), files: v.entries().len() })
}

/// A mod of the library (its `_000` parts too) as one VPK file.
#[tauri::command(async)]
pub fn library_vpk(dir: String, id: String, output: String) -> Result<VpkOut, String> {
    let src = library_pak(&dir, &id)?;
    if is_same_file(&src, Path::new(&output)) {
        return Err("pick another file than the mod itself".into());
    }
    let v = VpkArchive::open(&src).map_err(|e| e.to_string())?;
    let files = v.entries().iter().map(|e| v.read(e).map(|b| (e.path().to_owned(), b)).map_err(|x| format!("{}: {x}", e.path())));
    write_checked(&output, files)
}

#[tauri::command]
pub fn library_reveal(dir: String, id: String) -> Result<(), String> {
    let f = library_pak(&dir, &id)?;
    reveal(&f)
}

/// Show a file in Windows Explorer.
fn reveal(f: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let p = f.display().to_string().replace('/', "\\");
    std::process::Command::new("explorer").raw_arg(format!("/select,\"{p}\"")).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// The web pages the app can open. Fixed addresses: the page can't open others.
#[tauri::command]
pub fn open_link(which: String) -> Result<(), String> {
    let url = match which.as_str() {
        "deadlocker" => "https://deadlocker.net",
        "divineskins" => "https://divineskins.gg",
        _ => return Err("unknown link".into()),
    };
    std::process::Command::new("explorer").arg(url).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// Game models and everything they use, as one VPK (from the Extractor's game files).
#[tauri::command(async)]
pub fn extractor_vpk(paths: Vec<String>, output: String, state: State<AppState>) -> Result<VpkOut, String> {
    not_opened(&output, &state)?;
    let l = super::extra::extractor(&state)?;
    if is_same_file(Path::new(&output), l.top().dir_path()) {
        return Err("pick another file: that is the game's own".into());
    }
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for p in &paths {
        files.extend(dl_vfx::model_swap::gather(p, p, |x| l.read(x).ok()).map_err(|e| format!("{p}: {e}"))?.files);
    }
    write_checked(&output, files.into_iter().map(Ok))
}

// ---- Thumbnails -----------------------------------------------------------------------------

/// A model with small textures, for its thumbnail. Does not push models out of the viewer's cache.
#[tauri::command(async)]
pub fn model_thumb_glb(path: String, state: State<AppState>) -> Result<tauri::ipc::Response, String> {
    if let Some(p) = cached(&state, &path) {
        return Ok(tauri::ipc::Response::new(p.glb.clone()));
    }
    // Without a mod it is the game's.
    let (layers, edits) = effect::layers(&state)?;
    let v = view_of(layers, &edits);
    let bytes = v.current(&path).map_err(|e| e.to_string())?;
    let src = VpkResolver(v);
    let s = ModelSession::open(&bytes, &path, &src).map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(s.glb(&src, 256).map_err(|e| e.to_string())?))
}

/// Not worth showing: maps of a material that aren't its colors.
fn dull(p: &str) -> bool {
    [
        "normal",
        "_rough",
        "_ao_",
        "_mask",
        "metal",
        "_orm",
        "_height",
        "_trans",
        "_selfillum",
        "_vmorf",
        "cubemap",
        "lightmap",
        "_noise",
        "_tint",
        "/default/",
        "/dev/",
        "vtex_test",
    ]
    .iter()
    .any(|x| p.contains(x))
}

/// Files with what ranks them, best first.
type Ranked = Vec<((u8, u64), String)>;

/// For each folder in `dir`, a few files to picture it with: its main model, else pictures.
#[tauri::command(async)]
pub fn dir_samples(dir: String, game: Option<bool>, state: State<AppState>) -> Result<HashMap<String, Vec<String>>, String> {
    let l = open_archive(&state)?;
    let pre = if dir.is_empty() { String::new() } else { format!("{}/", dir.trim_matches('/')) };
    let mut out: HashMap<String, Ranked> = HashMap::new();
    let mut models: HashMap<String, ((usize, u64), String)> = HashMap::new();
    let mut see = |p: &str, size: u64| {
        let Some((name, rest)) = p.strip_prefix(&pre).and_then(|r| r.split_once('/')) else { return };
        let depth = rest.matches('/').count();
        let what = if p.ends_with(".vmdl_c") {
            // The biggest model near the top pictures the folder best; not for a folder of folders.
            let key = (depth, u64::MAX - size);
            let better = models.get(name).is_none_or(|(k, _)| key < *k);
            if depth <= 1 && better && !p.contains("gib") && !p.contains("ragdoll") {
                models.insert(name.to_string(), (key, p.to_string()));
            }
            1
        } else if p.ends_with(".vtex_c") && !dull(p) {
            u8::from(!p.contains("_color") && !p.contains("/images/")) * 2
        } else if p.ends_with(".vpcf_c") {
            3
        } else if p.ends_with(".vmat_c") && !dull(p) {
            4
        } else {
            return;
        };
        let key = (what + 5 * depth.min(8) as u8, u64::MAX - size);
        let v = out.entry(name.to_string()).or_default();
        if v.iter().any(|x| x.1 == p) {
            return;
        }
        if v.len() < 4 || v[3].0 > key {
            v.truncate(3);
            v.push((key, p.to_string()));
            v.sort();
        }
    };
    for e in l.top().entries() {
        see(e.path(), e.size());
    }
    if game == Some(true) {
        for (_, e) in l.entries() {
            see(e.path(), e.size());
        }
    }
    let mut out: HashMap<String, Vec<String>> = out.into_iter().map(|(k, v)| (k, v.into_iter().map(|x| x.1).collect())).collect();
    for (name, (_, p)) in models {
        out.insert(name, vec![p]);
    }
    Ok(out)
}

/// An image of the opened mod as a PNG (base64 data URL) at `max` size. `original` = without your changes.
#[tauri::command(async)]
pub fn image_png(path: String, original: bool, max: Option<u32>, state: State<AppState>) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let v = view(&state)?;
    let bytes = if original { v.below(Kind::Texture, &path) } else { v.current(&path) }.map_err(|e| e.to_string())?;
    let p = dl_preview::texture_to_png(&bytes, max.unwrap_or(4096)).map_err(|e| format!("{path}: {e}"))?;
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(&p.png)))
}

/// Save one image as a PNG file.
#[tauri::command(async)]
pub fn image_save(path: String, out: String, state: State<AppState>) -> Result<(), String> {
    let bytes = view(&state)?.current(&path).map_err(|e| e.to_string())?;
    let p = dl_preview::texture_to_png(&bytes, 8192).map_err(|e| format!("{path}: {e}"))?;
    std::fs::write(&out, p.png).map_err(|e| format!("{out}: {e}"))
}

/// Save images as PNG files in a folder. Returns how many were saved.
#[tauri::command(async)]
pub fn images_save(paths: Vec<String>, dir: String, state: State<AppState>) -> Result<usize, String> {
    let v = view(&state)?;
    let mut used = std::collections::HashSet::new();
    let mut n = 0;
    let mut last = None;
    for path in &paths {
        let stem = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".vtex_c");
        let stem = ["_psd", "_png", "_tga"].iter().find_map(|x| stem.strip_suffix(x)).unwrap_or(stem);
        let mut name = stem.to_string();
        let mut k = 2;
        // Never over a file that is already there.
        while !used.insert(name.clone()) || Path::new(&dir).join(format!("{name}.png")).exists() {
            name = format!("{stem}_{k}");
            k += 1;
        }
        let done = v
            .current(path)
            .map_err(|e| e.to_string())
            .and_then(|b| dl_preview::texture_to_png(&b, 8192).map_err(|e| e.to_string()))
            .and_then(|p| std::fs::write(Path::new(&dir).join(format!("{name}.png")), p.png).map_err(|e| e.to_string()));
        match done {
            Ok(()) => n += 1,
            Err(e) => last = Some(format!("{path}: {e}")),
        }
    }
    match last {
        Some(e) if n == 0 => Err(e),
        _ => Ok(n),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vpk_goes_out_and_comes_back() {
        let d = std::env::temp_dir().join(format!("df_packing_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let dir = d.display().to_string();
        let files = vec![("models/a/b.vmdl_c".to_string(), vec![1u8; 5000]), ("sounds/x.vsnd_c".to_string(), vec![2, 3])];
        let o = write_checked(&format!("{dir}/pak07_dir.vpk"), files.into_iter().map(Ok)).unwrap();
        assert_eq!(o.files, 2);
        // A mod of the library: as one VPK, and as files.
        let c = library_vpk(dir.clone(), "pak07_dir.vpk".into(), format!("{dir}/copy.vpk")).unwrap();
        assert_eq!(c.files, 2);
        let out = library_extract(dir.clone(), "pak07_dir.vpk".into(), dir.clone(), "My: mod?".into()).unwrap();
        assert_eq!(std::fs::read(Path::new(&out.path).join("models/a/b.vmdl_c")).unwrap(), vec![1u8; 5000]);
        let again = library_extract(dir.clone(), "pak07_dir.vpk".into(), dir.clone(), "My: mod?".into()).unwrap();
        assert_ne!(out.path, again.path, "never into a folder that exists");
        assert!(library_extract(dir.clone(), "../pak07_dir.vpk".into(), dir.clone(), "x".into()).is_err());
        assert!(library_vpk(dir.clone(), "pak07_dir.vpk".into(), format!("{dir}/pak07_dir.vpk")).is_err());
        assert!(open_link("https://example.com".into()).is_err());
        assert!(write_checked(&format!("{dir}/none.vpk"), std::iter::empty()).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn uppercase_paths_are_written_lowercase() {
        let d = std::env::temp_dir().join(format!("df_packing_case_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let out = d.join("pak08_dir.vpk");
        let o = write_checked(&out.display().to_string(), [Ok(("Models/A/B.vmdl_c".to_string(), vec![7u8, 8, 9]))]).unwrap();
        assert_eq!(o.files, 1);
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(v.entries().len(), 1);
        let e = v.entries().iter().next().unwrap();
        assert_eq!(e.path(), "models/a/b.vmdl_c");
        assert_eq!(v.read(e).unwrap(), vec![7u8, 8, 9]);
        drop(v);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn write_pack_lowercases_paths() {
        let d = std::env::temp_dir().join(format!("df_packing_pack_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let seed = d.join("pak01_dir.vpk");
        s2_vpk::write_vpk(&seed, &[("a/seed.txt".to_string(), vec![0u8])]).unwrap();
        let layers = s2_vpk::Layers::new(VpkArchive::open(&seed).unwrap(), None);
        let edits = BTreeMap::from([("Models/A/B.vmdl_c".to_string(), vec![7u8, 8, 9])]);
        let out = d.join("pak02_dir.vpk");
        let (count, _, _) = crate::write_pack(&out, &layers, edits, true, false).unwrap();
        assert_eq!(count, 1);
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(v.entries().len(), 1);
        let e = v.entries().iter().next().unwrap();
        assert_eq!(e.path(), "models/a/b.vmdl_c");
        assert_eq!(v.read(e).unwrap(), vec![7u8, 8, 9]);
        drop((v, layers));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn paths_differing_by_case_merge_and_the_later_wins() {
        let d = std::env::temp_dir().join(format!("df_packing_merge_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        // write_checked: the later file wins and the count is the archive's.
        let out = d.join("pak03_dir.vpk");
        let files = [Ok(("Models/X.vmdl_c".to_string(), vec![1u8])), Ok(("models/x.vmdl_c".to_string(), vec![2u8]))];
        let o = write_checked(&out.display().to_string(), files).unwrap();
        assert_eq!(o.files, 1);
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(v.entries().len(), 1);
        assert_eq!(v.read(v.entries().iter().next().unwrap()).unwrap(), vec![2u8]);
        drop(v);
        // write_pack: edits come in sorted order, so "Models" precedes "models".
        let seed = d.join("pak01_dir.vpk");
        s2_vpk::write_vpk(&seed, &[("a/seed.txt".to_string(), vec![0u8])]).unwrap();
        let layers = s2_vpk::Layers::new(VpkArchive::open(&seed).unwrap(), None);
        let edits = BTreeMap::from([("Models/X.vmdl_c".to_string(), vec![1u8]), ("models/x.vmdl_c".to_string(), vec![2u8])]);
        let out = d.join("pak04_dir.vpk");
        let (count, _, _) = crate::write_pack(&out, &layers, edits, true, false).unwrap();
        let v = VpkArchive::open(&out).unwrap();
        assert_eq!(count, v.entries().len());
        assert_eq!(count, 1);
        assert_eq!(v.read(v.entries().iter().next().unwrap()).unwrap(), vec![2u8]);
        drop((v, layers));
        std::fs::remove_dir_all(&d).unwrap();
    }

    fn leftovers(d: &Path) -> Vec<String> {
        let names = std::fs::read_dir(d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned());
        names.filter(|n| n.ends_with(".writing_dir.vpk")).collect()
    }

    #[test]
    fn failed_read_back_removes_the_temporary_file_and_keeps_the_target() {
        let d = std::env::temp_dir().join(format!("df_packing_fail_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let seed = d.join("pak01_dir.vpk");
        s2_vpk::write_vpk(&seed, &[("a/seed.txt".to_string(), vec![0u8])]).unwrap();
        let layers = s2_vpk::Layers::new(VpkArchive::open(&seed).unwrap(), None);
        let out = d.join("pak05_dir.vpk");
        std::fs::write(&out, b"old pack").unwrap();
        crate::FAIL_READBACK.with(|f| f.set(true));
        let r = crate::write_pack(&out, &layers, BTreeMap::from([("a/b.txt".to_string(), vec![1u8])]), true, false);
        crate::FAIL_READBACK.with(|f| f.set(false));
        assert!(r.is_err());
        assert!(leftovers(&d).is_empty(), "{:?}", leftovers(&d));
        assert_eq!(std::fs::read(&out).unwrap(), b"old pack");
        drop(layers);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn uppercase_edit_identical_to_the_game_is_skipped_like_a_lowercase_one() {
        let d = std::env::temp_dir().join(format!("df_packing_stock_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (game, top) = (d.join("pak01_dir.vpk"), d.join("mod_dir.vpk"));
        let files = [("models/x.vmdl_c", vec![1u8, 2]), ("models/y.vmdl_c", vec![3u8]), ("models/z.vmdl_c", vec![4u8])];
        s2_vpk::write_vpk(&game, &files.map(|(p, b)| (p.to_string(), b))).unwrap();
        s2_vpk::write_vpk(&top, &[("a/mod.txt".to_string(), vec![0u8])]).unwrap();
        let layers = s2_vpk::Layers::new(VpkArchive::open(&top).unwrap(), Some(VpkArchive::open(&game).unwrap()));
        let edits = BTreeMap::from([
            ("Models/X.vmdl_c".to_string(), vec![1u8, 2]),
            ("Models/Y.vmdl_c".to_string(), vec![9u8]),
            ("Models/Z.vmdl_c".to_string(), vec![8u8]),
            ("models/z.vmdl_c".to_string(), vec![7u8]),
        ]);
        let out = d.join("pak06_dir.vpk");
        let (count, edited, _) = crate::write_pack(&out, &layers, edits, true, false).unwrap();
        let v = VpkArchive::open(&out).unwrap();
        let mut got: Vec<_> = v.entries().iter().map(|e| (e.path().to_owned(), v.read(e).unwrap())).collect();
        got.sort();
        assert_eq!(got, [("models/y.vmdl_c".to_string(), vec![9u8]), ("models/z.vmdl_c".to_string(), vec![7u8])]);
        assert_eq!((count, edited), (2, 2));
        drop((v, layers));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
